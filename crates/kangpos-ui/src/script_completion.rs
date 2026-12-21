use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};

use anyhow::Result;
use gpui_kit::component::input::{CompletionProvider, Rope, RopeExt};
use gpui_kit::{App, Task, Window};
use kangpos_core::http::HttpResponse;
use kangpos_core::{EnvVariable, ParamValues, RequestSpec};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit,
    Range, TextEdit,
};
use serde_json::Value;

use crate::completion::{VariableCompletionSnapshot, VariableKind, match_variable_completion};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptPhase {
    Before,
    After,
}

#[derive(Debug, Clone, Default)]
pub struct ScriptCompletionSnapshot {
    pub vars: VariableCompletionSnapshot,
    pub response_json: Option<Value>,
    pub response_headers: Vec<(String, String)>,
    pub request_headers: Vec<String>,
    pub request_query: Vec<String>,
}

impl ScriptCompletionSnapshot {
    pub fn from_active(
        request: &RequestSpec,
        param_values: &ParamValues,
        env_vars: &[EnvVariable],
        response: Option<&HttpResponse>,
    ) -> Self {
        let vars = VariableCompletionSnapshot::from_active(&request.params, param_values, env_vars);
        let request_headers = request
            .headers
            .iter()
            .filter(|h| h.enabled && !h.key.trim().is_empty())
            .map(|h| h.key.trim().to_string())
            .collect();
        let request_query = request
            .query
            .iter()
            .filter(|q| q.enabled && !q.key.trim().is_empty())
            .map(|q| q.key.trim().to_string())
            .collect();
        let (response_json, response_headers) = match response {
            Some(resp) => {
                let parsed = resp
                    .body
                    .as_deref()
                    .and_then(|b| serde_json::from_str::<Value>(b).ok());
                (parsed, resp.headers.clone())
            }
            None => (None, Vec::new()),
        };
        Self {
            vars,
            response_json,
            response_headers,
            request_headers,
            request_query,
        }
    }
}

pub struct KangPosScriptCompletionProvider {
    snapshot: Arc<RwLock<ScriptCompletionSnapshot>>,
    phase: ScriptPhase,
}

impl KangPosScriptCompletionProvider {
    pub fn new(snapshot: Arc<RwLock<ScriptCompletionSnapshot>>, phase: ScriptPhase) -> Self {
        Self { snapshot, phase }
    }
}

impl CompletionProvider for KangPosScriptCompletionProvider {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _trigger: CompletionContext,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<CompletionResponse>> {
        let rope = text.clone();
        let snap = self.snapshot.read().map(|g| g.clone()).unwrap_or_default();
        let phase = self.phase;

        cx.background_executor().spawn(async move {
            let full = rope.to_string();
            let Some(result) = compute_script_completions(&full, offset, phase, &snap) else {
                return Ok(CompletionResponse::Array(Vec::new()));
            };

            let items: Vec<CompletionItem> = result
                .items
                .into_iter()
                .enumerate()
                .map(|(idx, item)| {
                    let start_pos = rope.offset_to_position(item.replace_start);
                    let end_pos = rope.offset_to_position(item.replace_end);
                    CompletionItem {
                        label: item.label,
                        kind: Some(item.kind),
                        detail: Some(item.detail),
                        filter_text: Some(item.filter_text),
                        sort_text: Some(format!("{idx:04}")),
                        text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                            range: Range::new(start_pos, end_pos),
                            new_text: item.insert_text,
                        })),
                        ..Default::default()
                    }
                })
                .collect();

