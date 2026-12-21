// Postman collection (v2.0 / v2.1) and environment importers.

use serde_json::Value;

use crate::importers::{
    ImportKind, ImportResult, ImportedEnvironment, ImportedTemplate, WarningList, add_param,
};
use crate::{
    ApiKeyLocation, AuthSpec, BodyField, BodyFieldKind, BodyType, EnvVariable, HttpMethod,
    KeyValue, RequestBodySpec, RequestScripts, RequestSpec, TemplateParam,
};

pub fn is_postman_collection(doc: &Value) -> bool {
    doc.is_object()
        && doc.get("info").is_some_and(Value::is_object)
        && doc.get("item").is_some_and(Value::is_array)
}

pub fn is_postman_environment(doc: &Value) -> bool {
    doc.is_object()
        && doc.get("values").is_some_and(Value::is_array)
        && doc.get("name").is_some_and(Value::is_string)
        && doc.get("info").is_none()
}

fn as_str(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

fn extract_description(v: Option<&Value>) -> Option<String> {
    let v = v?;
    if let Some(s) = v.as_str() {
        return (!s.is_empty()).then(|| s.to_string());
    }
    v.get("content")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn to_rows(list: Option<&Value>) -> Vec<KeyValue> {
    let Some(items) = list.and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter(|r| r.is_object())
        .map(|r| KeyValue {
            key: as_str(r.get("key")),
            value: as_str(r.get("value")),
            enabled: !r.get("disabled").and_then(Value::as_bool).unwrap_or(false),
            description: extract_description(r.get("description")),
        })
        .collect()
}

fn auth_value(auth: &Value, kind: &str, key: &str) -> String {
    let Some(section) = auth.get(kind) else {
        return String::new();
    };
    if let Some(arr) = section.as_array() {
        for entry in arr {
            if entry.get("key").and_then(Value::as_str) == Some(key) {
                return as_str(entry.get("value"));
            }
        }
        String::new()
    } else if let Some(obj) = section.as_object() {
        as_str(obj.get(key))
    } else {
        String::new()
    }
}

fn convert_auth(auth: Option<&Value>, warnings: &mut WarningList) -> Option<AuthSpec> {
    let auth = auth.filter(|v| v.is_object())?;
    let kind = auth.get("type")?.as_str()?;
    match kind {
        "inherit" => None,
        "noauth" => Some(AuthSpec::None),
        "bearer" => Some(AuthSpec::Bearer {
            token: auth_value(auth, "bearer", "token"),
        }),
        "basic" => Some(AuthSpec::Basic {
            username: auth_value(auth, "basic", "username"),
            password: auth_value(auth, "basic", "password"),
        }),
        "apikey" => {
            let key = auth_value(auth, "apikey", "key");
            Some(AuthSpec::ApiKey {
                key: if key.is_empty() {
                    "X-API-Key".into()
                } else {
                    key
                },
                value: auth_value(auth, "apikey", "value"),
                location: if auth_value(auth, "apikey", "in") == "query" {
                    ApiKeyLocation::Query
                } else {
                    ApiKeyLocation::Header
                },
            })
        }
        other => {
            warnings.add(format!(
                "Auth type \"{other}\" is not supported; those requests have no auth"
            ));
            Some(AuthSpec::None)
        }
    }
}

struct PathVar {
    key: String,
    value: String,
    description: Option<String>,
}

struct UrlParts {
    url: String,
    query: Vec<KeyValue>,
    path_vars: Vec<PathVar>,
}

fn convert_url(url: Option<&Value>) -> UrlParts {
    let Some(url) = url else {
        return UrlParts {
            url: String::new(),
            query: Vec::new(),
            path_vars: Vec::new(),
        };
    };
    if let Some(s) = url.as_str() {
        return split_raw_url(s, Vec::new(), Vec::new());
    }
    let mut raw = as_str(url.get("raw"));
    if raw.is_empty() {
        let host = match url.get("host") {
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("."),
            other => as_str(other),
        };
        let path = match url.get("path") {
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("/"),
            other => as_str(other),
        };
        let protocol = url
            .get("protocol")
            .and_then(Value::as_str)
            .map(|p| format!("{p}://"))
            .unwrap_or_default();
        let port = url
            .get("port")
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
            .map(|p| format!(":{p}"))
            .unwrap_or_default();
        let slash_path = if path.is_empty() {
            String::new()
        } else {
            format!("/{path}")
        };
        raw = format!("{protocol}{host}{port}{slash_path}");
    }
    let vars = url
        .get("variable")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|v| PathVar {
                    key: as_str(v.get("key")),
                    value: as_str(v.get("value")),
                    description: extract_description(v.get("description")),
                })
                .collect()
        })
        .unwrap_or_default();

    split_raw_url(&raw, to_rows(url.get("query")), vars)
}

