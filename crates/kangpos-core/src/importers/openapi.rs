// OpenAPI 3.x and Swagger 2.0 importer: one template per operation.

use std::collections::{BTreeMap, HashSet};

use serde_json::{Map, Value};

use crate::importers::{
    ImportKind, ImportResult, ImportedEnvironment, ImportedTemplate, WarningList, add_param,
};
use crate::{
    ApiKeyLocation, AuthSpec, BodyField, BodyFieldKind, BodyType, EnvVariable, HttpMethod,
    InputType, KeyValue, RequestBodySpec, RequestSpec, TemplateParam,
};

const METHODS: &[&str] = &["get", "put", "post", "delete", "options", "head", "patch"];
const MAX_DEPTH: usize = 6;

pub fn is_openapi(doc: &Value) -> bool {
    doc.is_object()
        && (doc.get("openapi").is_some_and(Value::is_string)
            || doc.get("swagger").and_then(Value::as_str) == Some("2.0"))
        && doc.get("paths").is_some_and(Value::is_object)
}

fn deref<'a>(
    doc: &'a Value,
    node: &'a Value,
    warnings: &mut WarningList,
    seen: &mut HashSet<String>,
) -> &'a Value {
    let Some(ref_str) = node.get("$ref").and_then(Value::as_str) else {
        return node;
    };
    if !ref_str.starts_with("#/") {
        warnings.add(format!("External $ref \"{ref_str}\" was not followed"));
        return node;
    }
    if !seen.insert(ref_str.to_string()) {
        return node;
    }
    let mut target = doc;
    for raw in ref_str[2..].split('/') {
        let key = raw.replace("~1", "/").replace("~0", "~");
        match target.get(&key) {
            Some(next) => target = next,
            None => return node,
        }
    }
    deref(doc, target, warnings, seen)
}