            Ok(CompletionResponse::Array(items))
        })
    }

    fn is_completion_trigger(&self, _offset: usize, new_text: &str, _cx: &mut App) -> bool {
        matches!(new_text, "." | "{" | "$" | "'" | "\"" | "`")
            || new_text
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptSuggestion {
    pub label: String,
    pub insert_text: String,
    pub filter_text: String,
    pub kind: CompletionItemKind,
    pub detail: String,
    pub replace_start: usize,
    pub replace_end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptCompletionResult {
    pub items: Vec<ScriptSuggestion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum JsonStep {
    Key(String),
    Index(usize),
}

#[derive(Debug, Default)]
struct ScriptBindings {
    var_helpers: HashSet<String>,
    response_vars: HashSet<String>,
    json_paths: HashMap<String, Vec<JsonStep>>,
    locals: Vec<(String, String)>,
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || c == '$'
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

fn is_valid_js_ident(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) if is_ident_start(first) => chars.all(is_ident_char),
        _ => false,
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let clean = s.replace(['\r', '\n'], " ");
    let mut chars = clean.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn describe_json_value(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => format!("boolean · {b}"),
        Value::Number(n) => format!("number · {n}"),
        Value::String(s) => format!("string · \"{}\"", truncate_str(s, 26)),
        Value::Array(arr) => {
            if let Some(Value::Object(map)) = arr.first() {
                let keys: Vec<&str> = map.keys().take(3).map(String::as_str).collect();
                let suffix = if map.len() > 3 { ", …" } else { "" };
                format!(
                    "array[{}] · [{{ {}{} }}]",
                    arr.len(),
                    keys.join(", "),
                    suffix
                )
            } else {
                format!("array[{}]", arr.len())
            }
        }
        Value::Object(map) => {
            let keys: Vec<&str> = map.keys().take(4).map(String::as_str).collect();
            let suffix = if map.len() > 4 { ", …" } else { "" };
            if keys.is_empty() {
                "object · {}".to_string()
            } else {
                format!("object · {{ {}{} }}", keys.join(", "), suffix)
            }
        }
    }
}

fn json_value_kind(v: &Value) -> CompletionItemKind {
    match v {
        Value::Object(_) => CompletionItemKind::STRUCT,
        Value::Array(_) => CompletionItemKind::ENUM,
        _ => CompletionItemKind::PROPERTY,
    }
}

fn resolve_json_value<'a>(root: &'a Value, steps: &[JsonStep]) -> Option<&'a Value> {
    let mut cur = root;
    for step in steps {
        match step {
            JsonStep::Key(k) => {
                cur = cur.as_object()?.get(k)?;
            }
            JsonStep::Index(i) => {
                let arr = cur.as_array()?;
                cur = arr.get(*i).or_else(|| arr.first())?;
            }
        }
    }
    Some(cur)
}

/// Parse an access chain such as `body.user.roles[0]` or `pm.response.json().data`
/// into `(root_expr, Vec<JsonStep>)` when it resolves to a JSON path.
fn parse_json_expr(expr: &str, bindings: &ScriptBindings) -> Option<Vec<JsonStep>> {
    let trimmed = expr.trim().trim_end_matches(';').trim();
    if trimmed.is_empty() {
        return None;
    }

    // Direct response JSON root expressions.
    for prefix in [
        "pm.response.json()",
        "JSON.parse(responseBody)",
        "JSON.parse(pm.response.text())",
    ] {
        if trimmed == prefix {
            return Some(Vec::new());
        }
        if let Some(rest) = trimmed.strip_prefix(prefix)
            && (rest.starts_with('.') || rest.starts_with('['))
        {
            return parse_json_suffix(rest, Vec::new());
        }
    }

    // Variable rooted in an already-known JSON binding (e.g. `body`, `body.user`, `body.items[0]`).
    let ident_len = trimmed
        .char_indices()
        .take_while(|&(i, c)| {
            if i == 0 {
                is_ident_start(c)
            } else {
                is_ident_char(c)
            }
        })
        .map(|(i, c)| i + c.len_utf8())
        .last()?;
    let root_ident = &trimmed[..ident_len];
    let base = bindings.json_paths.get(root_ident)?.clone();
    let rest = &trimmed[ident_len..];
    if rest.is_empty() {
        Some(base)
    } else if rest.starts_with('.') || rest.starts_with('[') {
        parse_json_suffix(rest, base)
    } else {
        None
    }
}

fn parse_json_suffix(mut rest: &str, mut steps: Vec<JsonStep>) -> Option<Vec<JsonStep>> {
    while !rest.is_empty() {
        if let Some(after_dot) = rest.strip_prefix('.') {
            let after_dot = after_dot.trim_start();
            let len = after_dot
                .char_indices()
                .take_while(|&(i, c)| {
                    if i == 0 {
                        is_ident_start(c)
                    } else {
                        is_ident_char(c)
                    }
                })
                .map(|(i, c)| i + c.len_utf8())
                .last()?;
            steps.push(JsonStep::Key(after_dot[..len].to_string()));
            rest = &after_dot[len..];
        } else {
            let after_br = rest.strip_prefix('[')?;
            let close = after_br.find(']')?;
            let inside = after_br[..close].trim();
            if let Ok(idx) = inside.parse::<usize>() {
                steps.push(JsonStep::Index(idx));
            } else if (inside.starts_with('\'') && inside.ends_with('\''))
                || (inside.starts_with('"') && inside.ends_with('"'))
            {
                let key = &inside[1..inside.len() - 1];
                steps.push(JsonStep::Key(key.to_string()));
            } else {
                // Unknown dynamic index like `items[i]` -> assume element 0 shape.
                steps.push(JsonStep::Index(0));
            }
            rest = &after_br[close + 1..];
        }
    }
    Some(steps)
}

fn analyze_script_bindings(text: &str) -> ScriptBindings {
    let mut bindings = ScriptBindings::default();
    let mut seen_locals = HashSet::new();

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }

        // 1. Variable declarations: `const/let/var ... = ...`
        if let Some(rest) = strip_decl_keyword(line) {
            // Destructuring: `const { a, b: alias } = expr`
            if let Some(after_open) = rest.strip_prefix('{')
                && let Some(close_idx) = after_open.find('}')
            {
                let inner = &after_open[..close_idx];
                let after_brace = after_open[close_idx + 1..].trim_start();
                if let Some(rhs) = after_brace.strip_prefix('=') {
                    let rhs_expr = rhs.trim().trim_end_matches(';').trim();
                    let base_path = parse_json_expr(rhs_expr, &bindings);
                    for part in inner.split(',') {
                        let p = part.trim();
                        if p.is_empty() {
                            continue;
                        }
                        let (prop_name, local_name) = match p.split_once(':') {
                            Some((k, v)) => {
                                (k.trim(), v.trim().split('=').next().unwrap_or("").trim())
                            }
                            None => {
                                let name = p.split('=').next().unwrap_or("").trim();
                                (name, name)
                            }
                        };
                        if is_valid_js_ident(local_name) {
                            if let Some(ref base) = base_path {
                                let mut path = base.clone();
                                path.push(JsonStep::Key(prop_name.to_string()));
                                bindings.json_paths.insert(local_name.to_string(), path);
                                if seen_locals.insert(local_name.to_string()) {
                                    bindings.locals.push((
                                        local_name.to_string(),
                                        "response JSON".to_string(),
                                    ));
                                }
                            } else if seen_locals.insert(local_name.to_string()) {
                                bindings
                                    .locals
                                    .push((local_name.to_string(), "local".to_string()));
                            }
                        }
                    }
                }
            } else if let Some(eq_idx) = find_assignment_eq(rest) {
                let lhs = rest[..eq_idx].trim();
                let rhs = rest[eq_idx + 1..].trim().trim_end_matches(';').trim();
                if is_valid_js_ident(lhs) {
                    // Check variable getter/setter alias like `const v = k => pm.variables.get(k)`
                    if is_var_helper_rhs(rhs) {
                        bindings.var_helpers.insert(lhs.to_string());
                        if seen_locals.insert(lhs.to_string()) {
                            bindings
                                .locals
                                .push((lhs.to_string(), "variable helper".to_string()));
                        }
                    } else if rhs.contains("pm.sendRequest(") {
                        bindings.response_vars.insert(lhs.to_string());
                        if seen_locals.insert(lhs.to_string()) {
                            bindings
                                .locals
                                .push((lhs.to_string(), "Response".to_string()));
                        }
                    } else if let Some(path) = parse_json_expr(rhs, &bindings) {
                        bindings.json_paths.insert(lhs.to_string(), path);
                        if seen_locals.insert(lhs.to_string()) {
                            bindings
                                .locals
                                .push((lhs.to_string(), "response JSON".to_string()));
                        }
                    } else if seen_locals.insert(lhs.to_string()) {
                        bindings.locals.push((lhs.to_string(), "local".to_string()));
                    }
                }
            }
        }

        // 2. `for (const item of body.items)`
        if let Some(after_for) = line.strip_prefix("for")
            && let Some(open) = after_for.find('(')
            && let Some(close) = after_for.find(')')
        {
            let header = after_for[open + 1..close].trim();
            if let Some((lhs_part, rhs_part)) = header.split_once(" of ") {
                let var_name = strip_decl_keyword(lhs_part.trim())
                    .unwrap_or(lhs_part.trim())
                    .trim();
                if is_valid_js_ident(var_name)
                    && let Some(mut path) = parse_json_expr(rhs_part.trim(), &bindings)
                {
                    path.push(JsonStep::Index(0));
                    bindings.json_paths.insert(var_name.to_string(), path);
                    if seen_locals.insert(var_name.to_string()) {
                        bindings
                            .locals
                            .push((var_name.to_string(), "response JSON item".to_string()));
                    }
                }
            }
        }

        // 3. Array callback item: `body.items.forEach(item => ...)` / `.map(` / `.filter(` / `.find(`
        for method in [
            ".forEach(",
            ".map(",
            ".filter(",
            ".find(",
            ".some(",
            ".every(",
        ] {
            if let Some(m_idx) = line.find(method) {
                let target_prefix = extract_expr_before(&line[..m_idx]);
                if let Some(mut path) = parse_json_expr(target_prefix, &bindings) {
                    let after_call = line[m_idx + method.len()..].trim_start();
                    if let Some(param) = extract_first_callback_param(after_call) {
                        path.push(JsonStep::Index(0));
                        bindings.json_paths.insert(param.clone(), path);
                        if seen_locals.insert(param.clone()) {
                            bindings
                                .locals
                                .push((param, "response JSON item".to_string()));
                        }
                    }
                }
            }
        }

        // 4. `pm.sendRequest(..., (err, res) =>` callback response parameter
        if (line.contains("=>") || line.contains("function"))
            && text.contains("pm.sendRequest")
            && let Some((_err_param, res_param)) = extract_two_callback_params(line)
        {
            bindings.response_vars.insert(res_param.clone());
            if seen_locals.insert(res_param.clone()) {
                bindings.locals.push((res_param, "Response".to_string()));
            }
        }
    }

    bindings
}

