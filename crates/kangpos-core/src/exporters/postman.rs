// Postman Collection v2.1.0 and Environment JSON exporters.

use chrono::Utc;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::folder_tree::{FolderNode, build_folder_tree};
use crate::request::format_url_with_query;
use crate::storage::{Environment, Template, TemplateFolder};
use crate::{
    ApiKeyLocation, AuthSpec, BodyFieldKind, BodyType, EnvVariable, KeyValue, RequestSpec,
    env_variables_from_value,
};

pub const POSTMAN_COLLECTION_V2_1_SCHEMA: &str =
    "https://schema.getpostman.com/json/collection/v2.1.0/collection.json";

/// Export options for building a Postman Collection v2.1 document.
#[derive(Debug, Clone, Default)]
pub struct PostmanCollectionExportOptions {
    pub description: Option<String>,
    /// Optional collection-level variables to attach (e.g. from an environment).
    pub variables: Vec<EnvVariable>,
    /// Whether to include raw values for variables marked as `secret`.
    /// When `false` (recommended default), secret variable values are exported as `""`.
    pub include_secrets: bool,
}

/// Export a set of templates and folders into a Postman Collection v2.1.0 JSON value.
///
/// Nested folders (`Contacts / Admin`) are exported as nested Postman folder items,
/// preserving folder order and template sort order.
pub fn export_postman_collection(
    collection_name: &str,
    templates: &[Template],
    folders: &[TemplateFolder],
    options: &PostmanCollectionExportOptions,
) -> Value {
    let folder_order: Vec<String> = folders.iter().map(|f| f.path.clone()).collect();
    let (roots, loose) = build_folder_tree(templates, &folder_order);

    let mut items = Vec::with_capacity(roots.len() + loose.len());
    for root in &roots {
        items.push(folder_node_to_postman(root));
    }
    for tpl in &loose {
        items.push(template_to_postman_item(tpl));
    }

    let mut info = Map::new();
    info.insert(
        "_postman_id".into(),
        Value::String(Uuid::new_v4().to_string()),
    );
    info.insert(
        "name".into(),
        Value::String(if collection_name.trim().is_empty() {
            "KangPos Collection".to_string()
        } else {
            collection_name.to_string()
        }),
    );
    if let Some(desc) = options
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        info.insert("description".into(), Value::String(desc.to_string()));
    }
    info.insert(
        "schema".into(),
        Value::String(POSTMAN_COLLECTION_V2_1_SCHEMA.to_string()),
    );

    let mut doc = Map::new();
    doc.insert("info".into(), Value::Object(info));
    doc.insert("item".into(), Value::Array(items));

    if !options.variables.is_empty() {
        let vars: Vec<Value> = options
            .variables
            .iter()
            .filter(|v| !v.key.trim().is_empty())
            .map(|v| {
                let mut obj = Map::new();
                obj.insert("key".into(), Value::String(v.key.clone()));
                obj.insert(
                    "value".into(),
                    Value::String(if v.is_secret() && !options.include_secrets {
                        String::new()
                    } else {
                        v.value.clone()
                    }),
                );
                if v.is_secret() {
                    obj.insert("type".into(), Value::String("secret".into()));
                } else {
                    obj.insert("type".into(), Value::String("string".into()));
                }
                if !v.enabled {
                    obj.insert("disabled".into(), Value::Bool(true));
                }
                Value::Object(obj)
            })
            .collect();
        if !vars.is_empty() {
            doc.insert("variable".into(), Value::Array(vars));
        }
    }

    Value::Object(doc)
}

/// Export a KangPos environment into a Postman Environment JSON value.
///
/// When `include_secrets` is `false`, variables marked `secret` keep `"type": "secret"`
/// and have their `"value"` exported as `""` so credentials never leak unexpectedly.
pub fn export_postman_environment(env: &Environment, include_secrets: bool) -> Value {
    let vars = env_variables_from_value(&env.variables);
    export_postman_environment_parts(&env.id, &env.name, &vars, include_secrets)
}

pub fn export_postman_environment_parts(
    id: &str,
    name: &str,
    variables: &[EnvVariable],
    include_secrets: bool,
) -> Value {
    let values: Vec<Value> = variables
        .iter()
        .filter(|v| !v.key.trim().is_empty())
        .map(|v| {
            let value = if v.is_secret() && !include_secrets {
                String::new()
            } else {
                v.value.clone()
            };
            json!({
                "key": v.key,
                "value": value,
                "type": if v.is_secret() { "secret" } else { "default" },
                "enabled": v.enabled,
            })
        })
        .collect();

    json!({
        "id": if id.trim().is_empty() { Uuid::new_v4().to_string() } else { id.to_string() },
        "name": if name.trim().is_empty() { "Environment" } else { name },
        "values": values,
        "_postman_variable_scope": "environment",
        "_postman_exported_at": Utc::now().to_rfc3339(),
        "_postman_exported_using": format!("KangPos/{}", env!("CARGO_PKG_VERSION")),
    })
}