fn deref_root<'a>(doc: &'a Value, node: &'a Value, warnings: &mut WarningList) -> &'a Value {
    let mut seen = HashSet::new();
    deref(doc, node, warnings, &mut seen)
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

fn sample_from_schema(
    doc: &Value,
    schema: &Value,
    warnings: &mut WarningList,
    depth: usize,
) -> Value {
    let s = deref_root(doc, schema, warnings);
    if !s.is_object() || depth > MAX_DEPTH {
        return Value::Null;
    }
    if let Some(ex) = s.get("example") {
        return ex.clone();
    }
    if let Some(first) = s
        .get("examples")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
    {
        return first.clone();
    }
    if let Some(def) = s.get("default") {
        return def.clone();
    }
    if let Some(first) = s
        .get("enum")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
    {
        return first.clone();
    }
    if let Some(all_of) = s.get("allOf").and_then(Value::as_array) {
        let mut merged = Map::new();
        for part in all_of {
            if let Value::Object(obj) = sample_from_schema(doc, part, warnings, depth + 1) {
                for (k, v) in obj {
                    merged.insert(k, v);
                }
            }
        }
        return Value::Object(merged);
    }
    if let Some(variant) = s
        .get("oneOf")
        .or_else(|| s.get("anyOf"))
        .and_then(Value::as_array)
        .and_then(|a| a.first())
    {
        return sample_from_schema(doc, variant, warnings, depth + 1);
    }

    let ty = match s.get("type") {
        Some(Value::String(t)) => Some(t.as_str()),
        Some(Value::Array(arr)) => arr.iter().filter_map(Value::as_str).find(|t| *t != "null"),
        _ => None,
    };

    if ty == Some("object") || (ty.is_none() && s.get("properties").is_some()) {
        let mut out = Map::new();
        if let Some(props) = s.get("properties").and_then(Value::as_object) {
            for (k, prop) in props {
                let p = deref_root(doc, prop, warnings);
                if p.get("readOnly").and_then(Value::as_bool).unwrap_or(false) {
                    continue;
                }
                out.insert(k.clone(), sample_from_schema(doc, p, warnings, depth + 1));
            }
        }
        return Value::Object(out);
    }
    if ty == Some("array") {
        let item = s
            .get("items")
            .map(|i| sample_from_schema(doc, i, warnings, depth + 1))
            .unwrap_or(Value::Null);
        return if item.is_null() {
            Value::Array(Vec::new())
        } else {
            Value::Array(vec![item])
        };
    }
    if ty == Some("integer") || ty == Some("number") {
        return Value::Number(0.into());
    }
    if ty == Some("boolean") {
        return Value::Bool(false);
    }
    if ty == Some("string") {
        let sample = match s.get("format").and_then(Value::as_str) {
            Some("date-time") => "2026-01-01T00:00:00Z",
            Some("date") => "2026-01-01",
            Some("email") => "user@example.com",
            Some("uuid") => "00000000-0000-0000-0000-000000000000",
            Some("uri") => "https://example.com",
            _ => "string",
        };
        return Value::String(sample.into());
    }
    Value::Null
}

fn enum_options(doc: &Value, param: &Value, warnings: &mut WarningList) -> Option<Vec<String>> {
    let schema = param
        .get("schema")
        .map(|s| deref_root(doc, s, warnings))
        .unwrap_or(param);
    let raw = schema
        .get("enum")
        .or_else(|| param.get("enum"))
        .and_then(Value::as_array)?;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for v in raw {
        if v.is_null() {
            continue;
        }
        let s = value_to_string(v);
        if seen.insert(s.clone()) {
            out.push(s);
        }
    }
    (!out.is_empty()).then_some(out)
}

fn infer_param_input_type(
    doc: &Value,
    param: &Value,
    options: Option<&[String]>,
    warnings: &mut WarningList,
) -> Option<InputType> {
    if let Some(opts) = options {
        return if opts.len() <= 4 && opts.iter().all(|o| o.chars().count() <= 18) {
            Some(InputType::Radio)
        } else {
            Some(InputType::Select)
        };
    }
    let schema = param
        .get("schema")
        .map(|s| deref_root(doc, s, warnings))
        .unwrap_or(param);
    let ty = match schema.get("type") {
        Some(Value::String(t)) => Some(t.as_str()),
        Some(Value::Array(arr)) => arr.iter().filter_map(Value::as_str).find(|t| *t != "null"),
        _ => None,
    };
    let format = schema.get("format").and_then(Value::as_str);
    match (ty, format) {
        (Some("boolean"), _) => Some(InputType::Boolean),
        (Some("integer") | Some("number"), _) => Some(InputType::Number),
        (Some("string"), Some("date")) => Some(InputType::Date),
        (Some("string"), Some("password")) => Some(InputType::Secret),
        _ => None,
    }
}

fn example_string(doc: &Value, param: &Value, warnings: &mut WarningList) -> String {
    let from_examples = param
        .get("examples")
        .and_then(Value::as_object)
        .and_then(|o| o.values().next())
        .and_then(|v| v.get("value"));
    let schema = param.get("schema").map(|s| deref_root(doc, s, warnings));
    let val = param
        .get("example")
        .or(from_examples)
        .or_else(|| schema.and_then(|s| s.get("example")))
        .or_else(|| schema.and_then(|s| s.get("default")))
        .or_else(|| param.get("default"))
        .or_else(|| param.get("x-example"));
    if let Some(v) = val {
        return value_to_string(v);
    }
    if let Some(first) = schema
        .and_then(|s| s.get("enum"))
        .and_then(Value::as_array)
        .and_then(|a| a.first())
    {
        return value_to_string(first);
    }
    String::new()
}

fn input_default(doc: &Value, param: &Value, example: &str, warnings: &mut WarningList) -> String {
    if enum_options(doc, param, warnings).is_none() {
        return example.to_string();
    }
    let has_declared = param.get("example").is_some()
        || param.get("schema").and_then(|s| s.get("example")).is_some()
        || param.get("schema").and_then(|s| s.get("default")).is_some()
        || param.get("default").is_some()
        || param.get("x-example").is_some()
        || param.get("examples").is_some_and(Value::is_object);
    if has_declared {
        example.to_string()
    } else {
        String::new()
    }
}

fn base_url_of(doc: &Value) -> String {
    if doc.get("swagger").and_then(Value::as_str) == Some("2.0") {
        let scheme = doc
            .get("schemes")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_str)
            .unwrap_or("https");
        let host = doc
            .get("host")
            .and_then(Value::as_str)
            .unwrap_or("localhost");
        let base_path = doc.get("basePath").and_then(Value::as_str).unwrap_or("");
        return format!("{scheme}://{host}{base_path}")
            .trim_end_matches('/')
            .to_string();
    }
    let Some(server) = doc
        .get("servers")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
    else {
        return String::new();
    };
    let Some(raw_url) = server.get("url").and_then(Value::as_str) else {
        return String::new();
    };
    let mut url = raw_url.to_string();
    if let Some(vars) = server.get("variables").and_then(Value::as_object) {
        for (name, var) in vars {
            let def = var.get("default").map(value_to_string).unwrap_or_default();
            url = url.replace(&format!("{{{name}}}"), &def);
        }
    }
    url.trim_end_matches('/').to_string()
}