fn strip_decl_keyword(line: &str) -> Option<&str> {
    for kw in ["const ", "let ", "var "] {
        if let Some(rest) = line.strip_prefix(kw) {
            return Some(rest.trim_start());
        }
    }
    None
}

fn find_assignment_eq(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'=' {
            let prev = i.checked_sub(1).map(|p| bytes[p]);
            let next = bytes.get(i + 1).copied();
            if matches!(prev, Some(b'=' | b'!' | b'<' | b'>')) {
                continue;
            }
            if matches!(next, Some(b'=' | b'>')) {
                continue;
            }
            return Some(i);
        }
    }
    None
}

fn is_var_helper_rhs(rhs: &str) -> bool {
    (rhs.contains("=>") || rhs.starts_with("function"))
        && (rhs.contains("pm.variables.")
            || rhs.contains("pm.environment.")
            || rhs.contains("pm.collectionVariables.")
            || rhs.contains("pm.globals."))
        && (rhs.contains(".get(")
            || rhs.contains(".set(")
            || rhs.contains(".has(")
            || rhs.contains(".unset("))
}

fn extract_expr_before(prefix: &str) -> &str {
    let trimmed = prefix.trim_end();
    let start = trimmed
        .rfind(|c: char| !(is_ident_char(c) || matches!(c, '.' | '[' | ']' | '(' | ')')))
        .map(|i| i + 1)
        .unwrap_or(0);
    &trimmed[start..]
}

fn extract_first_callback_param(s: &str) -> Option<String> {
    let s = s.strip_prefix("function").map(str::trim_start).unwrap_or(s);
    let inner = if let Some(after) = s.strip_prefix('(') {
        let close = after.find(')')?;
        after[..close].split(',').next()?.trim()
    } else {
        let arrow = s.find("=>")?;
        s[..arrow].trim()
    };
    is_valid_js_ident(inner).then(|| inner.to_string())
}

fn extract_two_callback_params(line: &str) -> Option<(String, String)> {
    // Match `(err, res) =>` or `function (err, res)`
    let mut search = line;
    while let Some(open) = search.find('(') {
        let after = &search[open + 1..];
        if let Some(close) = after.find(')') {
            let inside = &after[..close];
            let trailing = after[close + 1..].trim_start();
            let is_cb = trailing.starts_with("=>") || trailing.starts_with('{');
            if is_cb {
                let parts: Vec<&str> = inside.split(',').map(str::trim).collect();
                if parts.len() == 2 && is_valid_js_ident(parts[0]) && is_valid_js_ident(parts[1]) {
                    let p0 = parts[0].to_ascii_lowercase();
                    if p0 == "err" || p0 == "error" || p0 == "_err" || p0 == "_" {
                        return Some((parts[0].to_string(), parts[1].to_string()));
                    }
                }
            }
        }
        search = &search[open + 1..];
    }
    None
}

// ---------------------------------------------------------------------------
// Core completion entry point (pure, unit-testable)

pub fn compute_script_completions(
    text: &str,
    cursor_byte: usize,
    phase: ScriptPhase,
    snapshot: &ScriptCompletionSnapshot,
) -> Option<ScriptCompletionResult> {
    let mut cursor = cursor_byte.min(text.len());
    while cursor > 0 && !text.is_char_boundary(cursor) {
        cursor -= 1;
    }

    // 1. `{{variable}}` completion works anywhere (e.g. inside `pm.variables.replaceIn("{{...")`)
    if let Some(m) = match_variable_completion(text, cursor, &snapshot.vars) {
        let items = m
            .items
            .into_iter()
            .map(|s| ScriptSuggestion {
                label: s.name.clone(),
                insert_text: format!("{{{{{}}}}}", s.name),
                filter_text: format!("{{{{{}}}}}", s.name),
                kind: match s.kind {
                    VariableKind::Input => CompletionItemKind::FIELD,
                    VariableKind::Env => CompletionItemKind::VARIABLE,
                    VariableKind::Dynamic => CompletionItemKind::FUNCTION,
                },
                detail: format!("{} · {}", s.kind.badge(), s.detail),
                replace_start: m.replace_start,
                replace_end: m.replace_end,
            })
            .collect();
        return Some(ScriptCompletionResult { items });
    }

    let bindings = analyze_script_bindings(text);
    let before = &text[..cursor];
    let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line_before = &before[line_start..];

    // 2. Quoted string argument context (variable names, headers, query keys, jsonBody paths)
    if let Some((quote_offset, typed_in_quote)) = find_open_string_literal(line_before) {
        let abs_content_start = line_start + quote_offset + 1;
        let before_quote = line_before[..quote_offset].trim_end();
        if let Some(items) = complete_string_argument(
            before_quote,
            typed_in_quote,
            abs_content_start,
            cursor,
            &bindings,
            snapshot,
        ) {
            return Some(ScriptCompletionResult { items });
        }
        return None;
    }

    // 3. Member access after `.`
    if let Some(items) =
        complete_member_access(before, line_start, cursor, phase, &bindings, snapshot)
    {
        return Some(ScriptCompletionResult { items });
    }

    // 4. Top-level / local identifier completion
    complete_identifier(before, cursor, phase, &bindings)
}

/// If the cursor on `line_before` is currently inside an unclosed `'...'`, `"..."`, or `` `...` ``,
/// returns `(byte_offset_of_opening_quote_in_line, content_typed_so_far)`.
fn find_open_string_literal(line_before: &str) -> Option<(usize, &str)> {
    let bytes = line_before.as_bytes();
    let mut i = 0;
    let mut active_quote: Option<(u8, usize)> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some((q, _start)) = active_quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                active_quote = None;
            }
        } else {
            if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
                return None;
            }
            if matches!(b, b'\'' | b'"' | b'`') {
                active_quote = Some((b, i));
            }
        }
        i += 1;
    }
    let (_q, open_idx) = active_quote?;
    Some((open_idx, &line_before[open_idx + 1..]))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StringArgContext {
    VariableName,
    RequestHeader,
    ResponseHeader,
    QueryParam,
    ResponseJsonPath,
}