fn split_raw_url(raw: &str, mut query: Vec<KeyValue>, mut path_vars: Vec<PathVar>) -> UrlParts {
    let (base_raw, qs) = match raw.find('?') {
        Some(idx) => (&raw[..idx], Some(&raw[idx + 1..])),
        None => (raw, None),
    };
    if let Some(qs) = qs
        && query.is_empty()
    {
        for pair in qs.split('&').filter(|p| !p.is_empty()) {
            let (k, v) = match pair.find('=') {
                Some(eq) => (&pair[..eq], &pair[eq + 1..]),
                None => (pair, ""),
            };
            query.push(KeyValue {
                key: k.to_string(),
                value: v.to_string(),
                enabled: true,
                description: None,
            });
        }
    }

    // Replace `/:id` path segments with `/{{id}}`.
    let mut url = String::with_capacity(base_raw.len());
    let chars: Vec<char> = base_raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '/'
            && i + 2 < chars.len()
            && chars[i + 1] == ':'
            && (chars[i + 2].is_ascii_alphabetic() || chars[i + 2] == '_')
        {
            let mut end = i + 3;
            while end < chars.len()
                && (chars[end].is_ascii_alphanumeric() || chars[end] == '_' || chars[end] == '-')
            {
                end += 1;
            }
            let name: String = chars[i + 2..end].iter().collect();
            if !path_vars.iter().any(|v| v.key == name) {
                path_vars.push(PathVar {
                    key: name.clone(),
                    value: String::new(),
                    description: None,
                });
            }
            url.push_str("/{{");
            url.push_str(&name);
            url.push_str("}}");
            i = end;
        } else {
            url.push(chars[i]);
            i += 1;
        }
    }

    UrlParts {
        url,
        query,
        path_vars,
    }
}

fn convert_body(body: Option<&Value>, request: &mut RequestSpec, warnings: &mut WarningList) {
    let Some(body) = body.filter(|v| v.is_object()) else {
        return;
    };
    if body
        .get("disabled")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return;
    }
    let mode = body.get("mode").and_then(Value::as_str).unwrap_or("");
    match mode {
        "raw" => {
            let lang = body
                .get("options")
                .and_then(|o| o.get("raw"))
                .and_then(|r| r.get("language"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let raw = as_str(body.get("raw"));
            let trimmed = raw.trim_start();
            let looks_json = trimmed.starts_with('{') || trimmed.starts_with('[');
            let body_type = if lang == "json" || (lang.is_empty() && looks_json) {
                BodyType::Json
            } else if lang == "xml" {
                BodyType::Xml
            } else {
                BodyType::Text
            };
            request.body = RequestBodySpec {
                body_type,
                raw,
                fields: Vec::new(),
            };
        }
        "urlencoded" => {
            let fields = to_rows(body.get("urlencoded"))
                .into_iter()
                .map(|r| BodyField {
                    key: r.key,
                    value: r.value,
                    enabled: r.enabled,
                    kind: BodyFieldKind::Text,
                    description: r.description,
                })
                .collect();
            request.body = RequestBodySpec {
                body_type: BodyType::FormUrlencoded,
                raw: String::new(),
                fields,
            };
        }
        "formdata" => {
            let mut fields = Vec::new();
            if let Some(arr) = body.get("formdata").and_then(Value::as_array) {
                for f in arr {
                    let is_file = f.get("type").and_then(Value::as_str) == Some("file");
                    let src = match f.get("src") {
                        Some(Value::Array(a)) => as_str(a.first()),
                        other => as_str(other),
                    };
                    if is_file && src.is_empty() {
                        warnings.add(
                            "Some multipart file fields had no file path; pick the file in the Body tab",
                        );
                    }
                    fields.push(BodyField {
                        key: as_str(f.get("key")),
                        value: if is_file { src } else { as_str(f.get("value")) },
                        enabled: !f.get("disabled").and_then(Value::as_bool).unwrap_or(false),
                        kind: if is_file {
                            BodyFieldKind::File
                        } else {
                            BodyFieldKind::Text
                        },
                        description: extract_description(f.get("description")),
                    });
                }
            }
            request.body = RequestBodySpec {
                body_type: BodyType::Multipart,
                raw: String::new(),
                fields,
            };
        }
        "graphql" => {
            let query = as_str(body.get("graphql").and_then(|g| g.get("query")));
            let vars_raw = as_str(body.get("graphql").and_then(|g| g.get("variables")));
            let vars: Value =
                serde_json::from_str(&vars_raw).unwrap_or_else(|_| serde_json::json!({}));
            let raw = serde_json::to_string_pretty(&serde_json::json!({
                "query": query,
                "variables": vars
            }))
            .unwrap_or_default();
            request.body = RequestBodySpec {
                body_type: BodyType::Json,
                raw,
                fields: Vec::new(),
            };
        }
        "file" => {
            warnings.add(
                "Binary file bodies are not supported; those requests were imported without a body",
            );
        }
        _ => {}
    }
}

fn event_script(item: &Value, listen: &str) -> String {
    let Some(events) = item.get("event").and_then(Value::as_array) else {
        return String::new();
    };
    let mut blocks = Vec::new();
    for ev in events {
        if ev.get("listen").and_then(Value::as_str) != Some(listen)
            || ev.get("disabled").and_then(Value::as_bool).unwrap_or(false)
        {
            continue;
        }
        let code = match ev.get("script").and_then(|s| s.get("exec")) {
            Some(Value::Array(lines)) => lines
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n"),
            other => as_str(other),
        };
        if !code.trim().is_empty() {
            blocks.push(code);
        }
    }
    blocks.join("\n\n")
}

fn labelled_script(source: &str, code: &str) -> String {
    let trimmed = code.trim();
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("// From {source}\n{trimmed}")
    }
}

