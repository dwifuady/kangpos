// {{placeholder}} resolution.
//
// One syntax for both kinds of value: a name declared as a template param is
// filled from the tab's params form; any other name comes from the active
// environment. Postman-style dynamic variables ({{$guid}}, ...) are generated.

use std::collections::{BTreeMap, HashSet};

use chrono::Utc;
use uuid::Uuid;

use crate::{EnvVariable, ParamValues, TemplateParam};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariableSource {
    Param,
    Env,
    Dynamic,
    Unresolved,
}

#[derive(Debug, Clone)]
pub struct ResolveContext<'a> {
    pub params: &'a [TemplateParam],
    pub param_values: &'a ParamValues,
    pub env: &'a [EnvVariable],
    pub locals: Option<&'a BTreeMap<String, String>>,
}

pub const DYNAMIC_VARIABLES: &[&str] = &[
    "$guid",
    "$randomUUID",
    "$timestamp",
    "$isoTimestamp",
    "$randomInt",
];

pub fn is_dynamic_variable(name: &str) -> bool {
    DYNAMIC_VARIABLES.contains(&name)
}

fn evaluate_dynamic(name: &str) -> Option<String> {
    match name {
        "$guid" | "$randomUUID" => Some(Uuid::new_v4().to_string()),
        "$timestamp" => Some(Utc::now().timestamp().to_string()),
        "$isoTimestamp" => Some(Utc::now().to_rfc3339()),
        "$randomInt" => {
            let bytes = *Uuid::new_v4().as_bytes();
            let val = u16::from_le_bytes([bytes[0], bytes[1]]) % 1001;
            Some(val.to_string())
        }
        _ => None,
    }
}

/// Find every `{{name}}` span in `text` as `(start, end, trimmed_name)`.
pub fn find_placeholders(text: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'{' && bytes[i + 1] == b'{' {
            let start = i;
            let content_start = i + 2;
            let mut j = content_start;
            let mut nested_brace = false;
            while j + 1 < bytes.len() {
                if bytes[j] == b'{' {
                    nested_brace = true;
                    break;
                }
                if bytes[j] == b'}' && bytes[j + 1] == b'}' {
                    let inner = text[content_start..j].trim();
                    if !inner.is_empty() && !inner.contains('{') && !inner.contains('}') {
                        out.push((start, j + 2, inner.to_string()));
                    }
                    i = j + 2;
                    nested_brace = false;
                    break;
                }
                j += 1;
            }
            if nested_brace || j + 1 >= bytes.len() {
                i += 2;
            }
        } else {
            i += 1;
        }
    }
    out
}

/// Every placeholder name in `text`, in order of first appearance.
pub fn extract_variables(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (_, _, name) in find_placeholders(text) {
        if seen.insert(name.clone()) {
            out.push(name);
        }
    }
    out
}

pub fn env_lookup<'a>(env: &'a [EnvVariable], name: &str) -> Option<&'a str> {
    let mut found = None;
    for v in env {
        if v.enabled && v.key == name {
            found = Some(v.value.as_str());
        }
    }
    found
}

pub fn classify_variable(name: &str, ctx: &ResolveContext<'_>) -> VariableSource {
    if ctx.locals.is_some_and(|l| l.contains_key(name)) {
        return VariableSource::Env;
    }
    if ctx.params.iter().any(|p| p.name == name) {
        return VariableSource::Param;
    }
    if is_dynamic_variable(name) {
        return VariableSource::Dynamic;
    }
    if env_lookup(ctx.env, name).is_some() {
        return VariableSource::Env;
    }
    VariableSource::Unresolved
}

pub fn param_value<'a>(param: &'a TemplateParam, values: &'a ParamValues) -> &'a str {
    match values.get(&param.name) {
        Some(v) if !v.is_empty() => v.as_str(),
        _ => param.default.as_str(),
    }
}

pub fn resolve_text(text: &str, ctx: &ResolveContext<'_>, unresolved: &mut Vec<String>) -> String {
    resolve_text_inner(text, ctx, unresolved, 0)
}