fn classify_string_arg_context(
    before_quote: &str,
    bindings: &ScriptBindings,
) -> Option<StringArgContext> {
    let call_prefix = before_quote.strip_suffix('(')?.trim_end();

    // Check known pm / postman calls
    for suffix in [
        "pm.variables.get",
        "pm.variables.set",
        "pm.variables.unset",
        "pm.variables.has",
        "pm.environment.get",
        "pm.environment.set",
        "pm.environment.unset",
        "pm.environment.has",
        "pm.collectionVariables.get",
        "pm.collectionVariables.set",
        "pm.collectionVariables.unset",
        "pm.collectionVariables.has",
        "pm.globals.get",
        "pm.globals.set",
        "pm.globals.unset",
        "pm.globals.has",
        "postman.getEnvironmentVariable",
        "postman.setEnvironmentVariable",
        "postman.clearEnvironmentVariable",
        "postman.getGlobalVariable",
        "postman.setGlobalVariable",
        "postman.clearGlobalVariable",
    ] {
        if ends_with_ident_chain(call_prefix, suffix) {
            return Some(StringArgContext::VariableName);
        }
    }

    for suffix in [
        "pm.request.headers.get",
        "pm.request.headers.has",
        "pm.request.headers.remove",
        "pm.request.removeHeader",
    ] {
        if ends_with_ident_chain(call_prefix, suffix) {
            return Some(StringArgContext::RequestHeader);
        }
    }

    for suffix in [
        "pm.response.headers.get",
        "pm.response.headers.has",
        "pm.response.to.have.header",
    ] {
        if ends_with_ident_chain(call_prefix, suffix) {
            return Some(StringArgContext::ResponseHeader);
        }
    }

    for suffix in [
        "pm.request.url.query.get",
        "pm.request.url.query.has",
        "pm.request.url.query.remove",
        "pm.request.url.removeQueryParams",
    ] {
        if ends_with_ident_chain(call_prefix, suffix) {
            return Some(StringArgContext::QueryParam);
        }
    }

    if ends_with_ident_chain(call_prefix, "pm.response.to.have.jsonBody") {
        return Some(StringArgContext::ResponseJsonPath);
    }

    // Check detected local variable helper aliases (e.g. `v('`, `save('`)
    let trailing_ident = trailing_identifier(call_prefix);
    if !trailing_ident.is_empty() && bindings.var_helpers.contains(trailing_ident) {
        return Some(StringArgContext::VariableName);
    }

    None
}

fn ends_with_ident_chain(haystack: &str, suffix: &str) -> bool {
    let Some(prefix) = haystack.strip_suffix(suffix) else {
        return false;
    };
    prefix
        .chars()
        .next_back()
        .is_none_or(|c| !(is_ident_char(c) || c == '.'))
}

fn trailing_identifier(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut start = bytes.len();
    while start > 0 && is_ident_char(bytes[start - 1] as char) {
        start -= 1;
    }
    let ident = &s[start..];
    if start > 0 && bytes[start - 1] == b'.' {
        return "";
    }
    if is_valid_js_ident(ident) { ident } else { "" }
}

fn complete_string_argument(
    before_quote: &str,
    typed: &str,
    replace_start: usize,
    replace_end: usize,
    bindings: &ScriptBindings,
    snapshot: &ScriptCompletionSnapshot,
) -> Option<Vec<ScriptSuggestion>> {
    let ctx = classify_string_arg_context(before_quote, bindings)?;
    let prefix_lower = typed.to_ascii_lowercase();
    let mut raw: Vec<(u8, usize, ScriptSuggestion)> = Vec::new();
    let mut seen = HashSet::new();

    let mut push = |label: String, kind: CompletionItemKind, detail: String| {
        if !seen.insert(label.clone()) {
            return;
        }
        let lower = label.to_ascii_lowercase();
        let rank = if prefix_lower.is_empty() || lower == prefix_lower {
            0
        } else if lower.starts_with(&prefix_lower) {
            1
        } else if lower.contains(&prefix_lower) {
            2
        } else {
            return;
        };
        let order = raw.len();
        raw.push((
            rank,
            order,
            ScriptSuggestion {
                insert_text: label.clone(),
                filter_text: label.clone(),
                label,
                kind,
                detail,
                replace_start,
                replace_end,
            },
        ));
    };

    match ctx {
        StringArgContext::VariableName => {
            for (name, detail) in &snapshot.vars.params {
                push(
                    name.clone(),
                    CompletionItemKind::FIELD,
                    format!("Input · {}", truncate_str(detail, 28)),
                );
            }
            for (key, value, is_secret) in &snapshot.vars.env_vars {
                let preview = if *is_secret {
                    "••••••".to_string()
                } else if value.is_empty() {
                    "(empty)".to_string()
                } else {
                    truncate_str(value, 28)
                };
                push(
                    key.clone(),
                    CompletionItemKind::VARIABLE,
                    format!("Env · {preview}"),
                );
            }
        }
        StringArgContext::RequestHeader => {
            for h in &snapshot.request_headers {
                push(
                    h.clone(),
                    CompletionItemKind::PROPERTY,
                    "Request header".into(),
                );
            }
            for common in [
                "Authorization",
                "Content-Type",
                "Accept",
                "X-Client-Id",
                "X-User-Authorization",
                "X-Request-Id",
                "User-Agent",
            ] {
                push(
                    common.to_string(),
                    CompletionItemKind::PROPERTY,
                    "HTTP header".into(),
                );
            }
        }
        StringArgContext::ResponseHeader => {
            for (k, v) in &snapshot.response_headers {
                push(
                    k.clone(),
                    CompletionItemKind::PROPERTY,
                    format!("Response · {}", truncate_str(v, 28)),
                );
            }
            for common in ["content-type", "cache-control", "etag", "x-request-id"] {
                push(
                    common.to_string(),
                    CompletionItemKind::PROPERTY,
                    "HTTP header".into(),
                );
            }
        }
        StringArgContext::QueryParam => {
            for q in &snapshot.request_query {
                push(q.clone(), CompletionItemKind::FIELD, "Query param".into());
            }
        }
        StringArgContext::ResponseJsonPath => {
            if let Some(root) = snapshot.response_json.as_ref() {
                let mut paths = Vec::new();
                collect_json_dot_paths(root, "", 0, &mut paths);
                for (path, desc, kind) in paths {
                    push(path, kind, desc);
                }
            }
        }
    }

    if raw.is_empty() {
        return None;
    }
    raw.sort_by_key(|(rank, order, _)| (*rank, *order));
    Some(raw.into_iter().map(|(_, _, item)| item).collect())
}

fn collect_json_dot_paths(
    val: &Value,
    prefix: &str,
    depth: usize,
    out: &mut Vec<(String, String, CompletionItemKind)>,
) {
    if depth > 4 || out.len() >= 60 {
        return;
    }
    if let Some(map) = val.as_object() {
        for (k, v) in map {
            if out.len() >= 60 {
                break;
            }
            let path = if prefix.is_empty() {
                k.clone()
            } else {
                format!("{prefix}.{k}")
            };
            out.push((path.clone(), describe_json_value(v), json_value_kind(v)));
            if v.is_object() {
                collect_json_dot_paths(v, &path, depth + 1, out);
            }
        }
    }
}

struct ApiEntry {
    label: &'static str,
    insert: &'static str,
    kind: CompletionItemKind,
    detail: &'static str,
}

const fn method_arg(label: &'static str, detail: &'static str) -> ApiEntry {
    ApiEntry {
        label,
        insert: label,
        kind: CompletionItemKind::METHOD,
        detail,
    }
}