fn parse_header_block(block: &str) -> Vec<KeyValue> {
    block
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|line| {
            let (k, v) = match line.find(':') {
                Some(c) => (line[..c].trim(), line[c + 1..].trim()),
                None => (line, ""),
            };
            KeyValue {
                key: k.to_string(),
                value: v.to_string(),
                enabled: true,
                description: None,
            }
        })
        .collect()
}

fn convert_request(
    item: &Value,
    inherited_auth: &AuthSpec,
    before_scripts: &[String],
    after_scripts: &[String],
    warnings: &mut WarningList,
) -> RequestSpec {
    let mut request = RequestSpec::default();
    let req_val = item.get("request");
    let src_obj = match req_val {
        Some(Value::String(u)) => {
            request.url = u.clone();
            return request;
        }
        Some(v) if v.is_object() => v,
        _ => return request,
    };

    let method_str = as_str(src_obj.get("method"));
    let method_upper = if method_str.is_empty() {
        "GET".to_string()
    } else {
        method_str.to_ascii_uppercase()
    };
    match HttpMethod::parse(&method_upper) {
        Some(m) => request.method = m,
        None => {
            warnings.add(format!(
                "Method {method_upper} is not supported; imported as GET"
            ));
            request.method = HttpMethod::GET;
        }
    }

    let url = convert_url(src_obj.get("url"));
    request.url = url.url;
    request.query = url.query;
    for v in url.path_vars {
        let is_ref = v.value.starts_with("{{") && v.value.ends_with("}}");
        add_param(
            &mut request.params,
            TemplateParam {
                name: v.key,
                label: None,
                default: if is_ref { String::new() } else { v.value },
                required: true,
                description: v.description,
                placeholder: None,
                input_type: None,
                options: None,
            },
        );
    }

    request.headers = match src_obj.get("header") {
        Some(Value::String(block)) => parse_header_block(block),
        other => to_rows(other),
    };
    convert_body(src_obj.get("body"), &mut request, warnings);
    request.auth =
        convert_auth(src_obj.get("auth"), warnings).unwrap_or_else(|| inherited_auth.clone());

    let mut before = before_scripts.to_vec();
    let item_before = event_script(item, "prerequest");
    if !item_before.trim().is_empty() {
        before.push(item_before);
    }
    let mut after = after_scripts.to_vec();
    let item_after = event_script(item, "test");
    if !item_after.trim().is_empty() {
        after.push(item_after);
    }
    let join = |list: Vec<String>| {
        list.into_iter()
            .filter(|s| !s.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    };
    request.scripts = RequestScripts {
        before: join(before),
        after: join(after),
        ..Default::default()
    };
    let all_scripts = format!("{}\n{}", request.scripts.before, request.scripts.after);
    if all_scripts.contains("pm.cookies") {
        warnings.add("Some scripts use pm.cookies, which KangPos does not support");
    }
    if all_scripts.contains("pm.vault") {
        warnings.add("Some scripts use pm.vault, which KangPos does not support");
    }
    if all_scripts.contains("setNextRequest") || all_scripts.contains("pm.execution.") {
        warnings.add("Some scripts control run order (setNextRequest / pm.execution); KangPos runs one request at a time");
    }
    request
}

pub fn import_postman_collection(doc: &Value) -> ImportResult {
    let mut warnings = WarningList::default();
    let mut templates = Vec::new();
    let root_auth = convert_auth(doc.get("auth"), &mut warnings).unwrap_or(AuthSpec::None);
    let collection_name = {
        let s = as_str(doc.get("info").and_then(|i| i.get("name")));
        if s.is_empty() {
            "Postman collection".into()
        } else {
            s
        }
    };
    let root_before = vec![labelled_script(
        &format!("collection \"{collection_name}\""),
        &event_script(doc, "prerequest"),
    )];
    let root_after = vec![labelled_script(
        &format!("collection \"{collection_name}\""),
        &event_script(doc, "test"),
    )];

    #[allow(clippy::too_many_arguments)]
    fn walk(
        items: &[Value],
        folder_path: &[String],
        auth: &AuthSpec,
        before: &[String],
        after: &[String],
        templates: &mut Vec<ImportedTemplate>,
        warnings: &mut WarningList,
    ) {
        for item in items {
            if !item.is_object() {
                continue;
            }
            if let Some(children) = item.get("item").and_then(Value::as_array) {
                let folder_auth =
                    convert_auth(item.get("auth"), warnings).unwrap_or_else(|| auth.clone());
                let folder_name = {
                    let s = as_str(item.get("name"));
                    if s.is_empty() { "Folder".into() } else { s }
                };
                let mut next_path = folder_path.to_vec();
                next_path.push(folder_name.clone());
                let mut next_before = before.to_vec();
                next_before.push(labelled_script(
                    &format!("folder \"{folder_name}\""),
                    &event_script(item, "prerequest"),
                ));
                let mut next_after = after.to_vec();
                next_after.push(labelled_script(
                    &format!("folder \"{folder_name}\""),
                    &event_script(item, "test"),
                ));
                walk(
                    children,
                    &next_path,
                    &folder_auth,
                    &next_before,
                    &next_after,
                    templates,
                    warnings,
                );
            } else if item.get("request").is_some() {
                let name = {
                    let s = as_str(item.get("name"));
                    if s.is_empty() { "Request".into() } else { s }
                };
                templates.push(ImportedTemplate {
                    name,
                    folder: folder_path.join(" / "),
                    request: convert_request(item, auth, before, after, warnings),
                });
            }
        }
    }

    if let Some(items) = doc.get("item").and_then(Value::as_array) {
        walk(
            items,
            &[],
            &root_auth,
            &root_before,
            &root_after,
            &mut templates,
            &mut warnings,
        );
    }

    let collection_vars: Vec<EnvVariable> = doc
        .get("variable")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|v| !as_str(v.get("key")).is_empty())
                .map(|v| EnvVariable {
                    key: as_str(v.get("key")),
                    value: as_str(v.get("value")),
                    enabled: !v.get("disabled").and_then(Value::as_bool).unwrap_or(false),
                    secret: None,
                })
                .collect()
        })
        .unwrap_or_default();

    let environments = if collection_vars.is_empty() {
        Vec::new()
    } else {
        vec![ImportedEnvironment {
            name: format!("{collection_name} variables"),
            variables: collection_vars,
        }]
    };

    ImportResult {
        kind: ImportKind::PostmanCollection,
        name: collection_name,
        templates,
        environments,
        warnings: warnings.into_vec(),
    }
}

pub fn import_postman_environment(doc: &Value) -> ImportResult {
    let variables: Vec<EnvVariable> = doc
        .get("values")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|v| !as_str(v.get("key")).is_empty())
                .map(|v| EnvVariable {
                    key: as_str(v.get("key")),
                    value: as_str(v.get("value")),
                    enabled: v.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                    secret: (v.get("type").and_then(Value::as_str) == Some("secret"))
                        .then_some(true),
                })
                .collect()
        })
        .unwrap_or_default();
    let name = {
        let s = as_str(doc.get("name"));
        if s.is_empty() {
            "Environment".into()
        } else {
            s
        }
    };
    ImportResult {
        kind: ImportKind::PostmanEnvironment,
        name: name.clone(),
        templates: Vec::new(),
        environments: vec![ImportedEnvironment { name, variables }],
        warnings: Vec::new(),
    }
}