fn convert_security(
    doc: &Value,
    operation: &Value,
    env_vars: &mut BTreeMap<String, String>,
    warnings: &mut WarningList,
) -> AuthSpec {
    let reqs = operation
        .get("security")
        .or_else(|| doc.get("security"))
        .and_then(Value::as_array);
    let Some(reqs) = reqs else {
        return AuthSpec::None;
    };
    let schemes = doc
        .get("components")
        .and_then(|c| c.get("securitySchemes"))
        .or_else(|| doc.get("securityDefinitions"));
    let Some(schemes) = schemes.and_then(Value::as_object) else {
        return AuthSpec::None;
    };
    for req in reqs {
        let Some(req_obj) = req.as_object() else {
            continue;
        };
        for name in req_obj.keys() {
            let Some(raw_scheme) = schemes.get(name) else {
                continue;
            };
            let scheme = deref_root(doc, raw_scheme, warnings);
            let Some(ty) = scheme.get("type").and_then(Value::as_str) else {
                continue;
            };
            let http_scheme = scheme
                .get("scheme")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            if (ty == "http" && http_scheme == "bearer") || ty == "oauth2" || ty == "openIdConnect"
            {
                if ty != "http" {
                    warnings.add(format!(
                        "{ty} flows are not automated; set {{{{token}}}} in the environment"
                    ));
                }
                env_vars.entry("token".into()).or_default();
                return AuthSpec::Bearer {
                    token: "{{token}}".into(),
                };
            }
            if (ty == "http" && http_scheme == "basic") || ty == "basic" {
                env_vars.entry("username".into()).or_default();
                env_vars.entry("password".into()).or_default();
                return AuthSpec::Basic {
                    username: "{{username}}".into(),
                    password: "{{password}}".into(),
                };
            }
            if ty == "apiKey" {
                let loc = scheme.get("in").and_then(Value::as_str).unwrap_or("header");
                if loc == "cookie" {
                    warnings.add("Cookie API keys are not supported; add a Cookie header by hand");
                    continue;
                }
                env_vars.entry("apiKey".into()).or_default();
                return AuthSpec::ApiKey {
                    key: scheme
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("X-API-Key")
                        .to_string(),
                    value: "{{apiKey}}".into(),
                    location: if loc == "query" {
                        ApiKeyLocation::Query
                    } else {
                        ApiKeyLocation::Header
                    },
                };
            }
        }
    }
    AuthSpec::None
}

fn json_body(doc: &Value, schema: &Value, request: &mut RequestSpec, warnings: &mut WarningList) {
    let s = deref_root(doc, schema, warnings);
    let mut sample = sample_from_schema(doc, s, warnings, 0);
    if let Value::Object(ref mut obj) = sample
        && let Some(required) = s.get("required").and_then(Value::as_array)
    {
        for field_val in required {
            let Some(field) = field_val.as_str() else {
                continue;
            };
            let Some(raw_prop) = s.get("properties").and_then(|p| p.get(field)) else {
                continue;
            };
            let prop = deref_root(doc, raw_prop, warnings);
            let ty = match prop.get("type") {
                Some(Value::String(t)) => Some(t.as_str()),
                Some(Value::Array(arr)) => arr.first().and_then(Value::as_str),
                _ => None,
            };
            if ty != Some("string") {
                continue;
            }
            let has_ex = prop.get("example").is_some() || prop.get("default").is_some();
            let current = obj.get(field).map(value_to_string).unwrap_or_default();
            let opts = enum_options(doc, prop, warnings);
            let input_type = infer_param_input_type(doc, prop, opts.as_deref(), warnings);
            add_param(
                &mut request.params,
                TemplateParam {
                    name: field.to_string(),
                    label: None,
                    default: if has_ex { current } else { String::new() },
                    required: true,
                    description: prop
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    placeholder: None,
                    input_type,
                    options: opts,
                },
            );
            obj.insert(field.to_string(), Value::String(format!("{{{{{field}}}}}")));
        }
    }
    let raw = serde_json::to_string_pretty(&if sample.is_null() {
        serde_json::json!({})
    } else {
        sample
    })
    .unwrap_or_else(|_| "{}".into());
    request.body = RequestBodySpec {
        body_type: BodyType::Json,
        raw,
        fields: Vec::new(),
    };
}