fn resolve_text_inner(
    text: &str,
    ctx: &ResolveContext<'_>,
    unresolved: &mut Vec<String>,
    depth: u8,
) -> String {
    let spans = find_placeholders(text);
    if spans.is_empty() {
        return text.to_string();
    }

    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;

    for (start, end, name) in spans {
        out.push_str(&text[last..start]);

        let resolved = if let Some(val) = ctx.locals.and_then(|l| l.get(&name)) {
            Some(val.clone())
        } else if let Some(param) = ctx.params.iter().find(|p| p.name == name) {
            Some(param_value(param, ctx.param_values).to_string())
        } else if let Some(dyn_val) = evaluate_dynamic(&name) {
            Some(dyn_val)
        } else {
            env_lookup(ctx.env, &name).map(str::to_string)
        };

        match resolved {
            Some(val) => {
                if depth < 5 && val.contains("{{") {
                    out.push_str(&resolve_text_inner(&val, ctx, unresolved, depth + 1));
                } else {
                    out.push_str(&val);
                }
            }
            None => {
                if !unresolved.contains(&name) {
                    unresolved.push(name);
                }
                out.push_str(&text[start..end]);
            }
        }
        last = end;
    }
    out.push_str(&text[last..]);
    out
}

pub fn missing_required_params<'a>(
    params: &'a [TemplateParam],
    values: &ParamValues,
) -> Vec<&'a TemplateParam> {
    params
        .iter()
        .filter(|p| p.required && param_value(p, values).trim().is_empty())
        .collect()
}

pub fn default_param_values(params: &[TemplateParam]) -> ParamValues {
    params
        .iter()
        .filter(|p| !p.name.trim().is_empty())
        .map(|p| (p.name.clone(), p.default.clone()))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableSuggestion {
    pub name: String,
    pub source: VariableSource,
    pub preview: String,
}

pub fn variable_suggestions(ctx: &ResolveContext<'_>, prefix: &str) -> Vec<VariableSuggestion> {
    let q = prefix.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    let mut push = |name: String, source: VariableSource, preview: String| {
        if name.trim().is_empty() || seen.contains(&name) {
            return;
        }
        if !q.is_empty() && !name.to_ascii_lowercase().contains(&q) {
            return;
        }
        seen.insert(name.clone());
        out.push(VariableSuggestion {
            name,
            source,
            preview,
        });
    };

    for p in ctx.params {
        push(
            p.name.clone(),
            VariableSource::Param,
            param_value(p, ctx.param_values).to_string(),
        );
    }
    for v in ctx.env {
        if v.enabled {
            let preview = if v.is_secret() {
                "••••••".to_string()
            } else {
                v.value.clone()
            };
            push(v.key.clone(), VariableSource::Env, preview);
        }
    }
    for &name in DYNAMIC_VARIABLES {
        push(
            name.to_string(),
            VariableSource::Dynamic,
            "generated on send".to_string(),
        );
    }

    if !q.is_empty() {
        out.sort_by_key(|item| !item.name.to_ascii_lowercase().starts_with(&q));
    }
    out
}

pub fn parse_options(raw: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for part in raw.split([',', '\n']) {
        let opt = part.trim();
        if !opt.is_empty() && seen.insert(opt.to_string()) {
            out.push(opt.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_params_over_env_and_nested_placeholders() {
        let params = vec![TemplateParam {
            name: "id".into(),
            default: "100".into(),
            required: true,
            ..Default::default()
        }];
        let mut values = ParamValues::new();
        values.insert("id".into(), "42".into());
        let env = vec![
            EnvVariable {
                key: "host".into(),
                value: "https://api.example.com".into(),
                enabled: true,
                secret: None,
            },
            EnvVariable {
                key: "baseUrl".into(),
                value: "{{host}}/v1".into(),
                enabled: true,
                secret: None,
            },
            EnvVariable {
                key: "id".into(),
                value: "env-id".into(),
                enabled: true,
                secret: None,
            },
        ];
        let ctx = ResolveContext {
            params: &params,
            param_values: &values,
            env: &env,
            locals: None,
        };
        let mut unresolved = Vec::new();
        let out = resolve_text(
            "{{baseUrl}}/users/{{id}}/{{missing}}",
            &ctx,
            &mut unresolved,
        );
        assert_eq!(out, "https://api.example.com/v1/users/42/{{missing}}");
        assert_eq!(unresolved, vec!["missing"]);
    }

    #[test]
    fn missing_required_detects_empty_params() {
        let params = vec![
            TemplateParam {
                name: "a".into(),
                default: "".into(),
                required: true,
                ..Default::default()
            },
            TemplateParam {
                name: "b".into(),
                default: "fallback".into(),
                required: true,
                ..Default::default()
            },
        ];
        let values = ParamValues::new();
        let missing = missing_required_params(&params, &values);
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0].name, "a");
    }
}