fn folder_node_to_postman(node: &FolderNode) -> Value {
    let mut children = Vec::with_capacity(node.children.len() + node.templates.len());
    for child in &node.children {
        children.push(folder_node_to_postman(child));
    }
    for tpl in &node.templates {
        children.push(template_to_postman_item(tpl));
    }
    json!({
        "name": node.name,
        "item": children,
    })
}

fn template_to_postman_item(tpl: &Template) -> Value {
    let spec = RequestSpec::from_value(&tpl.request);
    request_spec_to_postman_item(&tpl.name, &spec)
}

pub fn request_spec_to_postman_item(name: &str, spec: &RequestSpec) -> Value {
    let mut item = Map::new();
    item.insert("name".into(), Value::String(name.to_string()));

    let events = scripts_to_postman_events(spec);
    if !events.is_empty() {
        item.insert("event".into(), Value::Array(events));
    }

    let mut req = Map::new();
    if let Some(auth) = auth_to_postman(&spec.auth) {
        req.insert("auth".into(), auth);
    }
    req.insert("method".into(), Value::String(spec.method.as_str().into()));
    req.insert(
        "header".into(),
        Value::Array(kv_rows_to_postman(&spec.headers)),
    );
    if let Some(body) = body_to_postman(spec) {
        req.insert("body".into(), body);
    }
    req.insert("url".into(), url_to_postman(&spec.url, &spec.query));

    item.insert("request".into(), Value::Object(req));
    item.insert("response".into(), Value::Array(Vec::new()));
    Value::Object(item)
}

fn kv_rows_to_postman(rows: &[KeyValue]) -> Vec<Value> {
    rows.iter()
        .filter(|r| !r.key.is_empty() || !r.value.is_empty())
        .map(|r| {
            let mut obj = Map::new();
            obj.insert("key".into(), Value::String(r.key.clone()));
            obj.insert("value".into(), Value::String(r.value.clone()));
            obj.insert("type".into(), Value::String("text".into()));
            if !r.enabled {
                obj.insert("disabled".into(), Value::Bool(true));
            }
            if let Some(desc) = r
                .description
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                obj.insert("description".into(), Value::String(desc.to_string()));
            }
            Value::Object(obj)
        })
        .collect()
}

fn auth_to_postman(auth: &AuthSpec) -> Option<Value> {
    match auth {
        AuthSpec::None => None,
        AuthSpec::Bearer { token } => Some(json!({
            "type": "bearer",
            "bearer": [
                { "key": "token", "value": token, "type": "string" }
            ]
        })),
        AuthSpec::Basic { username, password } => Some(json!({
            "type": "basic",
            "basic": [
                { "key": "username", "value": username, "type": "string" },
                { "key": "password", "value": password, "type": "string" }
            ]
        })),
        AuthSpec::ApiKey {
            key,
            value,
            location,
        } => Some(json!({
            "type": "apikey",
            "apikey": [
                { "key": "key", "value": key, "type": "string" },
                { "key": "value", "value": value, "type": "string" },
                {
                    "key": "in",
                    "value": match location {
                        ApiKeyLocation::Header => "header",
                        ApiKeyLocation::Query => "query",
                    },
                    "type": "string"
                }
            ]
        })),
    }
}

