use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::Utc;
use kangpos_core::exporters::postman::{
    PostmanCollectionExportOptions, export_postman_collection, export_postman_environment,
};
use kangpos_core::http::{self, HttpResponse, HttpState, SendOptions};
use kangpos_core::importers::curl::parse_curl;
use kangpos_core::importers::parse_import_text;
use kangpos_core::request::{build_request, normalize_url_query, to_curl, to_send_input};
use kangpos_core::scripts::{
    ScriptExecOptions, ScriptExecutionReport, run_after_script_with_options,
    run_before_script_with_options,
};
use kangpos_core::storage::{
    CreateHistoryInput, CreateTemplateInput, DatabaseManager, Environment, HistoryStatusFilter,
    Template, TemplateOrderInput, UpdateEnvironmentInput, UpdateSpaceInput, UpdateTemplateInput,
    normalize_folder_path,
};
use kangpos_core::sync;
use kangpos_core::variables::ResolveContext;
use kangpos_core::{
    EnvVariable, ParamValues, RequestSpec, StoredResponse, env_variables_from_value,
    env_variables_to_value, param_values_to_value,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::protocol::{tool_error, tool_success};

pub const SECRET_MASK: &str = "••••••";
const DEFAULT_MAX_BODY_BYTES: usize = 102_400;
const MIN_MAX_BODY_BYTES: usize = 1_024;
const MAX_MAX_BODY_BYTES: usize = 1_048_576;
const HISTORY_BODY_PREVIEW_BYTES: usize = 4_096;

pub fn is_mutating_tool(name: &str) -> bool {
    !matches!(
        name,
        "list_spaces"
            | "list_environments"
            | "get_environment"
            | "list_templates"
            | "get_template"
            | "list_history"
            | "export_curl"
            | "export_postman"
    )
}

pub fn list_tool_definitions(read_only: bool) -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": "list_spaces",
            "description": "List all KangPos spaces with counts of templates and environments.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        }),
        json!({
            "name": "list_environments",
            "description": "List environments in a space without exposing raw variable values.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "space_id": { "type": "string", "description": "ID of the space." }
                },
                "required": ["space_id"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "get_environment",
            "description": "Get an environment and its variables. Secret variable values are masked as ••••••.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "environment_id": { "type": "string", "description": "ID of the environment." }
                },
                "required": ["environment_id"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "list_templates",
            "description": "List folders and compact template summaries in a space, with optional filtering.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "space_id": { "type": "string", "description": "ID of the space." },
                    "folder": { "type": "string", "description": "Optional folder path filter (matches folder or descendants)." },
                    "query": { "type": "string", "description": "Optional case-insensitive substring match against name, URL, or folder." },
                    "method": { "type": "string", "description": "Optional HTTP method filter (e.g. GET, POST)." },
                    "pinned_only": { "type": "boolean", "description": "If true, return only pinned templates." }
                },
                "required": ["space_id"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "get_template",
            "description": "Get a template with its full parsed RequestSpec.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "template_id": { "type": "string", "description": "ID of the template." }
                },
                "required": ["template_id"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "list_history",
            "description": "List recent request history entries for a space with optional search query.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "space_id": { "type": "string", "description": "ID of the space." },
                    "query": { "type": "string", "description": "Optional search substring against URL, method, template name, or error." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Maximum entries to return (default 20, clamped 1..=100)." }
                },
                "required": ["space_id"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "export_curl",
            "description": "Export a template as a cURL command with secret environment variables masked.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "template_id": { "type": "string", "description": "ID of the template." },
                    "environment_id": { "type": "string", "description": "Optional environment ID (defaults to space active environment)." },
                    "param_values": {
                        "type": "object",
                        "additionalProperties": { "type": "string" },
                        "description": "Optional overrides for template params."
                    }
                },
                "required": ["template_id"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "export_postman",
            "description": "Export a space as a Postman Collection v2.1 JSON document or export an environment as a Postman Environment JSON document. Secret variable values are always omitted.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "space_id": { "type": "string", "description": "ID of the space." },
                    "kind": {
                        "type": "string",
                        "enum": ["collection", "environment"],
                        "description": "What to export: 'collection' (default) or 'environment'."
                    },
                    "folder": { "type": "string", "description": "Optional folder path filter when exporting a collection." },
                    "environment_id": { "type": "string", "description": "Optional environment ID (defaults to active environment) when exporting an environment or attaching collection variables." },
                    "include_collection_variables": { "type": "boolean", "description": "When exporting a collection, include non-secret variables from the target environment as collection variables (default false)." }
                },
                "required": ["space_id"],
                "additionalProperties": false
            }
        }),
    ];

    if !read_only {
        tools.extend([
            json!({
                "name": "create_space",
                "description": "Create a new KangPos space.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Space name." },
                        "color": { "type": "string", "description": "Optional hex color (e.g. #6366F1)." },
                        "icon": { "type": "string", "description": "Optional icon identifier." }
                    },
                    "required": ["name"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "create_environment",
                "description": "Create a new environment in a space with optional initial variables, and optionally set it as the space's active environment.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "space_id": { "type": "string", "description": "ID of the space." },
                        "name": { "type": "string", "description": "Environment name (e.g. Local, Staging, Production)." },
                        "variables": {
                            "type": "array",
                            "description": "Optional initial variables.",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "key": { "type": "string" },
                                    "value": { "type": "string" },
                                    "enabled": { "type": "boolean" },
                                    "secret": { "type": "boolean" }
                                },
                                "required": ["key"],
                                "additionalProperties": false
                            }
                        },
                        "set_active": { "type": "boolean", "description": "If true, set the new environment as the active environment for the space (default false)." }
                    },
                    "required": ["space_id", "name"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "update_environment",
                "description": "Rename an environment and/or toggle whether it is the active environment for its space.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "environment_id": { "type": "string", "description": "ID of the environment." },
                        "name": { "type": "string", "description": "Optional new name." },
                        "set_active": { "type": "boolean", "description": "Optional: true activates this environment on its space; false clears it if currently active." }
                    },
                    "required": ["environment_id"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "delete_environment",
                "description": "Delete an environment by ID (also removes its synced YAML file if the space is folder-synced).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "environment_id": { "type": "string", "description": "ID of the environment." }
                    },
                    "required": ["environment_id"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "set_active_environment",
                "description": "Set or clear the active environment for a space.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "space_id": { "type": "string", "description": "ID of the space." },
                        "environment_id": {
                            "type": ["string", "null"],
                            "description": "Environment ID to activate, or null / omitted to clear the active environment."
                        }
                    },
                    "required": ["space_id"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "upsert_environment_vars",
                "description": "Merge variables into an environment by key and optionally remove keys. Omitting value or passing •••••• for an existing secret preserves its raw value.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "environment_id": { "type": "string", "description": "ID of the environment." },
                        "variables": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "key": { "type": "string" },
                                    "value": { "type": "string" },
                                    "enabled": { "type": "boolean" },
                                    "secret": { "type": "boolean" }
                                },
                                "required": ["key"],
                                "additionalProperties": false
                            }
                        },
                        "remove_keys": {
                            "type": "array",
                            "items": { "type": "string" }
                        }
                    },
                    "required": ["environment_id"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "create_template",
                "description": "Create a new request template in a space.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "space_id": { "type": "string" },
                        "name": { "type": "string" },
                        "folder": { "type": "string", "description": "Optional folder path (e.g. Auth / OAuth)." },
                        "is_pinned": { "type": "boolean" },
                        "request": {
                            "type": "object",
                            "description": "KangPos RequestSpec JSON object. Entries in request.params support typed form controls: { name, type: 'text'|'number'|'boolean'|'radio'|'select'|'date'|'multiline'|'secret', label?, placeholder?, description?, default?, required?, options?: string[] }."
                        }
                    },
                    "required": ["space_id", "name", "request"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "update_template",
                "description": "Update an existing template's name, folder, pinned status, or RequestSpec.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "template_id": { "type": "string" },
                        "name": { "type": "string" },
                        "folder": { "type": "string" },
                        "is_pinned": { "type": "boolean" },
                        "request": {
                            "type": "object",
                            "description": "Optional updated KangPos RequestSpec JSON object. Entries in request.params support typed form controls: { name, type: 'text'|'number'|'boolean'|'radio'|'select'|'date'|'multiline'|'secret', label?, placeholder?, description?, default?, required?, options?: string[] }."
                        }
                    },
                    "required": ["template_id"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "delete_template",
                "description": "Delete a template by ID.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "template_id": { "type": "string" }
                    },
                    "required": ["template_id"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "create_folder",
                "description": "Create a template folder in a space.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "space_id": { "type": "string" },
                        "path": { "type": "string", "description": "Folder path (e.g. Users / Admin)." }
                    },
                    "required": ["space_id", "path"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "rename_folder",
                "description": "Rename or move a template folder and all its descendant folders/templates.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "folder_id": { "type": "string" },
                        "new_path": { "type": "string" }
                    },
                    "required": ["folder_id", "new_path"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "delete_folder",
                "description": "Delete an empty template folder.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "folder_id": { "type": "string" }
                    },
                    "required": ["folder_id"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "reorganize_templates",
                "description": "Batch rename folders, move/reorder templates, and reorder folders in a space while keeping YAML sync in step.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "space_id": { "type": "string" },
                        "folder_renames": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "folder_id": { "type": "string" },
                                    "new_path": { "type": "string" }
                                },
                                "required": ["folder_id", "new_path"],
                                "additionalProperties": false
                            }
                        },
                        "template_moves": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "id": { "type": "string" },
                                    "folder": { "type": "string" },
                                    "sort_order": { "type": "integer" }
                                },
                                "required": ["id", "folder"],
                                "additionalProperties": false
                            }
                        },
                        "folder_order": {
                            "type": "array",
                            "items": { "type": "string" }
                        }
                    },
                    "required": ["space_id"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "import_curl",
                "description": "Parse a cURL command into a RequestSpec and optionally save it as a template.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "space_id": { "type": "string" },
                        "curl": { "type": "string" },
                        "name": { "type": "string", "description": "Optional template name when saving." },
                        "folder": { "type": "string", "description": "Optional folder path when saving." },
                        "save_as_template": { "type": "boolean", "description": "Whether to persist as a template (default true)." }
                    },
                    "required": ["space_id", "curl"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "import_openapi",
                "description": "Import an OpenAPI 3 / Swagger 2 spec or Postman collection/environment (JSON or YAML) into a space.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "space_id": { "type": "string" },
                        "content": { "type": "string", "description": "Raw JSON or YAML document content." },
                        "folder_prefix": { "type": "string", "description": "Optional prefix prepended to imported template folders." }
                    },
                    "required": ["space_id", "content"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "run_template",
                "description": "Execute a saved template with scripts, variable resolution, secret redaction, and history logging.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "template_id": { "type": "string" },
                        "environment_id": { "type": "string" },
                        "param_values": {
                            "type": "object",
                            "additionalProperties": { "type": "string" }
                        },
                        "timeout_ms": { "type": "integer", "minimum": 1 },
                        "max_body_bytes": { "type": "integer", "minimum": 1024, "maximum": 1048576 }
                    },
                    "required": ["template_id"],
                    "additionalProperties": false
                }
            }),
            json!({
                "name": "send_request",
                "description": "Execute an ad-hoc RequestSpec in a space with scripts, variable resolution, secret redaction, and history logging.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "space_id": { "type": "string" },
                        "request": {
                            "type": "object",
                            "description": "KangPos RequestSpec JSON object. Entries in request.params support typed form controls: { name, type: 'text'|'number'|'boolean'|'radio'|'select'|'date'|'multiline'|'secret', label?, placeholder?, description?, default?, required?, options?: string[] }."
                        },
                        "environment_id": { "type": "string" },
                        "param_values": {
                            "type": "object",
                            "additionalProperties": { "type": "string" }
                        },
                        "timeout_ms": { "type": "integer", "minimum": 1 },
                        "max_body_bytes": { "type": "integer", "minimum": 1024, "maximum": 1048576 }
                    },
                    "required": ["space_id", "request"],
                    "additionalProperties": false
                }
            }),
        ]);
    }

    tools
}