fn form_fields(doc: &Value, schema: &Value, warnings: &mut WarningList) -> Vec<BodyField> {
    let s = deref_root(doc, schema, warnings);
    let Some(props) = s.get("properties").and_then(Value::as_object) else {
        return Vec::new();
    };
    props
        .iter()
        .map(|(k, prop)| {
            let p = deref_root(doc, prop, warnings);
            let is_file = p.get("format").and_then(Value::as_str) == Some("binary")
                || p.get("type").and_then(Value::as_str) == Some("file");
            let val = if is_file {
                String::new()
            } else {
                let sampled = sample_from_schema(doc, p, warnings, 0);
                if sampled.is_null() {
                    String::new()
                } else {
                    value_to_string(&sampled)
                }
            };
            BodyField {
                key: k.clone(),
                value: val,
                enabled: true,
                kind: if is_file {
                    BodyFieldKind::File
                } else {
                    BodyFieldKind::Text
                },
                description: None,
            }
        })
        .collect()
}

fn convert_request_body(
    doc: &Value,
    operation: &Value,
    request: &mut RequestSpec,
    warnings: &mut WarningList,
) {
    if let Some(raw_body) = operation.get("requestBody") {
        let body = deref_root(doc, raw_body, warnings);
        if let Some(content) = body.get("content").and_then(Value::as_object) {
            let keys: Vec<&String> = content.keys().collect();
            let pick = keys
                .iter()
                .find(|k| k.to_ascii_lowercase().contains("json"))
                .or_else(|| {
                    keys.iter()
                        .find(|k| k.as_str() == "application/x-www-form-urlencoded")
                })
                .or_else(|| keys.iter().find(|k| k.as_str() == "multipart/form-data"))
                .or_else(|| keys.first());
            if let Some(pick) = pick {
                let media = content.get(*pick).unwrap_or(&Value::Null);
                let pick_lower = pick.to_ascii_lowercase();
                if pick_lower.contains("json") {
                    let ex = media.get("example").or_else(|| {
                        media
                            .get("examples")
                            .and_then(Value::as_object)
                            .and_then(|o| o.values().next())
                            .and_then(|v| v.get("value"))
                    });
                    if let Some(ex) = ex {
                        request.body = RequestBodySpec {
                            body_type: BodyType::Json,
                            raw: serde_json::to_string_pretty(ex).unwrap_or_default(),
                            fields: Vec::new(),
                        };
                    } else if let Some(schema) = media.get("schema") {
                        json_body(doc, schema, request, warnings);
                    }
                    if pick.as_str() != "application/json" {
                        request.headers.push(KeyValue {
                            key: "Content-Type".into(),
                            value: (*pick).clone(),
                            enabled: true,
                            description: None,
                        });
                    }
                } else if pick.as_str() == "application/x-www-form-urlencoded" {
                    let fields = media
                        .get("schema")
                        .map(|s| form_fields(doc, s, warnings))
                        .unwrap_or_default();
                    request.body = RequestBodySpec {
                        body_type: BodyType::FormUrlencoded,
                        raw: String::new(),
                        fields,
                    };
                } else if pick.as_str() == "multipart/form-data" {
                    let fields = media
                        .get("schema")
                        .map(|s| form_fields(doc, s, warnings))
                        .unwrap_or_default();
                    request.body = RequestBodySpec {
                        body_type: BodyType::Multipart,
                        raw: String::new(),
                        fields,
                    };
                } else if pick_lower.contains("xml") {
                    request.body = RequestBodySpec {
                        body_type: BodyType::Xml,
                        raw: String::new(),
                        fields: Vec::new(),
                    };
                } else {
                    request.body = RequestBodySpec {
                        body_type: BodyType::Text,
                        raw: String::new(),
                        fields: Vec::new(),
                    };
                    request.headers.push(KeyValue {
                        key: "Content-Type".into(),
                        value: (*pick).clone(),
                        enabled: true,
                        description: None,
                    });
                }
                return;
            }
        }
    }

    // Swagger 2: `in: body` / `in: formData`
    let Some(params) = operation.get("parameters").and_then(Value::as_array) else {
        return;
    };
    let resolved: Vec<&Value> = params
        .iter()
        .map(|p| deref_root(doc, p, warnings))
        .collect();
    if let Some(body_param) = resolved
        .iter()
        .find(|p| p.get("in").and_then(Value::as_str) == Some("body"))
        && let Some(schema) = body_param.get("schema")
    {
        json_body(doc, schema, request, warnings);
        return;
    }
    let form_params: Vec<&&Value> = resolved
        .iter()
        .filter(|p| p.get("in").and_then(Value::as_str) == Some("formData"))
        .collect();
    if !form_params.is_empty() {
        let consumes_multipart = operation
            .get("consumes")
            .or_else(|| doc.get("consumes"))
            .and_then(Value::as_array)
            .is_some_and(|a| a.iter().any(|v| v.as_str() == Some("multipart/form-data")));
        let has_file = form_params
            .iter()
            .any(|p| p.get("type").and_then(Value::as_str) == Some("file"));
        let multipart = consumes_multipart || has_file;
        let fields = form_params
            .iter()
            .map(|p| {
                let is_file = p.get("type").and_then(Value::as_str) == Some("file");
                BodyField {
                    key: p
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    value: if is_file {
                        String::new()
                    } else {
                        example_string(doc, p, warnings)
                    },
                    enabled: true,
                    kind: if is_file {
                        BodyFieldKind::File
                    } else {
                        BodyFieldKind::Text
                    },
                    description: None,
                }
            })
            .collect();
        request.body = RequestBodySpec {
            body_type: if multipart {
                BodyType::Multipart
            } else {
                BodyType::FormUrlencoded
            },
            raw: String::new(),
            fields,
        };
    }
}