fn body_to_postman(spec: &RequestSpec) -> Option<Value> {
    match spec.body.body_type {
        BodyType::None => None,
        BodyType::Json | BodyType::Xml | BodyType::Text => {
            let lang = match spec.body.body_type {
                BodyType::Json => "json",
                BodyType::Xml => "xml",
                _ => "text",
            };
            Some(json!({
                "mode": "raw",
                "raw": spec.body.raw,
                "options": {
                    "raw": {
                        "language": lang
                    }
                }
            }))
        }
        BodyType::FormUrlencoded => {
            let rows: Vec<Value> = spec
                .body
                .fields
                .iter()
                .filter(|f| !f.key.is_empty() || !f.value.is_empty())
                .map(|f| {
                    let mut obj = Map::new();
                    obj.insert("key".into(), Value::String(f.key.clone()));
                    obj.insert("value".into(), Value::String(f.value.clone()));
                    obj.insert("type".into(), Value::String("text".into()));
                    if !f.enabled {
                        obj.insert("disabled".into(), Value::Bool(true));
                    }
                    if let Some(desc) = f
                        .description
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        obj.insert("description".into(), Value::String(desc.to_string()));
                    }
                    Value::Object(obj)
                })
                .collect();
            Some(json!({
                "mode": "urlencoded",
                "urlencoded": rows,
            }))
        }
        BodyType::Multipart => {
            let rows: Vec<Value> = spec
                .body
                .fields
                .iter()
                .filter(|f| !f.key.is_empty() || !f.value.is_empty())
                .map(|f| {
                    let mut obj = Map::new();
                    obj.insert("key".into(), Value::String(f.key.clone()));
                    match f.kind {
                        BodyFieldKind::File => {
                            obj.insert("type".into(), Value::String("file".into()));
                            obj.insert("src".into(), Value::String(f.value.clone()));
                        }
                        BodyFieldKind::Text => {
                            obj.insert("type".into(), Value::String("text".into()));
                            obj.insert("value".into(), Value::String(f.value.clone()));
                        }
                    }
                    if !f.enabled {
                        obj.insert("disabled".into(), Value::Bool(true));
                    }
                    if let Some(desc) = f
                        .description
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        obj.insert("description".into(), Value::String(desc.to_string()));
                    }
                    Value::Object(obj)
                })
                .collect();
            Some(json!({
                "mode": "formdata",
                "formdata": rows,
            }))
        }
    }
}

fn url_to_postman(base_url: &str, query: &[KeyValue]) -> Value {
    let base_trimmed = base_url.trim();
    let base_without_qs = base_trimmed.split('?').next().unwrap_or(base_trimmed);
    let raw = format_url_with_query(base_without_qs, query);

    let mut obj = Map::new();
    obj.insert("raw".into(), Value::String(raw));

    // Decompose protocol / host / port / path carefully while preserving `{{vars}}`.
    let (protocol, rest) = match base_without_qs.split_once("://") {
        Some((scheme, after))
            if !scheme.is_empty()
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) =>
        {
            (Some(scheme), after)
        }
        _ => (None, base_without_qs),
    };

    if let Some(proto) = protocol {
        obj.insert("protocol".into(), Value::String(proto.to_string()));
    }

    if !rest.is_empty() {
        let (authority, path_part) = match rest.find('/') {
            Some(idx) => (&rest[..idx], &rest[idx + 1..]),
            None => (rest, ""),
        };

        if !authority.is_empty() {
            // Only split `:port` when there is a numeric port outside `{{...}}`.
            let (host_str, port_str) = split_host_port(authority);
            let host_parts: Vec<Value> = if host_str.starts_with("{{") && host_str.ends_with("}}") {
                vec![Value::String(host_str.to_string())]
            } else {
                host_str
                    .split('.')
                    .filter(|s| !s.is_empty())
                    .map(|s| Value::String(s.to_string()))
                    .collect()
            };
            if !host_parts.is_empty() {
                obj.insert("host".into(), Value::Array(host_parts));
            }
            if let Some(port) = port_str {
                obj.insert("port".into(), Value::String(port.to_string()));
            }
        }

        if !path_part.is_empty() {
            let path_parts: Vec<Value> = path_part
                .split('/')
                .map(|s| Value::String(s.to_string()))
                .collect();
            obj.insert("path".into(), Value::Array(path_parts));
        }
    }

    let query_rows: Vec<Value> = query
        .iter()
        .filter(|r| !r.key.is_empty() || !r.value.is_empty())
        .map(|r| {
            let mut q = Map::new();
            q.insert("key".into(), Value::String(r.key.clone()));
            q.insert("value".into(), Value::String(r.value.clone()));
            if !r.enabled {
                q.insert("disabled".into(), Value::Bool(true));
            }
            if let Some(desc) = r
                .description
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                q.insert("description".into(), Value::String(desc.to_string()));
            }
            Value::Object(q)
        })
        .collect();
    if !query_rows.is_empty() {
        obj.insert("query".into(), Value::Array(query_rows));
    }

    Value::Object(obj)
}

fn split_host_port(authority: &str) -> (&str, Option<&str>) {
    if let Some(colon) = authority.rfind(':') {
        let host = &authority[..colon];
        let port = &authority[colon + 1..];
        if !host.is_empty()
            && !port.is_empty()
            && !port.contains('}')
            && port.chars().all(|c| c.is_ascii_digit())
        {
            return (host, Some(port));
        }
    }
    (authority, None)
}