pub async fn call_tool(
    db: &Arc<DatabaseManager>,
    http: &Arc<HttpState>,
    read_only: bool,
    name: &str,
    args: Value,
) -> Value {
    if read_only && is_mutating_tool(name) {
        return tool_error("Server is running in read-only mode");
    }

    let result = match name {
        "list_spaces" => tool_list_spaces(db),
        "list_environments" => tool_list_environments(db, &args),
        "get_environment" => tool_get_environment(db, &args),
        "list_templates" => tool_list_templates(db, &args),
        "get_template" => tool_get_template(db, &args),
        "list_history" => tool_list_history(db, &args),
        "export_curl" => tool_export_curl(db, &args),
        "export_postman" => tool_export_postman(db, &args),
        "create_space" => tool_create_space(db, &args),
        "create_environment" => tool_create_environment(db, &args),
        "update_environment" => tool_update_environment(db, &args),
        "delete_environment" => tool_delete_environment(db, &args),
        "set_active_environment" => tool_set_active_environment(db, &args),
        "upsert_environment_vars" => tool_upsert_environment_vars(db, &args),
        "create_template" => tool_create_template(db, &args),
        "update_template" => tool_update_template(db, &args),
        "delete_template" => tool_delete_template(db, &args),
        "create_folder" => tool_create_folder(db, &args),
        "rename_folder" => tool_rename_folder(db, &args),
        "delete_folder" => tool_delete_folder(db, &args),
        "reorganize_templates" => tool_reorganize_templates(db, &args),
        "import_curl" => tool_import_curl(db, &args),
        "import_openapi" => tool_import_openapi(db, &args),
        "run_template" => tool_run_template(db, http, &args).await,
        "send_request" => tool_send_request(db, http, &args).await,
        other => Err(format!("Unknown tool: {other}")),
    };

    match result {
        Ok(payload) => tool_success(&payload),
        Err(msg) => tool_error(msg),
    }
}

// ---------------------------------------------------------------------------
// Helpers

fn required_str(args: &Value, key: &str) -> Result<String, String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("Missing or empty required string argument '{key}'"))
}

fn optional_str(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(str::to_string)
}

fn optional_bool(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(Value::as_bool)
}