const fn method_zero(label: &'static str, insert: &'static str, detail: &'static str) -> ApiEntry {
    ApiEntry {
        label,
        insert,
        kind: CompletionItemKind::METHOD,
        detail,
    }
}

const fn prop(label: &'static str, detail: &'static str) -> ApiEntry {
    ApiEntry {
        label,
        insert: label,
        kind: CompletionItemKind::PROPERTY,
        detail,
    }
}

fn complete_member_access(
    before: &str,
    line_start: usize,
    cursor: usize,
    phase: ScriptPhase,
    bindings: &ScriptBindings,
    snapshot: &ScriptCompletionSnapshot,
) -> Option<Vec<ScriptSuggestion>> {
    let line_before = &before[line_start..];
    // Scan backwards over the current identifier prefix after `.`
    let ident_start_rel = line_before
        .char_indices()
        .rev()
        .take_while(|&(_, c)| is_ident_char(c))
        .map(|(i, _)| i)
        .last()
        .unwrap_or(line_before.len());
    let prefix = &line_before[ident_start_rel..];
    let before_ident = &line_before[..ident_start_rel];
    let dot_idx_rel = before_ident.strip_suffix('.')?.len();
    let dot_abs = line_start + dot_idx_rel;
    let replace_start = line_start + ident_start_rel;
    let replace_end = cursor;

    let receiver = extract_receiver_expr(&line_before[..dot_idx_rel]);
    if receiver.is_empty() {
        return None;
    }

    let prefix_lower = prefix.to_ascii_lowercase();

    // 1. Live response JSON object completion!
    if let Some(root) = snapshot.response_json.as_ref()
        && let Some(steps) = parse_json_expr(receiver, bindings)
        && let Some(node) = resolve_json_value(root, &steps)
    {
        let mut items = Vec::new();
        match node {
            Value::Object(map) => {
                let mut scored: Vec<(u8, usize, ScriptSuggestion)> = Vec::new();
                for (idx, (k, v)) in map.iter().enumerate() {
                    let lower = k.to_ascii_lowercase();
                    let rank = if prefix_lower.is_empty() || lower == prefix_lower {
                        0
                    } else if lower.starts_with(&prefix_lower) {
                        1
                    } else if lower.contains(&prefix_lower) {
                        2
                    } else {
                        continue;
                    };
                    let (r_start, insert) = if is_valid_js_ident(k) {
                        (replace_start, k.clone())
                    } else {
                        (
                            dot_abs,
                            format!(
                                "[{}]",
                                serde_json::to_string(k).unwrap_or_else(|_| format!("\"{k}\""))
                            ),
                        )
                    };
                    scored.push((
                        rank,
                        idx,
                        ScriptSuggestion {
                            label: k.clone(),
                            insert_text: insert,
                            filter_text: k.clone(),
                            kind: json_value_kind(v),
                            detail: describe_json_value(v),
                            replace_start: r_start,
                            replace_end,
                        },
                    ));
                }
                scored.sort_by_key(|(rank, idx, _)| (*rank, *idx));
                items = scored.into_iter().map(|(_, _, it)| it).collect();
            }
            Value::Array(arr) => {
                let len_detail = format!("number · {}", arr.len());
                let array_entries = [
                    (
                        "length",
                        "length",
                        CompletionItemKind::PROPERTY,
                        len_detail.as_str(),
                    ),
                    (
                        "map",
                        "map",
                        CompletionItemKind::METHOD,
                        "Transform each array item",
                    ),
                    (
                        "filter",
                        "filter",
                        CompletionItemKind::METHOD,
                        "Filter array items",
                    ),
                    (
                        "find",
                        "find",
                        CompletionItemKind::METHOD,
                        "Find first matching item",
                    ),
                    (
                        "forEach",
                        "forEach",
                        CompletionItemKind::METHOD,
                        "Iterate array items",
                    ),
                    (
                        "some",
                        "some",
                        CompletionItemKind::METHOD,
                        "Test if any item matches",
                    ),
                    (
                        "every",
                        "every",
                        CompletionItemKind::METHOD,
                        "Test if all items match",
                    ),
                    (
                        "includes",
                        "includes",
                        CompletionItemKind::METHOD,
                        "Check if item exists",
                    ),
                    (
                        "slice",
                        "slice",
                        CompletionItemKind::METHOD,
                        "Shallow slice of array",
                    ),
                ];
                items = filter_custom_entries(
                    &array_entries,
                    &prefix_lower,
                    replace_start,
                    replace_end,
                );
            }
            _ => {}
        }
        if !items.is_empty() {
            return Some(items);
        }
    }

    // 2. Known `pm.*` / `console.*` / `postman.*` / `response` API members
    let api_entries: Vec<ApiEntry> = resolve_api_members(receiver, phase, bindings)?;
    let mut scored: Vec<(u8, usize, ScriptSuggestion)> = Vec::new();
    for (idx, e) in api_entries.into_iter().enumerate() {
        let lower = e.label.to_ascii_lowercase();
        let rank = if prefix_lower.is_empty() || lower == prefix_lower {
            0
        } else if lower.starts_with(&prefix_lower) {
            1
        } else if lower.contains(&prefix_lower) {
            2
        } else {
            continue;
        };
        scored.push((
            rank,
            idx,
            ScriptSuggestion {
                label: e.label.to_string(),
                insert_text: e.insert.to_string(),
                filter_text: e.label.to_string(),
                kind: e.kind,
                detail: e.detail.to_string(),
                replace_start,
                replace_end,
            },
        ));
    }
    if scored.is_empty() {
        return None;
    }
    scored.sort_by_key(|(rank, idx, _)| (*rank, *idx));
    Some(scored.into_iter().map(|(_, _, item)| item).collect())
}

fn filter_custom_entries(
    entries: &[(&str, &str, CompletionItemKind, &str)],
    prefix_lower: &str,
    replace_start: usize,
    replace_end: usize,
) -> Vec<ScriptSuggestion> {
    let mut scored = Vec::new();
    for (idx, &(label, insert, kind, detail)) in entries.iter().enumerate() {
        let lower = label.to_ascii_lowercase();
        let rank = if prefix_lower.is_empty() || lower == prefix_lower {
            0
        } else if lower.starts_with(prefix_lower) {
            1
        } else if lower.contains(prefix_lower) {
            2
        } else {
            continue;
        };
        scored.push((
            rank,
            idx,
            ScriptSuggestion {
                label: label.to_string(),
                insert_text: insert.to_string(),
                filter_text: label.to_string(),
                kind,
                detail: detail.to_string(),
                replace_start,
                replace_end,
            },
        ));
    }
    scored.sort_by_key(|(rank, idx, _)| (*rank, *idx));
    scored.into_iter().map(|(_, _, it)| it).collect()
}

