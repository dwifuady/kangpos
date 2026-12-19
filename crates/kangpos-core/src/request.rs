// Turn a RequestSpec + ResolveContext into a wire request, plus helpers for
// placeholder discovery, tab titles, cURL export, and response formatting.

use std::collections::HashSet;

use base64::Engine as _;

use crate::http::{MultipartField, RequestBody, SendOptions, SendRequestInput};
use crate::variables::{
    ResolveContext, VariableSource, classify_variable, extract_variables, param_value, resolve_text,
};
use crate::{
    ApiKeyLocation, AuthSpec, BodyType, EnvVariable, KeyValue, ParamValues, RequestSpec,
    TemplateParam,
};

#[derive(Debug, Clone)]
pub struct BuiltRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: RequestBody,
    pub unresolved: Vec<String>,
}

fn enabled_rows(rows: &[KeyValue]) -> impl Iterator<Item = &KeyValue> {
    rows.iter()
        .filter(|r| r.enabled && !r.key.trim().is_empty())
}

fn has_header(headers: &[(String, String)], name: &str) -> bool {
    headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name))
}

fn percent_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Decode valid `%HH` sequences as UTF-8, leaving incomplete `%` sequences
/// and `{{variables}}` untouched.
fn percent_decode_component(input: &str) -> String {
    if !input.contains('%') {
        return input.to_string();
    }
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

/// Split a URL into `(base, Option<query_without_qmark>, hash_with_pound)`.
pub fn strip_query_from_url(url: &str) -> (&str, Option<&str>, &str) {
    let (before_hash, hash) = match url.find('#') {
        Some(idx) => (&url[..idx], &url[idx..]),
        None => (url, ""),
    };
    match before_hash.find('?') {
        Some(idx) => (&before_hash[..idx], Some(&before_hash[idx + 1..]), hash),
        None => (before_hash, None, hash),
    }
}

/// Return the URL with any `?query` removed, preserving `#hash`.
pub fn url_without_query(url: &str) -> String {
    let (base, _, hash) = strip_query_from_url(url);
    format!("{base}{hash}")
}

/// Parse a raw query string (without leading `?`) into `(key, value)` pairs.
pub fn parse_url_query(query: &str) -> Vec<(String, String)> {
    if query.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for segment in query.split('&') {
        if segment.is_empty() {
            continue;
        }
        let (k, v) = match segment.split_once('=') {
            Some((k, v)) => (k, v),
            None => (segment, ""),
        };
        out.push((percent_decode_component(k), percent_decode_component(v)));
    }
    out
}

/// Reconcile the Query tab rows from an edited URL bar value (Postman-style):
/// - Disabled rows in `existing` are preserved in place.
/// - Enabled rows are updated/added/removed to match the URL's `?…` pairs.
pub fn sync_query_from_url(url: &str, existing: &[KeyValue]) -> Vec<KeyValue> {
    let (_, raw_query, _) = strip_query_from_url(url);
    let parsed = raw_query.map(parse_url_query).unwrap_or_default();
    let mut parsed_iter = parsed.into_iter();
    let mut out = Vec::with_capacity(existing.len().max(parsed_iter.len()));

    for row in existing {
        if !row.enabled {
            out.push(row.clone());
            continue;
        }
        if let Some((key, value)) = parsed_iter.next() {
            let description = if row.key == key {
                row.description.clone()
            } else {
                None
            };
            out.push(KeyValue {
                key,
                value,
                enabled: true,
                description,
            });
        }
    }

    for (key, value) in parsed_iter {
        out.push(KeyValue {
            key,
            value,
            enabled: true,
            description: None,
        });
    }

    out
}

/// Format the display URL shown in the URL bar from the base URL and enabled
/// Query rows (keeping `{{variables}}` readable; encoding happens at send time).
pub fn format_url_with_query(url: &str, query: &[KeyValue]) -> String {
    let (base, _, hash) = strip_query_from_url(url);
    let pairs: Vec<String> = enabled_rows(query)
        .map(|row| format!("{}={}", row.key, row.value))
        .collect();
    if pairs.is_empty() {
        format!("{base}{hash}")
    } else {
        format!("{base}?{}{hash}", pairs.join("&"))
    }
}

/// Normalize a legacy `RequestSpec` that has inline `?…` params inside `spec.url`
/// by moving them into `spec.query` (skipping exact duplicates) and stripping
/// `?…` from `spec.url`. Returns `true` if `spec` changed.
pub fn normalize_url_query(spec: &mut RequestSpec) -> bool {
    let (base, raw_query, hash) = strip_query_from_url(&spec.url);
    let Some(qs) = raw_query else {
        return false;
    };
    let parsed = parse_url_query(qs);
    spec.url = format!("{base}{hash}");
    for (key, value) in parsed {
        if key.trim().is_empty() {
            continue;
        }
        let already_present = spec
            .query
            .iter()
            .any(|row| row.enabled && row.key == key && row.value == value);
        if !already_present {
            spec.query.push(KeyValue {
                key,
                value,
                enabled: true,
                description: None,
            });
        }
    }
    true
}

pub fn append_query(url: &str, pairs: &[(String, String)]) -> String {
    if pairs.is_empty() {
        return url.to_string();
    }
    let (base, hash) = match url.find('#') {
        Some(idx) => (&url[..idx], &url[idx..]),
        None => (url, ""),
    };
    let encoded: Vec<String> = pairs
        .iter()
        .map(|(k, v)| {
            format!(
                "{}={}",
                percent_encode_component(k),
                percent_encode_component(v)
            )
        })
        .collect();
    let sep = if base.contains('?') {
        if base.ends_with('?') || base.ends_with('&') {
            ""
        } else {
            "&"
        }
    } else {
        "?"
    };
    format!("{base}{sep}{}{hash}", encoded.join("&"))
}

pub fn with_scheme(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some(pos) = trimmed.find("://") {
        let scheme = &trimmed[..pos];
        if !scheme.is_empty()
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        {
            return trimmed.to_string();
        }
    }
    format!("http://{trimmed}")
}

pub fn build_request(spec: &RequestSpec, ctx: &ResolveContext<'_>) -> BuiltRequest {
    let mut unresolved = Vec::new();
    let mut r = |text: &str| resolve_text(text, ctx, &mut unresolved);

    let mut headers: Vec<(String, String)> = enabled_rows(&spec.headers)
        .map(|h| (r(&h.key), r(&h.value)))
        .collect();
    let mut query: Vec<(String, String)> = enabled_rows(&spec.query)
        .map(|q| (r(&q.key), r(&q.value)))
        .collect();

    match &spec.auth {
        AuthSpec::None => {}
        AuthSpec::Bearer { token } => {
            if !token.trim().is_empty() && !has_header(&headers, "authorization") {
                headers.push(("Authorization".into(), format!("Bearer {}", r(token))));
            }
        }
        AuthSpec::Basic { username, password } => {
            if !has_header(&headers, "authorization") {
                let raw = format!("{}:{}", r(username), r(password));
                let encoded = base64::engine::general_purpose::STANDARD.encode(raw.as_bytes());
                headers.push(("Authorization".into(), format!("Basic {encoded}")));
            }
        }
        AuthSpec::ApiKey {
            key,
            value,
            location,
        } => {
            if !key.trim().is_empty() {
                let rk = r(key);
                let rv = r(value);
                match location {
                    ApiKeyLocation::Query => query.push((rk, rv)),
                    ApiKeyLocation::Header => {
                        if !has_header(&headers, &rk) {
                            headers.push((rk, rv));
                        }
                    }
                }
            }
        }
    }

    let body = match spec.body.body_type {
        BodyType::None => RequestBody::None,
        BodyType::Json | BodyType::Text | BodyType::Xml => RequestBody::Raw {
            content: r(&spec.body.raw),
        },
        BodyType::FormUrlencoded => {
            let content = spec
                .body
                .fields
                .iter()
                .filter(|f| f.enabled && !f.key.trim().is_empty())
                .map(|f| {
                    format!(
                        "{}={}",
                        percent_encode_component(&r(&f.key)),
                        percent_encode_component(&r(&f.value))
                    )
                })
                .collect::<Vec<_>>()
                .join("&");
            RequestBody::Raw { content }
        }
        BodyType::Multipart => RequestBody::Multipart {
            fields: spec
                .body
                .fields
                .iter()
                .filter(|f| f.enabled && !f.key.trim().is_empty())
                .map(|f| MultipartField {
                    name: r(&f.key),
                    value: r(&f.value),
                    kind: f.kind.as_str().to_string(),
                })
                .collect(),
        },
    };

    if let Some(ct) = spec.body.body_type.content_type()
        && !has_header(&headers, "content-type")
    {
        headers.push(("Content-Type".into(), ct.into()));
    }

    let resolved_url = r(&spec.url);
    let url = append_query(&with_scheme(&resolved_url), &query);
    BuiltRequest {
        method: spec.method.as_str().to_string(),
        url,
        headers,
        body,
        unresolved,
    }
}

pub fn to_send_input(
    built: &BuiltRequest,
    request_id: String,
    options: SendOptions,
) -> SendRequestInput {
    SendRequestInput {
        request_id,
        method: built.method.clone(),
        url: built.url.clone(),
        headers: built.headers.clone(),
        body: built.body.clone(),
        options,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedUrlPreview {
    pub url: String,
    pub unresolved: Vec<String>,
}

/// Resolve the request URL (including enabled query params and query-location
/// API key auth) while masking secret environment variables and secret inputs
/// with `"••••••"`.
pub fn preview_resolved_url(spec: &RequestSpec, ctx: &ResolveContext<'_>) -> ResolvedUrlPreview {
    let masked_env: Vec<EnvVariable> = ctx
        .env
        .iter()
        .map(|v| {
            if v.is_secret() {
                EnvVariable {
                    value: "••••••".to_string(),
                    ..v.clone()
                }
            } else {
                v.clone()
            }
        })
        .collect();
    let masked_params: Vec<TemplateParam> = ctx
        .params
        .iter()
        .map(|p| {
            if p.effective_type() == crate::InputType::Secret && !p.default.is_empty() {
                TemplateParam {
                    default: "••••••".to_string(),
                    ..p.clone()
                }
            } else {
                p.clone()
            }
        })
        .collect();
    let mut masked_param_values = ctx.param_values.clone();
    for p in ctx.params {
        if p.effective_type() == crate::InputType::Secret
            && let Some(val) = masked_param_values.get_mut(&p.name)
            && !val.is_empty()
        {
            *val = "••••••".to_string();
        }
    }
    let masked_ctx = ResolveContext {
        params: &masked_params,
        param_values: &masked_param_values,
        env: &masked_env,
        locals: ctx.locals,
    };

    let mut preview_unresolved = Vec::new();
    let mut r = |text: &str| resolve_text(text, &masked_ctx, &mut preview_unresolved);

    let resolved_base = r(&spec.url);
    let url = if resolved_base.trim().is_empty() {
        String::new()
    } else {
        let mut resolved_query: Vec<(String, String)> = enabled_rows(&spec.query)
            .map(|q| (r(&q.key), r(&q.value)))
            .collect();
        if let AuthSpec::ApiKey {
            key,
            value,
            location: ApiKeyLocation::Query,
        } = &spec.auth
            && !key.trim().is_empty()
        {
            resolved_query.push((r(key), r(value)));
        }
        append_query(&with_scheme(&resolved_base), &resolved_query)
    };

    let unresolved = request_variables(spec)
        .into_iter()
        .filter(|name| classify_variable(name, ctx) == VariableSource::Unresolved)
        .collect();

    ResolvedUrlPreview { url, unresolved }
}

pub fn request_variables(spec: &RequestSpec) -> Vec<String> {
    let mut parts = vec![spec.url.as_str(), spec.body.raw.as_str()];
    for row in &spec.query {
        parts.push(&row.key);
        parts.push(&row.value);
    }
    for row in &spec.headers {
        parts.push(&row.key);
        parts.push(&row.value);
    }
    for row in &spec.body.fields {
        parts.push(&row.key);
        parts.push(&row.value);
    }
    match &spec.auth {
        AuthSpec::None => {}
        AuthSpec::Bearer { token } => parts.push(token),
        AuthSpec::Basic { username, password } => {
            parts.push(username);
            parts.push(password);
        }
        AuthSpec::ApiKey { key, value, .. } => {
            parts.push(key);
            parts.push(value);
        }
    }
    extract_variables(&parts.join("\n"))
}

pub fn unused_params(spec: &RequestSpec) -> Vec<TemplateParam> {
    let used: HashSet<String> = request_variables(spec).into_iter().collect();
    spec.params
        .iter()
        .filter(|p| !p.name.trim().is_empty() && !used.contains(&p.name))
        .cloned()
        .collect()
}

pub fn add_params_as_query(spec: &mut RequestSpec, params: &[TemplateParam]) {
    for p in params {
        if !spec.query.iter().any(|q| q.key == p.name) {
            spec.query.push(KeyValue {
                key: p.name.clone(),
                value: format!("{{{{{}}}}}", p.name),
                enabled: true,
                description: p.description.clone(),
            });
        }
    }
}

pub fn key_param_value(spec: &RequestSpec, values: &ParamValues) -> Option<String> {
    let filled: Vec<(&TemplateParam, String)> = spec
        .params
        .iter()
        .map(|p| (p, param_value(p, values).trim().to_string()))
        .filter(|(_, v)| !v.is_empty())
        .collect();
    let (_, val) = filled
        .iter()
        .find(|(p, _)| p.required)
        .or_else(|| filled.first())?;
    if val.chars().count() > 32 {
        let truncated: String = val.chars().take(31).collect();
        Some(format!("{truncated}…"))
    } else {
        Some(val.clone())
    }
}

fn short_path(url: &str) -> String {
    let no_query = url.split(['?', '#']).next().unwrap_or("");
    let no_scheme = match no_query.find("://") {
        Some(idx) => &no_query[idx + 3..],
        None => no_query,
    };
    let no_var_prefix = if no_scheme.starts_with("{{")
        && let Some(end) = no_scheme.find("}}")
    {
        &no_scheme[end + 2..]
    } else {
        no_scheme
    };
    let path = match no_var_prefix.find('/') {
        Some(idx) => &no_var_prefix[idx..],
        None => no_var_prefix,
    };
    if path.is_empty() {
        "/".to_string()
    } else {
        path.to_string()
    }
}

pub fn tab_title(
    custom_title: Option<&str>,
    template_name: Option<&str>,
    spec: &RequestSpec,
    values: &ParamValues,
) -> String {
    if let Some(custom) = custom_title.map(str::trim).filter(|s| !s.is_empty()) {
        return custom.to_string();
    }
    let key = key_param_value(spec, values);
    if let Some(tpl) = template_name.map(str::trim).filter(|s| !s.is_empty()) {
        return match key {
            Some(k) => format!("{tpl} · {k}"),
            None => tpl.to_string(),
        };
    }
    if spec.url.trim().is_empty() {
        return "New request".to_string();
    }
    format!("{} {}", spec.method.as_str(), short_path(&spec.url))
}

fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

pub fn to_curl(built: &BuiltRequest) -> String {
    let mut lines = vec![format!(
        "curl -X {} {}",
        built.method,
        shell_quote(&built.url)
    )];
    for (k, v) in &built.headers {
        lines.push(format!("  -H {}", shell_quote(&format!("{k}: {v}"))));
    }
    match &built.body {
        RequestBody::None => {}
        RequestBody::Raw { content } if !content.is_empty() => {
            lines.push(format!("  --data-raw {}", shell_quote(content)));
        }
        RequestBody::Raw { .. } => {}
        RequestBody::Multipart { fields } => {
            for f in fields {
                let arg = if f.kind == "file" {
                    format!("{}=@{}", f.name, f.value)
                } else {
                    format!("{}={}", f.name, f.value)
                };
                lines.push(format!("  -F {}", shell_quote(&arg)));
            }
        }
    }
    lines.join(" \\\n")
}

pub fn pretty_format_json(raw: &str) -> Option<String> {
    let parsed: serde_json::Value = serde_json::from_str(raw).ok()?;
    serde_json::to_string_pretty(&parsed).ok()
}

pub fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub fn format_duration(ms: u128) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else {
        format!("{:.2} s", ms as f64 / 1000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EnvVariable, HttpMethod};

    #[test]
    fn builds_request_with_auth_query_and_curl() {
        let mut spec = RequestSpec {
            method: HttpMethod::POST,
            url: "{{baseUrl}}/contacts/{{id}}".into(),
            auth: AuthSpec::Bearer {
                token: "{{token}}".into(),
            },
            ..Default::default()
        };
        spec.query.push(KeyValue {
            key: "expand".into(),
            value: "details".into(),
            enabled: true,
            description: None,
        });
        spec.body.body_type = BodyType::Json;
        spec.body.raw = r#"{"ok":true}"#.into();
        spec.params.push(TemplateParam {
            name: "id".into(),
            default: "10045".into(),
            required: true,
            ..Default::default()
        });

        let env = vec![
            EnvVariable {
                key: "baseUrl".into(),
                value: "https://api.example.com".into(),
                enabled: true,
                secret: None,
            },
            EnvVariable {
                key: "token".into(),
                value: "secret-tok".into(),
                enabled: true,
                secret: Some(true),
            },
        ];
        let values = ParamValues::new();
        let ctx = ResolveContext {
            params: &spec.params,
            param_values: &values,
            env: &env,
            locals: None,
        };
        let built = build_request(&spec, &ctx);
        assert_eq!(
            built.url,
            "https://api.example.com/contacts/10045?expand=details"
        );
        assert!(
            built
                .headers
                .iter()
                .any(|(k, v)| k == "Authorization" && v == "Bearer secret-tok")
        );
        assert!(
            built
                .headers
                .iter()
                .any(|(k, v)| k == "Content-Type" && v == "application/json")
        );

        let curl = to_curl(&built);
        assert!(
            curl.contains("curl -X POST 'https://api.example.com/contacts/10045?expand=details'")
        );
        assert!(curl.contains("--data-raw '{\"ok\":true}'"));

        assert_eq!(
            tab_title(None, Some("Get contact"), &spec, &values),
            "Get contact · 10045"
        );
    }

    #[test]
    fn two_way_url_query_sync_preserves_disabled_rows_and_vars() {
        let existing = vec![
            KeyValue {
                key: "q".into(),
                value: "old".into(),
                enabled: true,
                description: Some("Search term".into()),
            },
            KeyValue {
                key: "debug".into(),
                value: "1".into(),
                enabled: false,
                description: None,
            },
        ];

        // URL -> Query: updates enabled row (keeping description), keeps disabled row, appends new row.
        let synced = sync_query_from_url(
            "{{base_url}}/products/search?q={{searchQuery}}&page=2&tag=hello%20world#top",
            &existing,
        );
        assert_eq!(synced.len(), 4);
        assert_eq!(synced[0].key, "q");
        assert_eq!(synced[0].value, "{{searchQuery}}");
        assert!(synced[0].enabled);
        assert_eq!(synced[0].description.as_deref(), Some("Search term"));
        assert_eq!(synced[1].key, "debug");
        assert!(!synced[1].enabled);
        assert_eq!(synced[2].key, "page");
        assert_eq!(synced[2].value, "2");
        assert_eq!(synced[3].key, "tag");
        assert_eq!(synced[3].value, "hello world");

        // Query -> URL: omits disabled row, keeps {{vars}} literal, preserves #hash.
        let display = format_url_with_query("{{base_url}}/products/search#top", &synced);
        assert_eq!(
            display,
            "{{base_url}}/products/search?q={{searchQuery}}&page=2&tag=hello world#top"
        );

        // Removing all enabled rows strips `?` cleanly.
        let disabled_only = vec![KeyValue {
            key: "debug".into(),
            value: "1".into(),
            enabled: false,
            description: None,
        }];
        assert_eq!(
            format_url_with_query("{{base_url}}/products/search?old=1", &disabled_only),
            "{{base_url}}/products/search"
        );
    }

    #[test]
    fn normalize_url_query_moves_inline_params_without_duplicates() {
        let mut spec = RequestSpec {
            url: "{{base_url}}/products/search?q={{searchQuery}}&limit=10".into(),
            query: vec![KeyValue {
                key: "q".into(),
                value: "{{searchQuery}}".into(),
                enabled: true,
                description: None,
            }],
            ..Default::default()
        };
        assert!(normalize_url_query(&mut spec));
        assert_eq!(spec.url, "{{base_url}}/products/search");
        assert_eq!(spec.query.len(), 2);
        assert_eq!(spec.query[0].key, "q");
        assert_eq!(spec.query[1].key, "limit");
        assert_eq!(spec.query[1].value, "10");
        assert!(!normalize_url_query(&mut spec));
    }

    #[test]
    fn preview_resolved_url_masks_secrets_and_reports_unresolved_across_request() {
        let mut spec = RequestSpec {
            method: HttpMethod::POST,
            url: "{{baseUrl}}/users/{{userId}}".into(),
            auth: AuthSpec::ApiKey {
                key: "api_key".into(),
                value: "{{apiKey}}".into(),
                location: ApiKeyLocation::Query,
            },
            ..Default::default()
        };
        spec.query.push(KeyValue {
            key: "filter".into(),
            value: "active".into(),
            enabled: true,
            description: None,
        });
        spec.query.push(KeyValue {
            key: "ignored".into(),
            value: "nope".into(),
            enabled: false,
            description: None,
        });
        spec.headers.push(KeyValue {
            key: "X-Trace".into(),
            value: "{{missingHeaderVar}}".into(),
            enabled: true,
            description: None,
        });
        spec.body.body_type = BodyType::Json;
        spec.body.raw = r#"{"org":"{{missingBodyVar}}"}"#.into();
        spec.params.push(TemplateParam {
            name: "userId".into(),
            default: "7".into(),
            required: true,
            ..Default::default()
        });

        let mut values = ParamValues::new();
        values.insert("userId".into(), "42".into());

        let env = vec![
            EnvVariable {
                key: "baseUrl".into(),
                value: "https://api.example.com".into(),
                enabled: true,
                secret: None,
            },
            EnvVariable {
                key: "apiKey".into(),
                value: "super-secret-value".into(),
                enabled: true,
                secret: Some(true),
            },
        ];
        let ctx = ResolveContext {
            params: &spec.params,
            param_values: &values,
            env: &env,
            locals: None,
        };

        let preview = preview_resolved_url(&spec, &ctx);
        assert!(!preview.url.contains("super-secret-value"));
        assert!(
            preview
                .url
                .starts_with("https://api.example.com/users/42?filter=active&api_key=")
        );
        // Verify masked bullet placeholder is encoded in query string (not raw secret).
        assert!(
            preview
                .url
                .contains("%E2%80%A2%E2%80%A2%E2%80%A2%E2%80%A2%E2%80%A2%E2%80%A2")
        );
        assert!(!preview.url.contains("ignored="));
        assert_eq!(
            preview.unresolved,
            vec!["missingBodyVar".to_string(), "missingHeaderVar".to_string()]
        );

        // Empty base URL stays empty while still detecting unresolved vars elsewhere.
        let mut empty_url_spec = spec.clone();
        empty_url_spec.url = "   ".into();
        let empty_preview = preview_resolved_url(&empty_url_spec, &ctx);
        assert_eq!(empty_preview.url, "");
        assert_eq!(
            empty_preview.unresolved,
            vec!["missingBodyVar".to_string(), "missingHeaderVar".to_string()]
        );
    }
}