fn optional_param_values(args: &Value) -> ParamValues {
    args.get("param_values")
        .and_then(Value::as_object)
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

fn truncate_utf8(s: &str, max_bytes: usize) -> (&str, bool) {
    if s.len() <= max_bytes {
        return (s, false);
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    (&s[..end], true)
}

fn mask_env_vars_json(vars: &[EnvVariable]) -> Vec<Value> {
    vars.iter()
        .map(|v| {
            json!({
                "key": v.key,
                "value": if v.is_secret() { SECRET_MASK } else { v.value.as_str() },
                "enabled": v.enabled,
                "secret": v.is_secret(),
            })
        })
        .collect()
}

fn format_environment_masked(env: &Environment, is_active: bool) -> Value {
    let vars = env_variables_from_value(&env.variables);
    json!({
        "id": env.id,
        "space_id": env.space_id,
        "name": env.name,
        "is_active": is_active,
        "sort_order": env.sort_order,
        "variables": mask_env_vars_json(&vars),
        "created_at": env.created_at,
        "updated_at": env.updated_at,
    })
}

fn format_template_full(t: &Template) -> Value {
    let request = RequestSpec::from_value(&t.request);
    json!({
        "id": t.id,
        "space_id": t.space_id,
        "name": t.name,
        "folder": t.folder,
        "is_pinned": t.is_pinned,
        "sort_order": t.sort_order,
        "request": request,
        "created_at": t.created_at,
        "updated_at": t.updated_at,
    })
}

pub fn format_template_compact(t: &Template) -> Value {
    let spec = RequestSpec::from_value(&t.request);
    let param_names: Vec<String> = spec
        .params
        .iter()
        .map(|p| p.name.clone())
        .filter(|n| !n.trim().is_empty())
        .collect();
    let has_scripts =
        !spec.scripts.before.trim().is_empty() || !spec.scripts.after.trim().is_empty();
    json!({
        "id": t.id,
        "name": t.name,
        "folder": t.folder,
        "method": spec.method.as_str(),
        "url": spec.url,
        "is_pinned": t.is_pinned,
        "param_names": param_names,
        "has_scripts": has_scripts,
        "sort_order": t.sort_order,
    })
}

fn resolve_target_env(
    db: &DatabaseManager,
    space_id: &str,
    explicit_env_id: Option<&str>,
) -> Result<Option<Environment>, String> {
    if let Some(env_id) = explicit_env_id {
        let env = db.get_environment(env_id).map_err(|e| e.to_string())?;
        return Ok(Some(env));
    }
    let space = db.get_space(space_id).map_err(|e| e.to_string())?;
    match space.active_environment_id {
        Some(env_id) => match db.get_environment(&env_id) {
            Ok(env) => Ok(Some(env)),
            Err(_) => Ok(None),
        },
        None => Ok(None),
    }
}

fn collect_secrets(env_vars: &[EnvVariable], into: &mut Vec<String>) {
    for v in env_vars {
        if v.enabled && v.is_secret() && v.value.len() >= 3 && !into.contains(&v.value) {
            into.push(v.value.clone());
        }
    }
}

fn redact_secrets(text: &str, secrets: &[String]) -> String {
    if secrets.is_empty() || text.is_empty() {
        return text.to_string();
    }
    let mut out = text.to_string();
    for secret in secrets {
        if out.contains(secret.as_str()) {
            out = out.replace(secret.as_str(), SECRET_MASK);
        }
    }
    out
}

fn redact_headers(headers: &[(String, String)], secrets: &[String]) -> Vec<Value> {
    headers
        .iter()
        .map(|(k, v)| {
            json!({
                "key": k,
                "value": redact_secrets(v, secrets),
            })
        })
        .collect()
}

fn redact_script_report(report: &mut ScriptExecutionReport, secrets: &[String]) {
    for log in &mut report.logs {
        log.message = redact_secrets(&log.message, secrets);
    }
    if let Some(err) = report.before_error.as_mut() {
        *err = redact_secrets(err, secrets);
    }
    if let Some(err) = report.after_error.as_mut() {
        *err = redact_secrets(err, secrets);
    }
}

fn apply_env_mutations_in_db(
    db: &DatabaseManager,
    env: &mut Option<Environment>,
    env_vars: &mut Vec<EnvVariable>,
    mutations: &BTreeMap<String, Option<String>>,
) {
    if mutations.is_empty() {
        return;
    }
    for (key, maybe_val) in mutations {
        match maybe_val {
            Some(val) => {
                if let Some(existing) = env_vars.iter_mut().find(|v| v.key == *key) {
                    existing.value = val.clone();
                    existing.enabled = true;
                } else {
                    env_vars.push(EnvVariable {
                        key: key.clone(),
                        value: val.clone(),
                        enabled: true,
                        secret: None,
                    });
                }
            }
            None => {
                env_vars.retain(|v| v.key != *key);
            }
        }
    }
    if let Some(active_env) = env.as_mut() {
        let new_val = env_variables_to_value(env_vars);
        if let Ok(updated) = db.update_environment(
            &active_env.id,
            UpdateEnvironmentInput {
                name: None,
                variables: Some(new_val),
            },
        ) {
            let _ = sync::write_environment(db, &updated.id);
            *active_env = updated;
        }
    }
}

fn sync_folder_and_template(db: &DatabaseManager, template: &Template) {
    if !template.folder.is_empty() {
        let _ = sync::ensure_folder_dir(db, &template.space_id, &template.folder);
    }
    let _ = sync::write_template(db, &template.id);
}

// ---------------------------------------------------------------------------
// Read-only tools

fn tool_list_spaces(db: &DatabaseManager) -> Result<Value, String> {
    let spaces = db.list_spaces().map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(spaces.len());
    for s in spaces {
        let template_count = db.list_templates(&s.id).map(|v| v.len()).unwrap_or(0);
        let environment_count = db.list_environments(&s.id).map(|v| v.len()).unwrap_or(0);
        out.push(json!({
            "id": s.id,
            "name": s.name,
            "color": s.color,
            "icon": s.icon,
            "active_environment_id": s.active_environment_id,
            "sync_dir": s.sync_dir,
            "template_count": template_count,
            "environment_count": environment_count,
        }));
    }
    Ok(json!({ "spaces": out }))
}

fn tool_list_environments(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let space_id = required_str(args, "space_id")?;
    let space = db.get_space(&space_id).map_err(|e| e.to_string())?;
    let envs = db.list_environments(&space_id).map_err(|e| e.to_string())?;
    let items: Vec<Value> = envs
        .into_iter()
        .map(|e| {
            let vars = env_variables_from_value(&e.variables);
            let is_active = space.active_environment_id.as_deref() == Some(e.id.as_str());
            let var_meta: Vec<Value> = vars
                .iter()
                .map(|v| {
                    json!({
                        "key": v.key,
                        "enabled": v.enabled,
                        "secret": v.is_secret(),
                    })
                })
                .collect();
            json!({
                "id": e.id,
                "name": e.name,
                "is_active": is_active,
                "variable_count": vars.len(),
                "variables": var_meta,
            })
        })
        .collect();
    Ok(json!({ "environments": items }))
}

fn tool_get_environment(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let env_id = required_str(args, "environment_id")?;
    let env = db.get_environment(&env_id).map_err(|e| e.to_string())?;
    let space = db.get_space(&env.space_id).map_err(|e| e.to_string())?;
    let is_active = space.active_environment_id.as_deref() == Some(env.id.as_str());
    Ok(format_environment_masked(&env, is_active))
}

fn tool_list_templates(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let space_id = required_str(args, "space_id")?;
    let _ = db.get_space(&space_id).map_err(|e| e.to_string())?;
    let folder_filter = optional_str(args, "folder").map(|f| normalize_folder_path(&f));
    let query_filter = optional_str(args, "query")
        .map(|q| q.trim().to_ascii_lowercase())
        .filter(|q| !q.is_empty());
    let method_filter = optional_str(args, "method")
        .map(|m| m.trim().to_ascii_uppercase())
        .filter(|m| !m.is_empty());
    let pinned_only = optional_bool(args, "pinned_only").unwrap_or(false);

    let folders: Vec<Value> = db
        .list_template_folders(&space_id)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|f| {
            json!({
                "id": f.id,
                "path": f.path,
                "sort_order": f.sort_order,
            })
        })
        .collect();

    let templates: Vec<Value> = db
        .list_templates(&space_id)
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|t| {
            if pinned_only && !t.is_pinned {
                return false;
            }
            if let Some(ref ff) = folder_filter {
                let prefix = format!("{ff} / ");
                if !(t.folder == *ff || t.folder.starts_with(&prefix)) {
                    return false;
                }
            }
            let spec = RequestSpec::from_value(&t.request);
            if let Some(ref mf) = method_filter
                && spec.method.as_str() != mf.as_str()
            {
                return false;
            }
            if let Some(ref qf) = query_filter {
                let matches = t.name.to_ascii_lowercase().contains(qf)
                    || t.folder.to_ascii_lowercase().contains(qf)
                    || spec.url.to_ascii_lowercase().contains(qf);
                if !matches {
                    return false;
                }
            }
            true
        })
        .map(|t| format_template_compact(&t))
        .collect();

    Ok(json!({
        "folders": folders,
        "templates": templates,
    }))
}