/// Extract the full receiver expression immediately before `.`, balancing `(...)` and `[...]`.
fn extract_receiver_expr(s: &str) -> &str {
    let trimmed = s.trim_end();
    let bytes = trimmed.as_bytes();
    let mut i = bytes.len();
    let mut paren_depth: usize = 0;
    let mut bracket_depth: usize = 0;

    while i > 0 {
        let b = bytes[i - 1];
        match b {
            b')' => {
                paren_depth += 1;
                i -= 1;
            }
            b'(' => {
                if paren_depth == 0 {
                    break;
                }
                paren_depth -= 1;
                i -= 1;
            }
            b']' => {
                bracket_depth += 1;
                i -= 1;
            }
            b'[' => {
                if bracket_depth == 0 {
                    break;
                }
                bracket_depth -= 1;
                i -= 1;
            }
            _ if paren_depth > 0 || bracket_depth > 0 => {
                i -= 1;
            }
            b'.' => {
                i -= 1;
            }
            _ if is_ident_char(b as char) => {
                i -= 1;
            }
            _ => break,
        }
    }
    &trimmed[i..]
}

fn resolve_api_members(
    receiver: &str,
    phase: ScriptPhase,
    bindings: &ScriptBindings,
) -> Option<Vec<ApiEntry>> {
    match receiver {
        "pm" => {
            let mut items = vec![
                prop("variables", "VariableStore (local → input → env)"),
                prop("environment", "Active environment variables"),
                prop("request", "Outgoing request (url, method, headers, body)"),
            ];
            if phase == ScriptPhase::After {
                items.insert(
                    0,
                    prop(
                        "response",
                        "HTTP response (code, status, json(), text(), to)",
                    ),
                );
                items.insert(
                    1,
                    method_arg("test", "Register a test assertion: pm.test(name, fn)"),
                );
                items.insert(
                    2,
                    method_arg("expect", "Chai-style assertion: pm.expect(actual)"),
                );
            } else {
                items.push(method_arg(
                    "sendRequest",
                    "Send HTTP request (callback or await)",
                ));
                items.push(prop(
                    "response",
                    "HTTP response (available in After Response)",
                ));
                items.push(method_arg(
                    "test",
                    "Register a test assertion: pm.test(name, fn)",
                ));
                items.push(method_arg(
                    "expect",
                    "Chai-style assertion: pm.expect(actual)",
                ));
            }
            if phase == ScriptPhase::After {
                items.push(method_arg(
                    "sendRequest",
                    "Send HTTP request (callback or await)",
                ));
            }
            items.push(prop(
                "collectionVariables",
                "Collection variables (maps to active env)",
            ));
            items.push(prop("globals", "Global variables (maps to active env)"));
            items.push(prop("info", "Script context (eventName, requestName)"));
            Some(items)
        }
        "pm.environment" => Some(vec![
            method_arg("get", "Get environment variable by key"),
            method_arg("set", "Set & save environment variable"),
            method_arg("unset", "Remove environment variable"),
            method_arg("has", "Check if environment variable exists"),
            method_zero(
                "toObject",
                "toObject()",
                "Return shallow object copy of variables",
            ),
            method_arg("replaceIn", "Resolve {{var}} placeholders in string"),
            prop("name", "Active environment name (or undefined)"),
        ]),
        "pm.collectionVariables" | "pm.globals" | "pm.variables" => Some(vec![
            method_arg("get", "Get variable value by key"),
            method_arg("set", "Set variable value"),
            method_arg("unset", "Delete variable"),
            method_arg("has", "Check if variable exists"),
            method_zero(
                "toObject",
                "toObject()",
                "Return shallow object copy of variables",
            ),
            method_arg("replaceIn", "Resolve {{var}} placeholders in string"),
        ]),
        "pm.request" => Some(vec![
            prop("url", "Url object (getPath(), query, host, toString())"),
            prop("method", "HTTP method string (GET, POST, ...)"),
            prop(
                "headers",
                "Request HeaderList (get, has, add, upsert, remove)",
            ),
            prop("body", "Request body ({ raw, mode, update() })"),
            method_arg("addHeader", "Add header ({ key, value } or \"Key: Value\")"),
            method_arg("removeHeader", "Remove header by name"),
        ]),
        "pm.request.url" => Some(vec![
            method_zero(
                "getPath",
                "getPath()",
                "URL path starting with '/' (without query)",
            ),
            method_zero(
                "getPathWithQuery",
                "getPathWithQuery()",
                "URL path + '?query'",
            ),
            method_zero("getHost", "getHost()", "Hostname string"),
            method_zero(
                "getQueryString",
                "getQueryString()",
                "Query string without '?'",
            ),
            method_zero("getRaw", "getRaw()", "Full URL string"),
            method_zero("toString", "toString()", "Full URL string"),
            method_arg("getRemote", "Host with optional :port"),
            method_arg("update", "Replace URL from string"),
            method_arg("addQueryParams", "Add query parameter(s)"),
            method_arg("removeQueryParams", "Remove query parameter(s)"),
            prop(
                "query",
                "Query PropertyList (get, has, add, upsert, remove)",
            ),
            prop("protocol", "Protocol scheme (http / https)"),
            prop("host", "Array of host segments"),
            prop("port", "Port string or undefined"),
            prop("path", "Array of path segments"),
            prop("hash", "Fragment without '#'"),
            prop("raw", "Full raw URL string"),
        ]),
        "pm.request.headers" | "pm.request.url.query" | "pm.response.headers" => Some(vec![
            method_arg("get", "Get value by key"),
            method_arg("has", "Check if key exists"),
            method_arg("upsert", "Update or insert { key, value }"),
            method_arg("add", "Append { key, value }"),
            method_arg("remove", "Remove entries by key or predicate"),
            method_zero("all", "all()", "Return array of { key, value }"),
            method_arg("each", "Iterate entries: each(entry => ...)"),
            method_arg("map", "Map entries"),
            method_arg("filter", "Filter entries"),
            method_zero("count", "count()", "Number of entries"),
            method_zero("clear", "clear()", "Remove all entries"),
            method_zero("toObject", "toObject()", "Plain { key: value } object"),
            prop("members", "Underlying entries array"),
        ]),
        "pm.request.body" => Some(vec![
            prop("raw", "Raw request body string"),
            prop("mode", "Body mode (raw, urlencoded, formdata, none)"),
            method_zero("toString", "toString()", "Body as string"),
            method_arg("update", "Replace request body"),
        ]),
        "pm.response" => Some(response_api_entries()),
        "pm.response.to" => Some(vec![
            prop("have", "Assert status, header, or jsonBody"),
            prop("be", "Assert ok, success, clientError, serverError, json"),
        ]),
        "pm.response.to.have" => Some(vec![
            method_arg("status", "Assert status code or text: status(200)"),
            method_arg("header", "Assert response header: header(name, value?)"),
            method_arg(
                "jsonBody",
                "Assert JSON body or dot-path: jsonBody('a.b', val)",
            ),
        ]),
        "pm.response.to.be" => Some(vec![
            prop("ok", "Assert 2xx status code"),
            prop("success", "Assert 2xx status code"),
            prop("json", "Assert response is valid JSON"),
            prop("clientError", "Assert 4xx status code"),
            prop("serverError", "Assert 5xx status code"),
        ]),
        "pm.info" => Some(vec![
            prop("eventName", "'prerequest' or 'test'"),
            prop("requestName", "Current request/template name"),
            prop("iteration", "Current iteration index (0)"),
            prop("iterationCount", "Total iteration count (1)"),
        ]),
        "console" => Some(vec![
            method_arg("log", "Log message to Console tab"),
            method_arg("info", "Log info message"),
            method_arg("warn", "Log warning message"),
            method_arg("error", "Log error message"),
        ]),
        "postman" => Some(vec![
            method_arg("setEnvironmentVariable", "Set active environment variable"),
            method_arg("getEnvironmentVariable", "Get active environment variable"),
            method_arg(
                "clearEnvironmentVariable",
                "Unset active environment variable",
            ),
            method_arg("setGlobalVariable", "Set variable in active environment"),
            method_arg("getGlobalVariable", "Get variable from active environment"),
            method_arg(
                "clearGlobalVariable",
                "Unset variable in active environment",
            ),
        ]),
        "responseCode" => Some(vec![
            prop("code", "Numeric HTTP status code"),
            prop("name", "HTTP status text"),
            prop("detail", "HTTP status detail"),
        ]),
        other => {
            // Response variable from `pm.sendRequest(..., (err, res) => ...)` or `const res = await pm.sendRequest(...)`
            if bindings.response_vars.contains(other) {
                return Some(response_api_entries());
            }
            // `res.headers.` / `res.to.` / `res.to.have.` / `res.to.be.`
            if let Some((head, tail)) = other.split_once('.')
                && bindings.response_vars.contains(head)
            {
                return match tail {
                    "headers" => resolve_api_members("pm.response.headers", phase, bindings),
                    "to" => resolve_api_members("pm.response.to", phase, bindings),
                    "to.have" => resolve_api_members("pm.response.to.have", phase, bindings),
                    "to.be" => resolve_api_members("pm.response.to.be", phase, bindings),
                    _ => None,
                };
            }
            // Chai `pm.expect(...)` chains
            if other.starts_with("pm.expect(") {
                return Some(chai_api_entries());
            }
            None
        }
    }
}