fn replace_path_braces(path: &str) -> String {
    let mut out = String::with_capacity(path.len() + 8);
    let mut chars = path.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '{' {
            let mut inner = String::new();
            let mut closed = false;
            for ch in chars.by_ref() {
                if ch == '}' {
                    closed = true;
                    break;
                }
                inner.push(ch);
            }
            if closed && !inner.is_empty() {
                out.push_str("{{");
                out.push_str(&inner);
                out.push_str("}}");
            } else {
                out.push('{');
                out.push_str(&inner);
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn import_openapi(doc: &Value) -> ImportResult {
    let mut warnings = WarningList::default();
    let mut templates = Vec::new();
    let mut env_vars = BTreeMap::new();

    if let Some(paths) = doc.get("paths").and_then(Value::as_object) {
        for (path, raw_item) in paths {
            let path_item = deref_root(doc, raw_item, &mut warnings);
            for &method in METHODS {
                let Some(operation) = path_item.get(method) else {
                    continue;
                };
                if operation
                    .get("deprecated")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    warnings.add("Deprecated operations were imported too");
                }
                let mut request = RequestSpec {
                    method: HttpMethod::parse(method).unwrap_or(HttpMethod::GET),
                    url: format!("{{{{baseUrl}}}}{}", replace_path_braces(path)),
                    ..Default::default()
                };

                let mut merged: BTreeMap<String, &Value> = BTreeMap::new();
                for list in [path_item.get("parameters"), operation.get("parameters")] {
                    if let Some(arr) = list.and_then(Value::as_array) {
                        for raw in arr {
                            let p = deref_root(doc, raw, &mut warnings);
                            if let (Some(name), Some(loc)) = (
                                p.get("name").and_then(Value::as_str),
                                p.get("in").and_then(Value::as_str),
                            ) {
                                merged.insert(format!("{loc}:{name}"), p);
                            }
                        }
                    }
                }

                for p in merged.values() {
                    let name = p
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let loc = p.get("in").and_then(Value::as_str).unwrap_or("");
                    let required = p.get("required").and_then(Value::as_bool).unwrap_or(false);
                    let desc = p
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let example = example_string(doc, p, &mut warnings);
                    let opts = enum_options(doc, p, &mut warnings);
                    let input_type = infer_param_input_type(doc, p, opts.as_deref(), &mut warnings);

                    match loc {
                        "path" => {
                            let def = input_default(doc, p, &example, &mut warnings);
                            add_param(
                                &mut request.params,
                                TemplateParam {
                                    name,
                                    label: None,
                                    default: def,
                                    required: true,
                                    description: desc,
                                    placeholder: None,
                                    input_type,
                                    options: opts,
                                },
                            );
                        }
                        "query" | "header" => {
                            if loc == "header"
                                && matches!(
                                    name.to_ascii_lowercase().as_str(),
                                    "authorization" | "content-type" | "accept"
                                )
                            {
                                continue;
                            }
                            let rows = if loc == "query" {
                                &mut request.query
                            } else {
                                &mut request.headers
                            };
                            if required {
                                rows.push(KeyValue {
                                    key: name.clone(),
                                    value: format!("{{{{{name}}}}}"),
                                    enabled: true,
                                    description: desc.clone(),
                                });
                                let def = input_default(doc, p, &example, &mut warnings);
                                add_param(
                                    &mut request.params,
                                    TemplateParam {
                                        name,
                                        label: None,
                                        default: def,
                                        required: true,
                                        description: desc,
                                        placeholder: None,
                                        input_type,
                                        options: opts,
                                    },
                                );
                            } else {
                                rows.push(KeyValue {
                                    key: name,
                                    value: example,
                                    enabled: false,
                                    description: desc,
                                });
                            }
                        }
                        "cookie" => {
                            warnings.add("Cookie parameters are not supported and were skipped");
                        }
                        _ => {}
                    }
                }

                convert_request_body(doc, operation, &mut request, &mut warnings);
                request.auth = convert_security(doc, operation, &mut env_vars, &mut warnings);

                let name = operation
                    .get("summary")
                    .or_else(|| operation.get("operationId"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("{} {path}", method.to_ascii_uppercase()));
                let folder = operation
                    .get("tags")
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();

                templates.push(ImportedTemplate {
                    name,
                    folder,
                    request,
                });
            }
        }
    }

    let api_name = doc
        .get("info")
        .and_then(|i| i.get("title"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("API")
        .to_string();
    let base_url = base_url_of(doc);
    if base_url.is_empty() {
        warnings.add("No server URL in the spec; set baseUrl in the environment");
    }

    let mut variables = vec![EnvVariable {
        key: "baseUrl".into(),
        value: base_url,
        enabled: true,
        secret: None,
    }];
    for (k, v) in env_vars {
        let secret = (k != "username").then_some(true);
        variables.push(EnvVariable {
            key: k,
            value: v,
            enabled: true,
            secret,
        });
    }

    ImportResult {
        kind: ImportKind::OpenApi,
        name: api_name.clone(),
        templates,
        environments: vec![ImportedEnvironment {
            name: api_name,
            variables,
        }],
        warnings: warnings.into_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn infers_typed_input_controls_from_openapi_params() {
        let doc = json!({
            "openapi": "3.0.3",
            "info": { "title": "Typed API" },
            "servers": [{ "url": "https://api.example.com" }],
            "paths": {
                "/items/{mode}/{region}": {
                    "get": {
                        "summary": "List items",
                        "parameters": [
                            { "name": "mode", "in": "path", "required": true, "schema": { "type": "string", "enum": ["fast", "safe"] } },
                            { "name": "region", "in": "path", "required": true, "schema": { "type": "string", "enum": ["us-east-1", "us-west-2", "eu-central-1", "ap-southeast-1", "sa-east-1"] } },
                            { "name": "active", "in": "query", "required": true, "schema": { "type": "boolean" } },
                            { "name": "limit", "in": "query", "required": true, "schema": { "type": "integer" } },
                            { "name": "since", "in": "query", "required": true, "schema": { "type": "string", "format": "date" } },
                            { "name": "pin", "in": "query", "required": true, "schema": { "type": "string", "format": "password" } },
                            { "name": "note", "in": "query", "required": true, "schema": { "type": "string" } }
                        ]
                    }
                }
            }
        });

        let result = import_openapi(&doc);
        assert_eq!(result.templates.len(), 1);
        let params = &result.templates[0].request.params;
        let type_of = |name: &str| {
            params
                .iter()
                .find(|p| p.name == name)
                .and_then(|p| p.input_type)
        };
        assert_eq!(type_of("mode"), Some(InputType::Radio));
        assert_eq!(type_of("region"), Some(InputType::Select));
        assert_eq!(type_of("active"), Some(InputType::Boolean));
        assert_eq!(type_of("limit"), Some(InputType::Number));
        assert_eq!(type_of("since"), Some(InputType::Date));
        assert_eq!(type_of("pin"), Some(InputType::Secret));
        assert_eq!(type_of("note"), None);
    }
}