fn tool_get_template(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let template_id = required_str(args, "template_id")?;
    let template = db.get_template(&template_id).map_err(|e| e.to_string())?;
    Ok(format_template_full(&template))
}

fn tool_list_history(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let space_id = required_str(args, "space_id")?;
    let _ = db.get_space(&space_id).map_err(|e| e.to_string())?;
    let query = optional_str(args, "query").unwrap_or_default();
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(20)
        .clamp(1, 100) as usize;

    let entries = db
        .list_history(Some(&space_id), &query, HistoryStatusFilter::All, limit)
        .map_err(|e| e.to_string())?;

    let mut secrets = Vec::new();
    if let Ok(envs) = db.list_environments(&space_id) {
        for env in envs {
            let vars = env_variables_from_value(&env.variables);
            collect_secrets(&vars, &mut secrets);
        }
    }
    secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));

    let items: Vec<Value> = entries
        .into_iter()
        .map(|entry| {
            let (body_preview, body_preview_truncated) = entry
                .response
                .as_ref()
                .and_then(StoredResponse::from_value)
                .and_then(|s| s.response)
                .and_then(|r| r.body)
                .map(|b| {
                    let (slice, trunc) = truncate_utf8(&b, HISTORY_BODY_PREVIEW_BYTES);
                    (Some(redact_secrets(slice, &secrets)), trunc)
                })
                .unwrap_or((None, false));

            json!({
                "id": entry.id,
                "template_id": entry.template_id,
                "template_name": entry.template_name,
                "method": entry.method,
                "url": redact_secrets(&entry.url, &secrets),
                "status": entry.status,
                "status_text": entry.status_text,
                "duration_ms": entry.duration_ms,
                "size_bytes": entry.size_bytes,
                "error": entry.error.as_deref().map(|e| redact_secrets(e, &secrets)),
                "sent_at": entry.sent_at,
                "body_preview": body_preview,
                "body_preview_truncated": body_preview_truncated,
            })
        })
        .collect();

    Ok(json!({ "history": items }))
}

fn tool_export_curl(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let template_id = required_str(args, "template_id")?;
    let template = db.get_template(&template_id).map_err(|e| e.to_string())?;
    let spec = RequestSpec::from_value(&template.request);
    let param_values = optional_param_values(args);
    let explicit_env = optional_str(args, "environment_id");
    let env = resolve_target_env(db, &template.space_id, explicit_env.as_deref())?;

    let raw_env_vars = env
        .as_ref()
        .map(|e| env_variables_from_value(&e.variables))
        .unwrap_or_default();
    let masked_env_vars: Vec<EnvVariable> = raw_env_vars
        .into_iter()
        .map(|mut v| {
            if v.is_secret() {
                v.value = SECRET_MASK.to_string();
            }
            v
        })
        .collect();

    let ctx = ResolveContext {
        params: &spec.params,
        param_values: &param_values,
        env: &masked_env_vars,
        locals: None,
    };
    let built = build_request(&spec, &ctx);
    let curl = to_curl(&built);

    Ok(json!({
        "template_id": template.id,
        "template_name": template.name,
        "method": built.method,
        "url": built.url,
        "curl": curl,
        "unresolved": built.unresolved,
    }))
}

fn tool_export_postman(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let space_id = required_str(args, "space_id")?;
    let space = db.get_space(&space_id).map_err(|e| e.to_string())?;
    let kind = optional_str(args, "kind").unwrap_or_else(|| "collection".into());
    let explicit_env = optional_str(args, "environment_id");

    match kind.as_str() {
        "collection" => {
            let folder_filter = optional_str(args, "folder")
                .map(|f| normalize_folder_path(&f))
                .filter(|f| !f.is_empty());
            let include_vars = optional_bool(args, "include_collection_variables").unwrap_or(false);

            let mut templates = db.list_templates(&space_id).map_err(|e| e.to_string())?;
            let mut folders = db
                .list_template_folders(&space_id)
                .map_err(|e| e.to_string())?;
            if let Some(ref ff) = folder_filter {
                let prefix = format!("{ff} / ");
                templates.retain(|t| t.folder == *ff || t.folder.starts_with(&prefix));
                folders.retain(|f| f.path == *ff || f.path.starts_with(&prefix));
            }

            let variables = if include_vars {
                resolve_target_env(db, &space_id, explicit_env.as_deref())?
                    .map(|e| env_variables_from_value(&e.variables))
                    .unwrap_or_default()
            } else {
                Vec::new()
            };

            let doc = export_postman_collection(
                &space.name,
                &templates,
                &folders,
                &PostmanCollectionExportOptions {
                    description: None,
                    variables,
                    include_secrets: false,
                },
            );
            let json_text = serde_json::to_string_pretty(&doc)
                .map_err(|e| format!("JSON serialize error: {e}"))?;
            Ok(json!({
                "kind": "collection",
                "space_id": space.id,
                "name": space.name,
                "template_count": templates.len(),
                "postman": doc,
                "json": json_text,
            }))
        }
        "environment" => {
            let env = resolve_target_env(db, &space_id, explicit_env.as_deref())?
                .ok_or_else(|| {
                    "No environment found. Pass 'environment_id' or set an active environment on the space.".to_string()
                })?;
            if env.space_id != space_id {
                return Err(format!(
                    "Environment '{}' does not belong to space '{space_id}'",
                    env.id
                ));
            }
            let doc = export_postman_environment(&env, false);
            let json_text = serde_json::to_string_pretty(&doc)
                .map_err(|e| format!("JSON serialize error: {e}"))?;
            Ok(json!({
                "kind": "environment",
                "space_id": space.id,
                "environment_id": env.id,
                "name": env.name,
                "postman": doc,
                "json": json_text,
            }))
        }
        other => Err(format!(
            "Invalid 'kind' value '{other}': expected 'collection' or 'environment'"
        )),
    }
}