fn response_api_entries() -> Vec<ApiEntry> {
    vec![
        prop("code", "Numeric HTTP status code (e.g. 200)"),
        prop("status", "HTTP status text (e.g. \"OK\")"),
        method_zero("json", "json()", "Parse response body as JSON"),
        method_zero("text", "text()", "Return response body as string"),
        prop("headers", "Response HeaderList (get, has, all, toObject)"),
        prop("responseTime", "Response duration in milliseconds"),
        prop("responseSize", "Response size in bytes"),
        prop("to", "Response assertions (to.have / to.be)"),
        method_zero("reason", "reason()", "HTTP status reason string"),
    ]
}

fn chai_api_entries() -> Vec<ApiEntry> {
    vec![
        prop("to", "Chainable assertion getter"),
        prop("be", "Chainable assertion getter"),
        prop("not", "Negate following assertion"),
        prop("and", "Chainable assertion getter"),
        prop("have", "Chainable assertion getter"),
        method_arg("equal", "Strict equality (===)"),
        method_arg("eql", "Deep structural equality"),
        method_arg(
            "a",
            "Assert type ('string', 'number', 'array', 'object', ...)",
        ),
        method_arg("an", "Alias for a(type)"),
        method_arg(
            "include",
            "Assert substring, array element, or object subset",
        ),
        method_arg(
            "property",
            "Assert object has property (and optional value)",
        ),
        method_arg("lengthOf", "Assert .length equals n"),
        method_arg("above", "Assert actual > n"),
        method_arg("below", "Assert actual < n"),
        method_arg("least", "Assert actual >= n"),
        method_arg("most", "Assert actual <= n"),
        method_arg("match", "Assert string matches RegExp"),
        method_arg("oneOf", "Assert value is in array"),
        method_arg("keys", "Assert object contains keys"),
        prop("true", "Assert actual === true"),
        prop("false", "Assert actual === false"),
        prop("null", "Assert actual === null"),
        prop("undefined", "Assert actual === undefined"),
        prop("ok", "Assert truthy"),
        prop("exist", "Assert not null/undefined"),
        prop("empty", "Assert empty string/array/object"),
    ]
}