fn scripts_to_postman_events(spec: &RequestSpec) -> Vec<Value> {
    let mut events = Vec::new();
    if spec.scripts.has_before() {
        let lines: Vec<Value> = spec
            .scripts
            .before
            .lines()
            .map(|l| Value::String(l.to_string()))
            .collect();
        let mut ev = Map::new();
        ev.insert("listen".into(), Value::String("prerequest".into()));
        if !spec.scripts.before_enabled {
            ev.insert("disabled".into(), Value::Bool(true));
        }
        ev.insert(
            "script".into(),
            json!({
                "type": "text/javascript",
                "exec": lines,
            }),
        );
        events.push(Value::Object(ev));
    }
    if spec.scripts.has_after() {
        let lines: Vec<Value> = spec
            .scripts
            .after
            .lines()
            .map(|l| Value::String(l.to_string()))
            .collect();
        let mut ev = Map::new();
        ev.insert("listen".into(), Value::String("test".into()));
        if !spec.scripts.after_enabled {
            ev.insert("disabled".into(), Value::Bool(true));
        }
        ev.insert(
            "script".into(),
            json!({
                "type": "text/javascript",
                "exec": lines,
            }),
        );
        events.push(Value::Object(ev));
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::importers::postman::{
        import_postman_collection, import_postman_environment, is_postman_collection,
        is_postman_environment,
    };
    use crate::{BodyField, HttpMethod, RequestBodySpec, RequestScripts};

    fn make_template(
        id: &str,
        name: &str,
        folder: &str,
        sort_order: i64,
        spec: RequestSpec,
    ) -> Template {
        Template {
            id: id.into(),
            space_id: "space-1".into(),
            name: name.into(),
            folder: folder.into(),
            request: spec.to_value(),
            is_pinned: false,
            sort_order,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    fn make_folder(id: &str, path: &str, sort_order: i64) -> TemplateFolder {
        TemplateFolder {
            id: id.into(),
            space_id: "space-1".into(),
            path: path.into(),
            sort_order,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn exports_collection_with_nested_folders_auth_bodies_scripts_and_round_trips() {
        let t1 = make_template(
            "t1",
            "Create Contact",
            "Contacts / Admin",
            0,
            RequestSpec {
                method: HttpMethod::POST,
                url: "{{baseUrl}}/contacts/{{id}}".into(),
                query: vec![
                    KeyValue {
                        key: "expand".into(),
                        value: "details".into(),
                        enabled: true,
                        description: Some("Expand nested".into()),
                    },
                    KeyValue {
                        key: "draft".into(),
                        value: "1".into(),
                        enabled: false,
                        description: None,
                    },
                ],
                headers: vec![KeyValue {
                    key: "X-Trace".into(),
                    value: "{{$guid}}".into(),
                    enabled: true,
                    description: None,
                }],
                body: RequestBodySpec {
                    body_type: BodyType::Json,
                    raw: r#"{"name":"Ada"}"#.into(),
                    fields: Vec::new(),
                },
                auth: AuthSpec::Bearer {
                    token: "{{token}}".into(),
                },
                params: Vec::new(),
                scripts: RequestScripts {
                    before: "console.log('before');".into(),
                    after: "pm.test('ok', () => {});".into(),
                    before_enabled: true,
                    after_enabled: true,
                },
            },
        );
        let t2 = make_template(
            "t2",
            "Upload Avatar",
            "",
            0,
            RequestSpec {
                method: HttpMethod::PUT,
                url: "https://api.example.com:8443/v1/avatar".into(),
                query: Vec::new(),
                headers: Vec::new(),
                body: RequestBodySpec {
                    body_type: BodyType::Multipart,
                    raw: String::new(),
                    fields: vec![
                        BodyField {
                            key: "caption".into(),
                            value: "profile".into(),
                            enabled: true,
                            kind: BodyFieldKind::Text,
                            description: None,
                        },
                        BodyField {
                            key: "file".into(),
                            value: "/tmp/avatar.png".into(),
                            enabled: true,
                            kind: BodyFieldKind::File,
                            description: None,
                        },
                    ],
                },
                auth: AuthSpec::ApiKey {
                    key: "X-API-Key".into(),
                    value: "{{apiKey}}".into(),
                    location: ApiKeyLocation::Header,
                },
                params: Vec::new(),
                scripts: RequestScripts::default(),
            },
        );

        let folders = vec![
            make_folder("f1", "Contacts", 0),
            make_folder("f2", "Contacts / Admin", 1),
        ];

        let opts = PostmanCollectionExportOptions {
            description: Some("Exported from KangPos".into()),
            variables: vec![
                EnvVariable {
                    key: "baseUrl".into(),
                    value: "https://api.example.com".into(),
                    enabled: true,
                    secret: None,
                },
                EnvVariable {
                    key: "token".into(),
                    value: "super-secret".into(),
                    enabled: true,
                    secret: Some(true),
                },
            ],
            include_secrets: false,
        };

        let exported = export_postman_collection("Payments API", &[t1, t2], &folders, &opts);
        assert!(is_postman_collection(&exported));
        assert_eq!(exported["info"]["name"], "Payments API");
        assert_eq!(exported["info"]["schema"], POSTMAN_COLLECTION_V2_1_SCHEMA);
        // Secret variable value must be blank when include_secrets = false.
        assert_eq!(exported["variable"][0]["value"], "https://api.example.com");
        assert_eq!(exported["variable"][1]["value"], "");
        assert_eq!(exported["variable"][1]["type"], "secret");

        // Round-trip through KangPos's own Postman importer.
        let imported = import_postman_collection(&exported);
        assert_eq!(imported.name, "Payments API");
        assert_eq!(imported.templates.len(), 2);

        let imp1 = &imported.templates[0];
        assert_eq!(imp1.name, "Create Contact");
        assert_eq!(imp1.folder, "Contacts / Admin");
        assert_eq!(imp1.request.method, HttpMethod::POST);
        assert_eq!(imp1.request.url, "{{baseUrl}}/contacts/{{id}}");
        assert_eq!(imp1.request.query.len(), 2);
        assert!(imp1.request.query[0].enabled);
        assert!(!imp1.request.query[1].enabled);
        assert_eq!(imp1.request.headers.len(), 1);
        assert_eq!(imp1.request.body.body_type, BodyType::Json);
        assert_eq!(imp1.request.body.raw, r#"{"name":"Ada"}"#);
        assert_eq!(
            imp1.request.auth,
            AuthSpec::Bearer {
                token: "{{token}}".into()
            }
        );
        assert_eq!(imp1.request.scripts.before, "console.log('before');");
        assert_eq!(imp1.request.scripts.after, "pm.test('ok', () => {});");

        let imp2 = &imported.templates[1];
        assert_eq!(imp2.name, "Upload Avatar");
        assert_eq!(imp2.folder, "");
        assert_eq!(imp2.request.method, HttpMethod::PUT);
        assert_eq!(imp2.request.url, "https://api.example.com:8443/v1/avatar");
        assert_eq!(imp2.request.body.body_type, BodyType::Multipart);
        assert_eq!(imp2.request.body.fields.len(), 2);
        assert_eq!(imp2.request.body.fields[1].kind, BodyFieldKind::File);
        assert_eq!(imp2.request.body.fields[1].value, "/tmp/avatar.png");
        assert_eq!(
            imp2.request.auth,
            AuthSpec::ApiKey {
                key: "X-API-Key".into(),
                value: "{{apiKey}}".into(),
                location: ApiKeyLocation::Header,
            }
        );
    }

    #[test]
    fn exports_postman_environment_and_strips_secrets_by_default() {
        let env = Environment {
            id: "env-1".into(),
            space_id: "space-1".into(),
            name: "Production".into(),
            variables: json!([
                { "key": "baseUrl", "value": "https://prod.example.com", "enabled": true },
                { "key": "apiKey", "value": "top-secret-999", "enabled": true, "secret": true },
                { "key": "debug", "value": "false", "enabled": false }
            ]),
            sort_order: 0,
            created_at: String::new(),
            updated_at: String::new(),
        };

        let safe = export_postman_environment(&env, false);
        assert!(is_postman_environment(&safe));
        assert_eq!(safe["name"], "Production");
        assert_eq!(safe["values"][0]["value"], "https://prod.example.com");
        assert_eq!(safe["values"][1]["type"], "secret");
        assert_eq!(safe["values"][1]["value"], "");
        assert_eq!(safe["values"][2]["enabled"], false);

        let full = export_postman_environment(&env, true);
        assert_eq!(full["values"][1]["value"], "top-secret-999");

        let imported = import_postman_environment(&safe);
        assert_eq!(imported.environments.len(), 1);
        assert_eq!(imported.environments[0].name, "Production");
        assert_eq!(imported.environments[0].variables.len(), 3);
        assert!(imported.environments[0].variables[1].is_secret());
        assert_eq!(imported.environments[0].variables[1].value, "");
        assert!(!imported.environments[0].variables[2].enabled);
    }
}