// ---------------------------------------------------------------------------
// Mutating / Authoring tools

fn tool_create_space(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let name = required_str(args, "name")?;
    let color = optional_str(args, "color");
    let icon = optional_str(args, "icon");

    let mut space = db
        .create_space(&name, color.as_deref())
        .map_err(|e| e.to_string())?;
    if icon.is_some() {
        space = db
            .update_space(
                &space.id,
                UpdateSpaceInput {
                    icon: Some(icon),
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())?;
    }

    Ok(json!({
        "id": space.id,
        "name": space.name,
        "color": space.color,
        "icon": space.icon,
        "active_environment_id": space.active_environment_id,
        "sync_dir": space.sync_dir,
        "sort_order": space.sort_order,
    }))
}

#[derive(Deserialize)]
struct UpsertVarInput {
    key: String,
    value: Option<String>,
    enabled: Option<bool>,
    secret: Option<bool>,
}

fn tool_create_environment(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let space_id = required_str(args, "space_id")?;
    let _ = db.get_space(&space_id).map_err(|e| e.to_string())?;
    let name = required_str(args, "name")?;
    let set_active = optional_bool(args, "set_active").unwrap_or(false);

    let mut vars: Vec<EnvVariable> = Vec::new();
    if let Some(raw_vars) = args.get("variables") {
        let inputs: Vec<UpsertVarInput> = serde_json::from_value(raw_vars.clone())
            .map_err(|e| format!("Invalid 'variables' array: {e}"))?;
        for item in inputs {
            let key = item.key.trim().to_string();
            if key.is_empty() {
                return Err("Variable key cannot be empty".into());
            }
            let env_var = EnvVariable {
                key: key.clone(),
                value: item.value.unwrap_or_default(),
                enabled: item.enabled.unwrap_or(true),
                secret: if item.secret == Some(true) {
                    Some(true)
                } else {
                    None
                },
            };
            if let Some(existing) = vars.iter_mut().find(|v| v.key == key) {
                *existing = env_var;
            } else {
                vars.push(env_var);
            }
        }
    }

    let created = db
        .create_environment(&space_id, &name, &env_variables_to_value(&vars))
        .map_err(|e| e.to_string())?;
    let _ = sync::write_environment(db, &created.id);

    let mut is_active = false;
    if set_active {
        db.update_space(
            &space_id,
            UpdateSpaceInput {
                active_environment_id: Some(Some(created.id.clone())),
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
        is_active = true;
    }

    Ok(format_environment_masked(&created, is_active))
}

fn tool_update_environment(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let env_id = required_str(args, "environment_id")?;
    let existing = db.get_environment(&env_id).map_err(|e| e.to_string())?;
    let name = optional_str(args, "name")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let set_active = optional_bool(args, "set_active");

    let updated = if name.is_some() {
        let u = db
            .update_environment(
                &env_id,
                UpdateEnvironmentInput {
                    name,
                    variables: None,
                },
            )
            .map_err(|e| e.to_string())?;
        let _ = sync::write_environment(db, &u.id);
        u
    } else {
        existing
    };

    let mut space = db.get_space(&updated.space_id).map_err(|e| e.to_string())?;
    if let Some(active) = set_active {
        if active {
            space = db
                .update_space(
                    &updated.space_id,
                    UpdateSpaceInput {
                        active_environment_id: Some(Some(updated.id.clone())),
                        ..Default::default()
                    },
                )
                .map_err(|e| e.to_string())?;
        } else if space.active_environment_id.as_deref() == Some(updated.id.as_str()) {
            space = db
                .update_space(
                    &updated.space_id,
                    UpdateSpaceInput {
                        active_environment_id: Some(None),
                        ..Default::default()
                    },
                )
                .map_err(|e| e.to_string())?;
        }
    }

    let is_active = space.active_environment_id.as_deref() == Some(updated.id.as_str());
    Ok(format_environment_masked(&updated, is_active))
}

fn tool_delete_environment(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let env_id = required_str(args, "environment_id")?;
    let _ = db.get_environment(&env_id).map_err(|e| e.to_string())?;
    let _ = sync::remove_environment(db, &env_id);
    db.delete_environment(&env_id).map_err(|e| e.to_string())?;
    Ok(json!({
        "deleted": true,
        "environment_id": env_id,
    }))
}

fn tool_set_active_environment(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let space_id = required_str(args, "space_id")?;
    let _ = db.get_space(&space_id).map_err(|e| e.to_string())?;
    let env_id = optional_str(args, "environment_id").filter(|s| !s.trim().is_empty());

    if let Some(ref eid) = env_id {
        let env = db.get_environment(eid).map_err(|e| e.to_string())?;
        if env.space_id != space_id {
            return Err(format!(
                "Environment '{eid}' does not belong to space '{space_id}'"
            ));
        }
    }

    let updated_space = db
        .update_space(
            &space_id,
            UpdateSpaceInput {
                active_environment_id: Some(env_id),
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;

    Ok(json!({
        "space_id": updated_space.id,
        "active_environment_id": updated_space.active_environment_id,
    }))
}

fn tool_upsert_environment_vars(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let env_id = required_str(args, "environment_id")?;
    let env = db.get_environment(&env_id).map_err(|e| e.to_string())?;
    let mut vars = env_variables_from_value(&env.variables);

    if let Some(raw_vars) = args.get("variables") {
        let updates: Vec<UpsertVarInput> = serde_json::from_value(raw_vars.clone())
            .map_err(|e| format!("Invalid 'variables' array: {e}"))?;
        for upd in updates {
            let key = upd.key.trim().to_string();
            if key.is_empty() {
                return Err("Variable key cannot be empty".into());
            }
            if let Some(existing) = vars.iter_mut().find(|v| v.key == key) {
                let was_secret = existing.is_secret();
                let unsetting_secret = was_secret && upd.secret == Some(false);
                let replaces_value = upd.value.as_deref().is_some_and(|v| v != SECRET_MASK);
                if unsetting_secret && !replaces_value {
                    return Err(format!(
                        "Cannot unset 'secret' on variable '{key}' without supplying a new value"
                    ));
                }
                if let Some(enabled) = upd.enabled {
                    existing.enabled = enabled;
                }
                if let Some(secret) = upd.secret {
                    existing.secret = if secret { Some(true) } else { None };
                }
                match upd.value {
                    Some(v) if was_secret && v == SECRET_MASK => {
                        // Preserve existing secret value when sentinel mask is sent back.
                    }
                    Some(v) => {
                        existing.value = v;
                    }
                    None => {
                        // Preserve existing value (including secret) when omitted.
                    }
                }
            } else {
                vars.push(EnvVariable {
                    key,
                    value: upd.value.unwrap_or_default(),
                    enabled: upd.enabled.unwrap_or(true),
                    secret: if upd.secret == Some(true) {
                        Some(true)
                    } else {
                        None
                    },
                });
            }
        }
    }

    if let Some(remove_keys) = args.get("remove_keys").and_then(Value::as_array) {
        let to_remove: Vec<&str> = remove_keys.iter().filter_map(Value::as_str).collect();
        vars.retain(|v| !to_remove.contains(&v.key.as_str()));
    }

    let updated = db
        .update_environment(
            &env_id,
            UpdateEnvironmentInput {
                name: None,
                variables: Some(env_variables_to_value(&vars)),
            },
        )
        .map_err(|e| e.to_string())?;
    let _ = sync::write_environment(db, &updated.id);

    let space = db.get_space(&updated.space_id).map_err(|e| e.to_string())?;
    let is_active = space.active_environment_id.as_deref() == Some(updated.id.as_str());
    Ok(format_environment_masked(&updated, is_active))
}

fn tool_create_template(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let space_id = required_str(args, "space_id")?;
    let _ = db.get_space(&space_id).map_err(|e| e.to_string())?;
    let name = required_str(args, "name")?;
    let folder = optional_str(args, "folder").unwrap_or_default();
    let is_pinned = optional_bool(args, "is_pinned").unwrap_or(false);
    let raw_request = args
        .get("request")
        .ok_or_else(|| "Missing required argument 'request'".to_string())?;

    let mut spec = RequestSpec::from_value(raw_request);
    normalize_url_query(&mut spec);

    let created = db
        .create_templates(vec![CreateTemplateInput {
            space_id,
            name,
            folder,
            request: spec.to_value(),
            is_pinned,
        }])
        .map_err(|e| e.to_string())?;
    let template = created
        .into_iter()
        .next()
        .ok_or_else(|| "Failed to create template".to_string())?;

    sync_folder_and_template(db, &template);
    Ok(format_template_full(&template))
}

fn tool_update_template(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let template_id = required_str(args, "template_id")?;
    let _ = db.get_template(&template_id).map_err(|e| e.to_string())?;

    let request = args.get("request").map(|raw| {
        let mut spec = RequestSpec::from_value(raw);
        normalize_url_query(&mut spec);
        spec.to_value()
    });

    let updated = db
        .update_template(
            &template_id,
            UpdateTemplateInput {
                name: optional_str(args, "name"),
                folder: optional_str(args, "folder"),
                request,
                is_pinned: optional_bool(args, "is_pinned"),
            },
        )
        .map_err(|e| e.to_string())?;

    sync_folder_and_template(db, &updated);
    Ok(format_template_full(&updated))
}

fn tool_delete_template(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let template_id = required_str(args, "template_id")?;
    let _ = db.get_template(&template_id).map_err(|e| e.to_string())?;
    let _ = sync::remove_template(db, &template_id);
    db.delete_template(&template_id)
        .map_err(|e| e.to_string())?;
    Ok(json!({
        "deleted": true,
        "template_id": template_id,
    }))
}

fn tool_create_folder(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let space_id = required_str(args, "space_id")?;
    let _ = db.get_space(&space_id).map_err(|e| e.to_string())?;
    let path = required_str(args, "path")?;
    let folder = db
        .create_template_folder(&space_id, &path)
        .map_err(|e| e.to_string())?;
    let _ = sync::ensure_folder_dir(db, &space_id, &folder.path);
    Ok(json!({
        "id": folder.id,
        "space_id": folder.space_id,
        "path": folder.path,
        "sort_order": folder.sort_order,
    }))
}

fn tool_rename_folder(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let folder_id = required_str(args, "folder_id")?;
    let new_path = required_str(args, "new_path")?;
    let res = db
        .rename_template_folder(&folder_id, &new_path)
        .map_err(|e| e.to_string())?;
    let _ = sync::ensure_folder_dir(db, &res.folder.space_id, &res.folder.path);
    for tid in &res.moved_template_ids {
        let _ = sync::write_template(db, tid);
    }
    if res.old_path != res.folder.path {
        let _ = sync::remove_folder_dir(db, &res.folder.space_id, &res.old_path);
    }
    Ok(json!({
        "folder": {
            "id": res.folder.id,
            "space_id": res.folder.space_id,
            "path": res.folder.path,
            "sort_order": res.folder.sort_order,
        },
        "old_path": res.old_path,
        "moved_template_ids": res.moved_template_ids,
    }))
}

fn tool_delete_folder(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let folder_id = required_str(args, "folder_id")?;
    let deleted = db
        .delete_template_folder(&folder_id)
        .map_err(|e| e.to_string())?;
    let _ = sync::remove_folder_dir(db, &deleted.space_id, &deleted.path);
    Ok(json!({
        "deleted": true,
        "folder_id": deleted.id,
        "path": deleted.path,
    }))
}

#[derive(Deserialize)]
struct FolderRenameInput {
    folder_id: String,
    new_path: String,
}

#[derive(Deserialize)]
struct TemplateMoveInput {
    id: String,
    folder: String,
    sort_order: Option<i64>,
}

fn tool_reorganize_templates(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let space_id = required_str(args, "space_id")?;
    let _ = db.get_space(&space_id).map_err(|e| e.to_string())?;

    let mut renamed_folders = Vec::new();
    let mut moved_template_ids = Vec::new();

    if let Some(raw_renames) = args.get("folder_renames") {
        let renames: Vec<FolderRenameInput> = serde_json::from_value(raw_renames.clone())
            .map_err(|e| format!("Invalid 'folder_renames': {e}"))?;
        for r in renames {
            let res = db
                .rename_template_folder(&r.folder_id, &r.new_path)
                .map_err(|e| e.to_string())?;
            let _ = sync::ensure_folder_dir(db, &space_id, &res.folder.path);
            for tid in &res.moved_template_ids {
                let _ = sync::write_template(db, tid);
                if !moved_template_ids.contains(tid) {
                    moved_template_ids.push(tid.clone());
                }
            }
            if res.old_path != res.folder.path {
                let _ = sync::remove_folder_dir(db, &space_id, &res.old_path);
            }
            renamed_folders.push(json!({
                "folder_id": res.folder.id,
                "old_path": res.old_path,
                "new_path": res.folder.path,
                "moved_template_ids": res.moved_template_ids,
            }));
        }
    }

    let mut updated_template_count = 0usize;
    if let Some(raw_moves) = args.get("template_moves") {
        let moves: Vec<TemplateMoveInput> = serde_json::from_value(raw_moves.clone())
            .map_err(|e| format!("Invalid 'template_moves': {e}"))?;
        let mut next_order_by_folder: BTreeMap<String, i64> = BTreeMap::new();
        let mut order_inputs = Vec::with_capacity(moves.len());
        let mut touched_folders = Vec::new();

        for m in moves {
            let norm_folder = normalize_folder_path(&m.folder);
            let sort_order = match m.sort_order {
                Some(explicit) => explicit,
                None => {
                    let entry = next_order_by_folder.entry(norm_folder.clone()).or_insert(0);
                    let val = *entry;
                    *entry += 1;
                    val
                }
            };
            if !norm_folder.is_empty() && !touched_folders.contains(&norm_folder) {
                touched_folders.push(norm_folder.clone());
            }
            order_inputs.push(TemplateOrderInput {
                id: m.id,
                folder: norm_folder,
                sort_order,
            });
        }
        updated_template_count = order_inputs.len();
        let arranged_moved = db
            .arrange_templates(&space_id, &order_inputs)
            .map_err(|e| e.to_string())?;
        for folder in &touched_folders {
            let _ = sync::ensure_folder_dir(db, &space_id, folder);
        }
        for tid in arranged_moved {
            let _ = sync::write_template(db, &tid);
            if !moved_template_ids.contains(&tid) {
                moved_template_ids.push(tid);
            }
        }
    }

    let mut reordered_folders = false;
    if let Some(raw_order) = args.get("folder_order") {
        let order: Vec<String> = serde_json::from_value(raw_order.clone())
            .map_err(|e| format!("Invalid 'folder_order': {e}"))?;
        db.reorder_template_folders(&space_id, &order)
            .map_err(|e| e.to_string())?;
        reordered_folders = true;
    }

    Ok(json!({
        "renamed_folders": renamed_folders,
        "moved_template_ids": moved_template_ids,
        "updated_template_count": updated_template_count,
        "reordered_folders": reordered_folders,
    }))
}

fn tool_import_curl(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let space_id = required_str(args, "space_id")?;
    let _ = db.get_space(&space_id).map_err(|e| e.to_string())?;
    let curl = required_str(args, "curl")?;
    let save_as_template = optional_bool(args, "save_as_template").unwrap_or(true);
    let folder = optional_str(args, "folder").unwrap_or_default();

    let mut spec = parse_curl(&curl)?;
    normalize_url_query(&mut spec);

    let saved_template = if save_as_template {
        let name = optional_str(args, "name")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("{} {}", spec.method.as_str(), short_url_label(&spec.url)));
        let created = db
            .create_templates(vec![CreateTemplateInput {
                space_id,
                name,
                folder,
                request: spec.to_value(),
                is_pinned: false,
            }])
            .map_err(|e| e.to_string())?;
        let template = created
            .into_iter()
            .next()
            .ok_or_else(|| "Failed to save imported cURL template".to_string())?;
        sync_folder_and_template(db, &template);
        Some(format_template_full(&template))
    } else {
        None
    };

    Ok(json!({
        "request": spec,
        "warnings": Vec::<String>::new(),
        "template": saved_template,
    }))
}

fn short_url_label(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return "Request".into();
    }
    let without_scheme = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(trimmed);
    let path = without_scheme
        .find('/')
        .map(|i| &without_scheme[i..])
        .unwrap_or(without_scheme);
    let path = path.split('?').next().unwrap_or(path);
    if path.is_empty() {
        "/".into()
    } else {
        path.to_string()
    }
}

fn tool_import_openapi(db: &DatabaseManager, args: &Value) -> Result<Value, String> {
    let space_id = required_str(args, "space_id")?;
    let _ = db.get_space(&space_id).map_err(|e| e.to_string())?;
    let content = required_str(args, "content")?;
    let folder_prefix = optional_str(args, "folder_prefix")
        .map(|p| normalize_folder_path(&p))
        .unwrap_or_default();

    let parsed = parse_import_text(&content)?;

    let mut created_environments = Vec::new();
    for env in parsed.environments {
        let created = db
            .create_environment(
                &space_id,
                &env.name,
                &env_variables_to_value(&env.variables),
            )
            .map_err(|e| e.to_string())?;
        let _ = sync::write_environment(db, &created.id);
        created_environments.push(format_environment_masked(&created, false));
    }

    let mut template_inputs = Vec::with_capacity(parsed.templates.len());
    for t in parsed.templates {
        let mut req = t.request;
        normalize_url_query(&mut req);
        let folder = match (folder_prefix.is_empty(), t.folder.is_empty()) {
            (true, _) => normalize_folder_path(&t.folder),
            (false, true) => folder_prefix.clone(),
            (false, false) => normalize_folder_path(&format!("{folder_prefix} / {}", t.folder)),
        };
        template_inputs.push(CreateTemplateInput {
            space_id: space_id.clone(),
            name: t.name,
            folder,
            request: req.to_value(),
            is_pinned: false,
        });
    }

    let mut created_templates = Vec::new();
    if !template_inputs.is_empty() {
        let created = db
            .create_templates(template_inputs)
            .map_err(|e| e.to_string())?;
        for t in created {
            sync_folder_and_template(db, &t);
            created_templates.push(format_template_compact(&t));
        }
    }

    Ok(json!({
        "kind": parsed.kind.label(),
        "name": parsed.name,
        "created_templates": created_templates,
        "created_environments": created_environments,
        "warnings": parsed.warnings,
    }))
}

// ---------------------------------------------------------------------------
// Execution tools

async fn tool_run_template(
    db: &Arc<DatabaseManager>,
    http: &Arc<HttpState>,
    args: &Value,
) -> Result<Value, String> {
    let template_id = required_str(args, "template_id")?;
    let template = db.get_template(&template_id).map_err(|e| e.to_string())?;
    let spec = RequestSpec::from_value(&template.request);
    execute_request(
        db,
        http,
        &template.space_id,
        Some(template.id),
        Some(template.name),
        spec,
        args,
    )
    .await
}

async fn tool_send_request(
    db: &Arc<DatabaseManager>,
    http: &Arc<HttpState>,
    args: &Value,
) -> Result<Value, String> {
    let space_id = required_str(args, "space_id")?;
    let _ = db.get_space(&space_id).map_err(|e| e.to_string())?;
    let raw_request = args
        .get("request")
        .ok_or_else(|| "Missing required argument 'request'".to_string())?;
    let mut spec = RequestSpec::from_value(raw_request);
    normalize_url_query(&mut spec);

    execute_request(db, http, &space_id, None, None, spec, args).await
}

async fn execute_request(
    db: &Arc<DatabaseManager>,
    http: &Arc<HttpState>,
    space_id: &str,
    template_id: Option<String>,
    template_name: Option<String>,
    mut spec: RequestSpec,
    args: &Value,
) -> Result<Value, String> {
    let param_values = optional_param_values(args);
    let explicit_env = optional_str(args, "environment_id");
    let mut target_env = resolve_target_env(db, space_id, explicit_env.as_deref())?;
    let mut env_vars = target_env
        .as_ref()
        .map(|e| env_variables_from_value(&e.variables))
        .unwrap_or_default();

    let timeout_ms = args
        .get("timeout_ms")
        .and_then(Value::as_u64)
        .filter(|&v| v > 0)
        .unwrap_or(30_000);
    let max_body_bytes = args
        .get("max_body_bytes")
        .and_then(Value::as_u64)
        .map(|v| v as usize)
        .unwrap_or(DEFAULT_MAX_BODY_BYTES)
        .clamp(MIN_MAX_BODY_BYTES, MAX_MAX_BODY_BYTES);

    let mut secrets: Vec<String> = Vec::new();
    collect_secrets(&env_vars, &mut secrets);

    let options = SendOptions {
        timeout_ms,
        follow_redirects: true,
        verify_tls: true,
    };
    let env_name = target_env.as_ref().map(|e| e.name.clone());

    let mut combined_report = ScriptExecutionReport::default();
    let mut local_vars: BTreeMap<String, String> = BTreeMap::new();

    if spec.scripts.should_run_before() {
        let before_script = spec.scripts.before.clone();
        let req_clone = spec.clone();
        let params_clone = spec.params.clone();
        let pv_clone = param_values.clone();
        let env_clone = env_vars.clone();
        let script_opts = ScriptExecOptions {
            env_name: env_name.clone(),
            request_name: template_name.clone(),
            send_options: options,
            http_state: Some(Arc::clone(http)),
            request_id: None,
        };
        let before_out = tokio::task::spawn_blocking(move || {
            run_before_script_with_options(
                &before_script,
                &req_clone,
                &params_clone,
                &pv_clone,
                &env_clone,
                &script_opts,
            )
        })
        .await
        .map_err(|e| format!("Before-request script task failed: {e}"))?;

        if !before_out.env_mutations.is_empty() {
            apply_env_mutations_in_db(
                db,
                &mut target_env,
                &mut env_vars,
                &before_out.env_mutations,
            );
            collect_secrets(&env_vars, &mut secrets);
        }
        spec = before_out.request;
        local_vars = before_out.local_vars;
        combined_report = before_out.report;

        if let Some(before_err) = combined_report.before_error.clone() {
            secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
            redact_script_report(&mut combined_report, &secrets);
            let safe_err = redact_secrets(&before_err, &secrets);
            let safe_url = redact_secrets(&spec.url, &secrets);
            let sent_at = Utc::now().to_rfc3339();
            let stored = StoredResponse {
                response: None,
                error: Some(format!("Before-request script failed: {safe_err}")),
                sent_at: sent_at.clone(),
                method: spec.method.as_str().to_string(),
                url: safe_url.clone(),
                truncated: false,
                script_report: Some(combined_report),
            };
            let _ = db.record_history_entry(CreateHistoryInput {
                space_id: space_id.to_string(),
                tab_id: None,
                template_id,
                template_name,
                method: spec.method.as_str().to_string(),
                url: safe_url,
                status: None,
                status_text: String::new(),
                duration_ms: 0,
                size_bytes: 0,
                error: stored.error.clone(),
                request: spec.to_value(),
                param_values: param_values_to_value(&param_values),
                response: Some(stored.to_value()),
                sent_at,
            });
            return Err(format!("Before-request script failed: {safe_err}"));
        }
    }

    let ctx = ResolveContext {
        params: &spec.params,
        param_values: &param_values,
        env: &env_vars,
        locals: if local_vars.is_empty() {
            None
        } else {
            Some(&local_vars)
        },
    };
    let built = build_request(&spec, &ctx);
    let send_input = to_send_input(&built, Uuid::new_v4().to_string(), options);
    let send_result = http::send(http, send_input).await;

    let sent_at = Utc::now().to_rfc3339();
    let mut response_obj: Option<HttpResponse> = None;
    let mut error_msg: Option<String> = None;

    match send_result {
        Ok(resp) => {
            if spec.scripts.should_run_after() {
                let after_script = spec.scripts.after.clone();
                let req_clone = spec.clone();
                let resp_clone = resp.clone();
                let params_clone = spec.params.clone();
                let pv_clone = param_values.clone();
                let env_clone = env_vars.clone();
                let locals_clone = local_vars.clone();
                let script_opts = ScriptExecOptions {
                    env_name: env_name.clone(),
                    request_name: template_name.clone(),
                    send_options: options,
                    http_state: Some(Arc::clone(http)),
                    request_id: None,
                };
                let after_out = tokio::task::spawn_blocking(move || {
                    run_after_script_with_options(
                        &after_script,
                        &req_clone,
                        &resp_clone,
                        &params_clone,
                        &pv_clone,
                        &env_clone,
                        &locals_clone,
                        &script_opts,
                    )
                })
                .await
                .map_err(|e| format!("After-response script task failed: {e}"))?;

                if !after_out.env_mutations.is_empty() {
                    apply_env_mutations_in_db(
                        db,
                        &mut target_env,
                        &mut env_vars,
                        &after_out.env_mutations,
                    );
                    collect_secrets(&env_vars, &mut secrets);
                }
                combined_report.merge_after(after_out.report);
            }
            response_obj = Some(resp);
        }
        Err(err) => {
            error_msg = Some(err);
        }
    }

    secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
    redact_script_report(&mut combined_report, &secrets);

    let redacted_url = redact_secrets(&built.url, &secrets);
    let redacted_req_headers = redact_headers(&built.headers, &secrets);
    let redacted_error = error_msg.as_deref().map(|e| redact_secrets(e, &secrets));

    let (status, status_text, duration_ms, size_bytes) = match &response_obj {
        Some(r) => (
            Some(r.status),
            r.status_text.clone(),
            r.duration_ms as u64,
            r.size_bytes as u64,
        ),
        None => (None, String::new(), 0, 0),
    };

    let stored = StoredResponse {
        response: response_obj.clone(),
        error: redacted_error.clone(),
        sent_at: sent_at.clone(),
        method: built.method.clone(),
        url: redacted_url.clone(),
        truncated: false,
        script_report: (!combined_report.is_empty()).then_some(combined_report.clone()),
    };

    let history_entry = db
        .record_history_entry(CreateHistoryInput {
            space_id: space_id.to_string(),
            tab_id: None,
            template_id: template_id.clone(),
            template_name: template_name.clone(),
            method: built.method.clone(),
            url: redacted_url.clone(),
            status,
            status_text: status_text.clone(),
            duration_ms,
            size_bytes,
            error: redacted_error.clone(),
            request: spec.to_value(),
            param_values: param_values_to_value(&param_values),
            response: Some(stored.to_value()),
            sent_at: sent_at.clone(),
        })
        .ok()
        .map(|h| h.id);

    if let Some(err) = redacted_error {
        return Err(err);
    }

    let resp = response_obj.ok_or_else(|| "No response received".to_string())?;
    let mut payload = Map::new();
    payload.insert("method".into(), Value::String(built.method));
    payload.insert("resolved_url".into(), Value::String(redacted_url));
    payload.insert("request_headers".into(), Value::Array(redacted_req_headers));
    payload.insert("status".into(), json!(resp.status));
    payload.insert("status_text".into(), Value::String(resp.status_text));
    payload.insert("http_version".into(), Value::String(resp.http_version));
    payload.insert("duration_ms".into(), json!(resp.duration_ms));
    payload.insert("size_bytes".into(), json!(resp.size_bytes));
    payload.insert(
        "final_url".into(),
        Value::String(redact_secrets(&resp.final_url, &secrets)),
    );
    payload.insert(
        "headers".into(),
        Value::Array(redact_headers(&resp.headers, &secrets)),
    );
    payload.insert(
        "content_type".into(),
        resp.content_type
            .clone()
            .map(Value::String)
            .unwrap_or(Value::Null),
    );
    payload.insert("unresolved".into(), json!(built.unresolved));
    payload.insert("history_id".into(), json!(history_entry));

    if let Some(text_body) = resp.body {
        let (sliced, truncated) = truncate_utf8(&text_body, max_body_bytes);
        payload.insert(
            "body".into(),
            Value::String(redact_secrets(sliced, &secrets)),
        );
        payload.insert(
            "body_truncated".into(),
            Value::Bool(truncated || resp.truncated),
        );
        payload.insert("binary_summary".into(), Value::Null);
    } else {
        let ct = resp
            .content_type
            .unwrap_or_else(|| "application/octet-stream".into());
        payload.insert("body".into(), Value::Null);
        payload.insert("body_truncated".into(), Value::Bool(resp.truncated));
        payload.insert(
            "binary_summary".into(),
            Value::String(format!("{ct} ({} bytes)", resp.size_bytes)),
        );
    }

    if !combined_report.is_empty() {
        payload.insert(
            "scripts".into(),
            serde_json::to_value(&combined_report).unwrap_or(Value::Null),
        );
    }

    Ok(Value::Object(payload))
}