fn complete_identifier(
    before: &str,
    cursor: usize,
    phase: ScriptPhase,
    bindings: &ScriptBindings,
) -> Option<ScriptCompletionResult> {
    let start = before
        .char_indices()
        .rev()
        .take_while(|&(_, c)| is_ident_char(c))
        .map(|(i, _)| i)
        .last()?;
    let prefix = &before[start..];
    if prefix.is_empty() || !prefix.chars().next().is_some_and(is_ident_start) {
        return None;
    }

    // Do not trigger inside comments
    let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
    if before[line_start..start].contains("//") {
        return None;
    }

    let prefix_lower = prefix.to_ascii_lowercase();
    let mut candidates: Vec<(&str, CompletionItemKind, &str)> = vec![
        (
            "pm",
            CompletionItemKind::MODULE,
            "Postman-compatible script API",
        ),
        (
            "console",
            CompletionItemKind::MODULE,
            "Script console (log, info, warn, error)",
        ),
        (
            "postman",
            CompletionItemKind::MODULE,
            "Legacy Postman helpers",
        ),
        (
            "btoa",
            CompletionItemKind::FUNCTION,
            "Base64-encode Latin1 string",
        ),
        ("atob", CompletionItemKind::FUNCTION, "Decode Base64 string"),
        (
            "JSON",
            CompletionItemKind::MODULE,
            "JSON.parse / JSON.stringify",
        ),
        ("Date", CompletionItemKind::CLASS, "JavaScript Date"),
    ];
    if phase == ScriptPhase::After {
        candidates.push((
            "responseBody",
            CompletionItemKind::VARIABLE,
            "Raw response body string",
        ));
        candidates.push((
            "responseCode",
            CompletionItemKind::VARIABLE,
            "Legacy { code, name, detail }",
        ));
        candidates.push((
            "tests",
            CompletionItemKind::VARIABLE,
            "Legacy tests['name'] = bool map",
        ));
    }

    let mut seen = HashSet::new();
    let mut scored: Vec<(u8, usize, ScriptSuggestion)> = Vec::new();

    for (label, kind, detail) in candidates {
        if !seen.insert(label.to_string()) {
            continue;
        }
        let lower = label.to_ascii_lowercase();
        let rank = if lower == prefix_lower {
            0
        } else if lower.starts_with(&prefix_lower) {
            1
        } else {
            continue;
        };
        let order = scored.len();
        scored.push((
            rank,
            order,
            ScriptSuggestion {
                label: label.to_string(),
                insert_text: label.to_string(),
                filter_text: label.to_string(),
                kind,
                detail: detail.to_string(),
                replace_start: start,
                replace_end: cursor,
            },
        ));
    }

    for (name, detail) in &bindings.locals {
        if name == prefix || !seen.insert(name.clone()) {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        let rank = if lower.starts_with(&prefix_lower) {
            1
        } else {
            continue;
        };
        let order = scored.len();
        scored.push((
            rank,
            order,
            ScriptSuggestion {
                label: name.clone(),
                insert_text: name.clone(),
                filter_text: name.clone(),
                kind: CompletionItemKind::VARIABLE,
                detail: detail.clone(),
                replace_start: start,
                replace_end: cursor,
            },
        ));
    }

    // Hide menu if only an exact already-typed match exists.
    if scored.is_empty() || (scored.len() == 1 && scored[0].2.label == prefix) {
        return None;
    }

    scored.sort_by_key(|(rank, order, _)| (*rank, *order));
    Some(ScriptCompletionResult {
        items: scored.into_iter().map(|(_, _, it)| it).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_script_snapshot() -> ScriptCompletionSnapshot {
        ScriptCompletionSnapshot {
            vars: VariableCompletionSnapshot {
                params: vec![("orderId".into(), "ORD-100".into())],
                env_vars: vec![
                    ("baseUrl".into(), "https://hub.example.com".into(), false),
                    ("clientId".into(), "cid-1".into(), false),
                    ("clientSecret".into(), "super-secret".into(), true),
                    ("hubToken".into(), "jwt-abc".into(), false),
                ],
            },
            response_json: Some(json!({
                "accessToken": "eyJhbGciOi...",
                "expiresIn": 3600,
                "user": {
                    "id": 42,
                    "email": "dwi@example.com",
                    "roles": ["admin", "dev"]
                },
                "items": [
                    { "sku": "SKU-1", "price": 19900 }
                ],
                "x-custom-key": true
            })),
            response_headers: vec![
                ("content-type".into(), "application/json".into()),
                ("x-trace-id".into(), "tr-999".into()),
            ],
            request_headers: vec!["X-Client-Id".into()],
            request_query: vec!["page".into(), "limit".into()],
        }
    }

    #[test]
    fn completes_pm_api_and_url_methods() {
        let snap = sample_script_snapshot();
        let src = "pm.request.url.get";
        let res = compute_script_completions(src, src.len(), ScriptPhase::Before, &snap).unwrap();
        let labels: Vec<&str> = res.items.iter().map(|i| i.label.as_str()).collect();
        assert!(labels.contains(&"getPath"));
        assert!(labels.contains(&"getPathWithQuery"));
        assert!(labels.contains(&"getHost"));

        let pm_src = "pm.";
        let pm_res =
            compute_script_completions(pm_src, pm_src.len(), ScriptPhase::Before, &snap).unwrap();
        let pm_labels: Vec<&str> = pm_res.items.iter().map(|i| i.label.as_str()).collect();
        assert!(pm_labels.contains(&"sendRequest"));
        assert!(pm_labels.contains(&"environment"));
        assert!(pm_labels.contains(&"variables"));
    }

    #[test]
    fn completes_known_variables_in_pm_calls_and_local_helper_aliases() {
        let snap = sample_script_snapshot();

        // Direct pm.environment.get('...')
        let direct = "pm.environment.get('client";
        let res =
            compute_script_completions(direct, direct.len(), ScriptPhase::Before, &snap).unwrap();
        let labels: Vec<&str> = res.items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, vec!["clientId", "clientSecret"]);
        assert!(res.items[1].detail.contains("••••••"));

        // Local alias `const v = k => pm.variables.get(k); v('...`
        let aliased = "const v = k => pm.variables.get(k);\nconst save = (k, val) => (pm.environment.name ? pm.environment : pm.collectionVariables).set(k, val);\nv('hub";
        let res2 =
            compute_script_completions(aliased, aliased.len(), ScriptPhase::Before, &snap).unwrap();
        assert_eq!(res2.items[0].label, "hubToken");

        let aliased_save = "const save = (k, val) => (pm.environment.name ? pm.environment : pm.collectionVariables).set(k, val);\nsave('ord";
        let res3 = compute_script_completions(
            aliased_save,
            aliased_save.len(),
            ScriptPhase::Before,
            &snap,
        )
        .unwrap();
        assert_eq!(res3.items[0].label, "orderId");
    }

    #[test]
    fn completes_live_response_json_properties_directly_and_through_variables() {
        let snap = sample_script_snapshot();

        // Direct: `pm.response.json().`
        let direct = "pm.response.json().";
        let res =
            compute_script_completions(direct, direct.len(), ScriptPhase::After, &snap).unwrap();
        let labels: Vec<&str> = res.items.iter().map(|i| i.label.as_str()).collect();
        assert!(labels.contains(&"accessToken"));
        assert!(labels.contains(&"expiresIn"));
        assert!(labels.contains(&"user"));
        assert!(labels.contains(&"items"));
        // Non-identifier key replaces the dot with bracket notation
        let custom = res
            .items
            .iter()
            .find(|i| i.label == "x-custom-key")
            .unwrap();
        assert_eq!(custom.insert_text, "[\"x-custom-key\"]");
        assert_eq!(custom.replace_start, direct.len() - 1);

        // Via assigned variable + nested path: `const body = pm.response.json(); body.user.`
        let nested = "const body = pm.response.json();\nbody.user.";
        let res2 =
            compute_script_completions(nested, nested.len(), ScriptPhase::After, &snap).unwrap();
        let labels2: Vec<&str> = res2.items.iter().map(|i| i.label.as_str()).collect();
        assert!(labels2.contains(&"id"));
        assert!(labels2.contains(&"email"));
        assert!(labels2.contains(&"roles"));

        // Via array element access & destructuring:
        let arr_src = "const { items } = pm.response.json();\nitems[0].";
        let res3 =
            compute_script_completions(arr_src, arr_src.len(), ScriptPhase::After, &snap).unwrap();
        let labels3: Vec<&str> = res3.items.iter().map(|i| i.label.as_str()).collect();
        assert!(labels3.contains(&"sku"));
        assert!(labels3.contains(&"price"));

        // Via forEach callback item:
        let loop_src = "const body = pm.response.json();\nbody.items.forEach(item => {\n  item.";
        let res4 = compute_script_completions(loop_src, loop_src.len(), ScriptPhase::After, &snap)
            .unwrap();
        let labels4: Vec<&str> = res4.items.iter().map(|i| i.label.as_str()).collect();
        assert!(labels4.contains(&"sku"));
        assert!(labels4.contains(&"price"));

        // Via pm.response.to.have.jsonBody('...')
        let jb_src = "pm.response.to.have.jsonBody('user.";
        let res5 =
            compute_script_completions(jb_src, jb_src.len(), ScriptPhase::After, &snap).unwrap();
        let labels5: Vec<&str> = res5.items.iter().map(|i| i.label.as_str()).collect();
        assert!(labels5.contains(&"user.id"));
        assert!(labels5.contains(&"user.email"));
    }

    #[test]
    fn completes_send_request_callback_response_members() {
        let snap = sample_script_snapshot();
        let src = "pm.sendRequest(req, (err, res) => {\n  res.";
        let res = compute_script_completions(src, src.len(), ScriptPhase::Before, &snap).unwrap();
        let labels: Vec<&str> = res.items.iter().map(|i| i.label.as_str()).collect();
        assert!(labels.contains(&"code"));
        assert!(labels.contains(&"json"));
        assert!(labels.contains(&"text"));
        assert!(labels.contains(&"headers"));
    }
}
