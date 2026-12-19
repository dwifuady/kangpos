// Response inspection utilities: JSONPath evaluation, JSON-to-table projection, and text search.

use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonTable {
    pub source_path: Option<String>,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PathSegment {
    Field(String),
    RecursiveField(String),
    Index(isize),
    Wildcard,
    Slice(Option<isize>, Option<isize>),
}

/// Evaluate a JSONPath expression against `root`.
///
/// Supports `$` root (and shorthand without `$`), `.field`, `['field']` / `["field"]`,
/// `[index]` (including negative indices), `[*]` wildcard, `[start:end]` slice,
/// and `..field` recursive descent.
pub fn evaluate_json_path(root: &Value, expr: &str) -> Result<Value, String> {
    let trimmed = expr.trim();
    if trimmed.is_empty() || trimmed == "$" {
        return Ok(root.clone());
    }

    let (segments, multi_result) = parse_json_path(trimmed)?;
    if segments.is_empty() {
        return Ok(root.clone());
    }

    let mut current: Vec<&Value> = vec![root];
    for seg in &segments {
        let mut next: Vec<&Value> = Vec::new();
        for node in &current {
            match seg {
                PathSegment::Field(name) => {
                    if let Value::Object(map) = node
                        && let Some(val) = map.get(name)
                    {
                        next.push(val);
                    }
                }
                PathSegment::RecursiveField(name) => {
                    collect_recursive(node, name, &mut next);
                }
                PathSegment::Index(idx) => {
                    if let Value::Array(arr) = node {
                        let resolved = if *idx < 0 {
                            arr.len() as isize + *idx
                        } else {
                            *idx
                        };
                        if resolved >= 0 && (resolved as usize) < arr.len() {
                            next.push(&arr[resolved as usize]);
                        }
                    }
                }
                PathSegment::Wildcard => match node {
                    Value::Array(arr) => next.extend(arr.iter()),
                    Value::Object(map) => next.extend(map.values()),
                    _ => {}
                },
                PathSegment::Slice(start, end) => {
                    if let Value::Array(arr) = node {
                        let len = arr.len() as isize;
                        let s = start
                            .map(|v| if v < 0 { (len + v).max(0) } else { v.min(len) })
                            .unwrap_or(0) as usize;
                        let e = end
                            .map(|v| if v < 0 { (len + v).max(0) } else { v.min(len) })
                            .unwrap_or(len) as usize;
                        if s < e {
                            next.extend(arr[s..e].iter());
                        }
                    }
                }
            }
        }
        current = next;
    }

    if multi_result {
        Ok(Value::Array(current.into_iter().cloned().collect()))
    } else if current.is_empty() {
        Ok(Value::Null)
    } else {
        Ok(current[0].clone())
    }
}

fn collect_recursive<'a>(node: &'a Value, field: &str, out: &mut Vec<&'a Value>) {
    match node {
        Value::Object(map) => {
            if let Some(val) = map.get(field) {
                out.push(val);
            }
            for val in map.values() {
                collect_recursive(val, field, out);
            }
        }
        Value::Array(arr) => {
            for val in arr {
                collect_recursive(val, field, out);
            }
        }
        _ => {}
    }
}

fn parse_json_path(expr: &str) -> Result<(Vec<PathSegment>, bool), String> {
    let chars: Vec<char> = expr.chars().collect();
    let mut i = 0;
    let mut segments = Vec::new();
    let mut multi = false;

    if chars.first() == Some(&'$') {
        i = 1;
    } else if chars.first().is_some_and(|c| *c != '.' && *c != '[') {
        // Shorthand like `data.items[0].name`
        let start = i;
        while i < chars.len() && chars[i] != '.' && chars[i] != '[' {
            i += 1;
        }
        let name: String = chars[start..i].iter().collect();
        let name = name.trim();
        if !name.is_empty() {
            segments.push(PathSegment::Field(name.to_string()));
        }
    }

    while i < chars.len() {
        if chars[i] == '.' {
            if i + 1 < chars.len() && chars[i + 1] == '.' {
                // Recursive descent `..field`
                i += 2;
                multi = true;
                if i < chars.len() && chars[i] == '*' {
                    i += 1;
                    segments.push(PathSegment::Wildcard);
                    continue;
                }
                let start = i;
                while i < chars.len() && chars[i] != '.' && chars[i] != '[' {
                    i += 1;
                }
                let name: String = chars[start..i].iter().collect();
                if name.is_empty() {
                    return Err("Expected field name after '..'".into());
                }
                segments.push(PathSegment::RecursiveField(name));
            } else {
                // Single dot `.field` or `.*`
                i += 1;
                if i >= chars.len() {
                    return Err("Trailing '.' in JSONPath".into());
                }
                if chars[i] == '*' {
                    i += 1;
                    multi = true;
                    segments.push(PathSegment::Wildcard);
                    continue;
                }
                let start = i;
                while i < chars.len() && chars[i] != '.' && chars[i] != '[' {
                    i += 1;
                }
                let name: String = chars[start..i].iter().collect();
                if name.is_empty() {
                    return Err("Empty field name in JSONPath".into());
                }
                segments.push(PathSegment::Field(name));
            }
        } else if chars[i] == '[' {
            i += 1;
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            if i >= chars.len() {
                return Err("Unclosed '[' in JSONPath".into());
            }

            if chars[i] == '\'' || chars[i] == '"' {
                let quote = chars[i];
                i += 1;
                let mut name = String::new();
                while i < chars.len() && chars[i] != quote {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        i += 1;
                    }
                    name.push(chars[i]);
                    i += 1;
                }
                if i >= chars.len() {
                    return Err("Unclosed quote in JSONPath bracket".into());
                }
                i += 1; // closing quote
                while i < chars.len() && chars[i].is_whitespace() {
                    i += 1;
                }
                if i >= chars.len() || chars[i] != ']' {
                    return Err("Expected ']' after quoted field name".into());
                }
                i += 1;
                segments.push(PathSegment::Field(name));
            } else {
                let start = i;
                while i < chars.len() && chars[i] != ']' {
                    i += 1;
                }
                if i >= chars.len() {
                    return Err("Unclosed '[' in JSONPath".into());
                }
                let inner: String = chars[start..i].iter().collect();
                let inner = inner.trim();
                i += 1;

                if inner == "*" {
                    multi = true;
                    segments.push(PathSegment::Wildcard);
                } else if let Some((s_str, e_str)) = inner.split_once(':') {
                    let s_trim = s_str.trim();
                    let e_trim = e_str.trim();
                    let s = if s_trim.is_empty() {
                        None
                    } else {
                        Some(
                            s_trim
                                .parse::<isize>()
                                .map_err(|_| format!("Invalid slice start '{s_trim}'"))?,
                        )
                    };
                    let e = if e_trim.is_empty() {
                        None
                    } else {
                        Some(
                            e_trim
                                .parse::<isize>()
                                .map_err(|_| format!("Invalid slice end '{e_trim}'"))?,
                        )
                    };
                    multi = true;
                    segments.push(PathSegment::Slice(s, e));
                } else {
                    let idx = inner
                        .parse::<isize>()
                        .map_err(|_| format!("Invalid array index '{inner}'"))?;
                    segments.push(PathSegment::Index(idx));
                }
            }
        } else {
            return Err(format!("Unexpected character '{}' in JSONPath", chars[i]));
        }
    }

    Ok((segments, multi))
}

/// Project a JSON value into a tabular view.
///
/// Works directly on a non-empty array of objects, or unwraps the first non-empty
/// array-of-objects field inside a top-level object (`source_path = Some("$.<key>")`).
pub fn extract_json_table(value: &Value) -> Option<JsonTable> {
    match value {
        Value::Array(items) => build_table_from_array(items, None),
        Value::Object(map) => {
            for (k, v) in map {
                if let Value::Array(items) = v
                    && let Some(table) = build_table_from_array(items, Some(format!("$.{k}")))
                {
                    return Some(table);
                }
            }
            None
        }
        _ => None,
    }
}

fn build_table_from_array(items: &[Value], source_path: Option<String>) -> Option<JsonTable> {
    if items.is_empty() {
        return None;
    }
    if !items.iter().all(|v| v.is_object()) {
        return None;
    }

    let mut columns: Vec<String> = Vec::new();
    for item in items {
        if let Value::Object(map) = item {
            for k in map.keys() {
                if !columns.contains(k) {
                    columns.push(k.clone());
                }
            }
        }
    }

    if columns.is_empty() {
        return None;
    }

    let rows = items
        .iter()
        .map(|item| {
            let map = item.as_object();
            columns
                .iter()
                .map(|col| {
                    map.and_then(|m| m.get(col))
                        .map(format_cell_value)
                        .unwrap_or_default()
                })
                .collect()
        })
        .collect();

    Some(JsonTable {
        source_path,
        columns,
        rows,
    })
}

fn format_cell_value(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        Value::Array(_) | Value::Object(_) => serde_json::to_string(value).unwrap_or_default(),
    }
}

/// Find all case-insensitive non-overlapping byte spans matching `query` inside `text`.
pub fn find_text_matches(text: &str, query: &str) -> Vec<(usize, usize)> {
    let q = query.trim();
    if q.is_empty() || text.is_empty() {
        return Vec::new();
    }

    // Fast path for pure ASCII (most API JSON responses) so byte offsets are exact.
    if text.is_ascii() && q.is_ascii() {
        let lower_text = text.to_ascii_lowercase();
        let lower_q = q.to_ascii_lowercase();
        let mut out = Vec::new();
        let mut start = 0;
        while let Some(pos) = lower_text[start..].find(&lower_q) {
            let abs = start + pos;
            let end = abs + lower_q.len();
            out.push((abs, end));
            start = end;
        }
        return out;
    }

    // Unicode-safe fallback mapping lowered char offsets back to original byte offsets.
    let q_lower = q.to_lowercase();
    let mut lowered = String::with_capacity(text.len());
    let mut byte_map: Vec<usize> = Vec::with_capacity(text.len() + 1);
    for (orig_idx, ch) in text.char_indices() {
        for lc in ch.to_lowercase() {
            let start = lowered.len();
            lowered.push(lc);
            for _ in start..lowered.len() {
                byte_map.push(orig_idx);
            }
        }
    }
    byte_map.push(text.len());

    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(rel) = lowered[pos..].find(&q_lower) {
        let l_start = pos + rel;
        let l_end = l_start + q_lower.len();
        let orig_start = byte_map[l_start];
        let orig_end = byte_map[l_end];
        out.push((orig_start, orig_end));
        pos = l_end;
    }
    out
}

/// Convert byte-span matches into unique 0-based line numbers.
pub fn matching_line_numbers(text: &str, matches: &[(usize, usize)]) -> Vec<usize> {
    let mut lines = Vec::new();
    let mut last_line: Option<usize> = None;
    for &(start, _) in matches {
        let safe_start = start.min(text.len());
        let line = text[..safe_start].bytes().filter(|&b| b == b'\n').count();
        if last_line != Some(line) {
            lines.push(line);
            last_line = Some(line);
        }
    }
    lines
}

/// Convert a UTF-8 byte offset in `text` to `(0-based line, 0-based UTF-16 column)`.
pub fn byte_offset_to_position(text: &str, byte_offset: usize) -> (u32, u32) {
    let clamped = byte_offset.min(text.len());
    let prefix = &text[..clamped];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() as u32;
    let line_start = prefix.rfind('\n').map_or(0, |idx| idx + 1);
    let col = prefix[line_start..].encode_utf16().count() as u32;
    (line, col)
}

// ---- Response Diff ----

const MAX_DIFF_CELLS: usize = 4_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    Equal,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResponseDiff {
    pub lines: Vec<DiffLine>,
    pub added: usize,
    pub removed: usize,
    pub unchanged: usize,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffDisplayRow {
    Line(DiffLine),
    Separator { hidden_lines: usize },
}

/// Pretty-print JSON when `pretty` is true so structural diffs align cleanly.
pub fn normalize_body_for_diff(body: &str, pretty: bool) -> String {
    if pretty && let Some(formatted) = crate::request::pretty_format_json(body) {
        return formatted;
    }
    body.to_string()
}

/// Compute a unified line diff between `old_text` and `new_text`.
///
/// Uses prefix/suffix trimming plus an LCS DP table on the differing middle
/// slice, falling back to a linear removed+added block when the middle slice
/// exceeds `4_000_000` cells so huge responses never freeze or OOM.
pub fn diff_lines(old_text: &str, new_text: &str) -> ResponseDiff {
    let old_lines: Vec<&str> = old_text.lines().collect();
    let new_lines: Vec<&str> = new_text.lines().collect();

    let mut prefix = 0usize;
    let min_len = old_lines.len().min(new_lines.len());
    while prefix < min_len && old_lines[prefix] == new_lines[prefix] {
        prefix += 1;
    }

    let mut old_end = old_lines.len();
    let mut new_end = new_lines.len();
    while old_end > prefix && new_end > prefix && old_lines[old_end - 1] == new_lines[new_end - 1] {
        old_end -= 1;
        new_end -= 1;
    }

    let mid_old = &old_lines[prefix..old_end];
    let mid_new = &new_lines[prefix..new_end];

    let mut lines = Vec::with_capacity(old_lines.len().max(new_lines.len()));
    let mut added = 0usize;
    let mut removed = 0usize;
    let mut unchanged = 0usize;

    for (i, line) in old_lines[..prefix].iter().enumerate() {
        lines.push(DiffLine {
            kind: DiffLineKind::Equal,
            old_line: Some(i + 1),
            new_line: Some(i + 1),
            text: (*line).to_string(),
        });
        unchanged += 1;
    }

    let mut truncated = false;
    let cells = mid_old.len().saturating_mul(mid_new.len());
    if mid_old.is_empty() && mid_new.is_empty() {
        // Identical inputs.
    } else if cells > MAX_DIFF_CELLS {
        truncated = true;
        for (i, line) in mid_old.iter().enumerate() {
            lines.push(DiffLine {
                kind: DiffLineKind::Removed,
                old_line: Some(prefix + i + 1),
                new_line: None,
                text: (*line).to_string(),
            });
            removed += 1;
        }
        for (j, line) in mid_new.iter().enumerate() {
            lines.push(DiffLine {
                kind: DiffLineKind::Added,
                old_line: None,
                new_line: Some(prefix + j + 1),
                text: (*line).to_string(),
            });
            added += 1;
        }
    } else {
        let m = mid_old.len();
        let n = mid_new.len();
        let cols = n + 1;
        let mut dp = vec![0u32; (m + 1) * cols];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                dp[i * cols + j] = if mid_old[i] == mid_new[j] {
                    dp[(i + 1) * cols + (j + 1)] + 1
                } else {
                    dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
                };
            }
        }

        let mut i = 0usize;
        let mut j = 0usize;
        while i < m || j < n {
            if i < m && j < n && mid_old[i] == mid_new[j] {
                lines.push(DiffLine {
                    kind: DiffLineKind::Equal,
                    old_line: Some(prefix + i + 1),
                    new_line: Some(prefix + j + 1),
                    text: mid_old[i].to_string(),
                });
                unchanged += 1;
                i += 1;
                j += 1;
            } else if i < m && (j == n || dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)]) {
                lines.push(DiffLine {
                    kind: DiffLineKind::Removed,
                    old_line: Some(prefix + i + 1),
                    new_line: None,
                    text: mid_old[i].to_string(),
                });
                removed += 1;
                i += 1;
            } else {
                lines.push(DiffLine {
                    kind: DiffLineKind::Added,
                    old_line: None,
                    new_line: Some(prefix + j + 1),
                    text: mid_new[j].to_string(),
                });
                added += 1;
                j += 1;
            }
        }
    }

    for (offset, line) in old_lines[old_end..].iter().enumerate() {
        lines.push(DiffLine {
            kind: DiffLineKind::Equal,
            old_line: Some(old_end + offset + 1),
            new_line: Some(new_end + offset + 1),
            text: (*line).to_string(),
        });
        unchanged += 1;
    }

    ResponseDiff {
        lines,
        added,
        removed,
        unchanged,
        truncated,
    }
}

/// Filter unchanged regions down to `context` lines around every changed line,
/// inserting `DiffDisplayRow::Separator` rows for collapsed runs.
pub fn filter_diff_hunks(lines: &[DiffLine], context: usize) -> Vec<DiffDisplayRow> {
    if lines.is_empty() {
        return Vec::new();
    }
    let len = lines.len();
    let mut visible = vec![false; len];
    let mut any_change = false;
    for (i, line) in lines.iter().enumerate() {
        if line.kind != DiffLineKind::Equal {
            any_change = true;
            let start = i.saturating_sub(context);
            let end = (i + context + 1).min(len);
            for flag in &mut visible[start..end] {
                *flag = true;
            }
        }
    }
    if !any_change {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut hidden = 0usize;
    for (i, line) in lines.iter().enumerate() {
        if visible[i] {
            if hidden > 0 {
                out.push(DiffDisplayRow::Separator {
                    hidden_lines: hidden,
                });
                hidden = 0;
            }
            out.push(DiffDisplayRow::Line(line.clone()));
        } else {
            hidden += 1;
        }
    }
    if hidden > 0 {
        out.push(DiffDisplayRow::Separator {
            hidden_lines: hidden,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn evaluates_json_path_expressions() {
        let doc = json!({
            "meta": { "total": 3, "author": { "name": "Dwi" } },
            "data": [
                { "id": 1, "name": "Alpha", "tags": ["a", "b"] },
                { "id": 2, "name": "Beta", "tags": ["c"] },
                { "id": 3, "name": "Gamma", "tags": ["d", "e"] }
            ],
            "kebab-key": "ok"
        });

        assert_eq!(evaluate_json_path(&doc, "$").unwrap(), doc);
        assert_eq!(evaluate_json_path(&doc, "$.meta.total").unwrap(), json!(3));
        assert_eq!(evaluate_json_path(&doc, "meta.total").unwrap(), json!(3));
        assert_eq!(
            evaluate_json_path(&doc, "$['kebab-key']").unwrap(),
            json!("ok")
        );
        assert_eq!(
            evaluate_json_path(&doc, r#"$["meta"]["author"]["name"]"#).unwrap(),
            json!("Dwi")
        );
        assert_eq!(
            evaluate_json_path(&doc, "$.data[1].name").unwrap(),
            json!("Beta")
        );
        assert_eq!(
            evaluate_json_path(&doc, "$.data[-1].name").unwrap(),
            json!("Gamma")
        );
        assert_eq!(
            evaluate_json_path(&doc, "$.data[*].name").unwrap(),
            json!(["Alpha", "Beta", "Gamma"])
        );
        assert_eq!(
            evaluate_json_path(&doc, "$.data[0:2].id").unwrap(),
            json!([1, 2])
        );
        let mut all_names: Vec<String> = evaluate_json_path(&doc, "$..name")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        all_names.sort();
        assert_eq!(all_names, vec!["Alpha", "Beta", "Dwi", "Gamma"]);
        assert_eq!(evaluate_json_path(&doc, "$.missing").unwrap(), Value::Null);
        assert!(evaluate_json_path(&doc, "$.data[").is_err());
        assert!(evaluate_json_path(&doc, "$.data[abc]").is_err());
    }

    #[test]
    fn extracts_json_table_direct_and_wrapped() {
        let direct = json!([
            { "id": 1, "name": "Alice" },
            { "id": 2, "name": "Bob", "role": "admin" }
        ]);
        let table = extract_json_table(&direct).unwrap();
        assert_eq!(table.source_path, None);
        assert_eq!(table.columns, vec!["id", "name", "role"]);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0], vec!["1", "Alice", ""]);
        assert_eq!(table.rows[1], vec!["2", "Bob", "admin"]);

        let wrapped = json!({
            "ok": true,
            "data": [
                { "code": "ID", "count": 5 }
            ]
        });
        let wtable = extract_json_table(&wrapped).unwrap();
        assert_eq!(wtable.source_path.as_deref(), Some("$.data"));
        assert_eq!(wtable.columns, vec!["code", "count"]);
        assert_eq!(wtable.rows, vec![vec!["ID", "5"]]);

        assert!(extract_json_table(&json!([1, 2, 3])).is_none());
        assert!(extract_json_table(&json!([])).is_none());
        assert!(extract_json_table(&json!({"a": 1})).is_none());
    }

    #[test]
    fn finds_case_insensitive_matches_and_lines() {
        let text = "line one hello\nline two HELLO\nline three";
        let matches = find_text_matches(text, "hello");
        assert_eq!(matches.len(), 2);
        assert_eq!(&text[matches[0].0..matches[0].1], "hello");
        assert_eq!(&text[matches[1].0..matches[1].1], "HELLO");
        assert_eq!(matching_line_numbers(text, &matches), vec![0, 1]);
        assert_eq!(byte_offset_to_position(text, matches[1].0), (1, 9));
    }

    #[test]
    fn unicode_search_is_safe() {
        let text = "Café résumé café";
        let matches = find_text_matches(text, "café");
        assert_eq!(matches.len(), 2);
        assert_eq!(&text[matches[0].0..matches[0].1], "Café");
        assert_eq!(&text[matches[1].0..matches[1].1], "café");
    }

    #[test]
    fn diff_lines_identical_and_json_changes() {
        let same = diff_lines("{\n  \"a\": 1\n}", "{\n  \"a\": 1\n}");
        assert_eq!(same.added, 0);
        assert_eq!(same.removed, 0);
        assert_eq!(same.unchanged, 3);
        assert!(!same.truncated);
        assert!(filter_diff_hunks(&same.lines, 2).is_empty());

        let old_json = normalize_body_for_diff(r#"{"id":1,"name":"Alice","ok":true}"#, true);
        let new_json =
            normalize_body_for_diff(r#"{"id":1,"name":"Bob","ok":true,"role":"admin"}"#, true);
        let diff = diff_lines(&old_json, &new_json);
        assert!(!diff.truncated);
        assert!(diff.removed >= 1);
        assert!(diff.added >= 2);
        assert!(diff.lines.iter().any(|l| {
            l.kind == DiffLineKind::Removed
                && l.text.contains("\"Alice\"")
                && l.old_line.is_some()
                && l.new_line.is_none()
        }));
        assert!(diff.lines.iter().any(|l| {
            l.kind == DiffLineKind::Added
                && l.text.contains("\"Bob\"")
                && l.old_line.is_none()
                && l.new_line.is_some()
        }));
        assert_eq!(diff.lines[0].old_line, Some(1));
        assert_eq!(diff.lines[0].new_line, Some(1));
    }

    #[test]
    fn filter_diff_hunks_collapses_unchanged_runs() {
        let old: Vec<String> = (1..=15).map(|i| format!("line {i}")).collect();
        let mut new = old.clone();
        new[7] = "line 8 changed".to_string();
        let diff = diff_lines(&old.join("\n"), &new.join("\n"));
        let rows = filter_diff_hunks(&diff.lines, 2);

        // Expect: Separator(5), Equal 6, Equal 7, Removed 8, Added 8, Equal 9, Equal 10, Separator(5)
        assert_eq!(
            rows.first(),
            Some(&DiffDisplayRow::Separator { hidden_lines: 5 })
        );
        assert_eq!(
            rows.last(),
            Some(&DiffDisplayRow::Separator { hidden_lines: 5 })
        );
        let line_rows = rows
            .iter()
            .filter(|r| matches!(r, DiffDisplayRow::Line(_)))
            .count();
        assert_eq!(line_rows, 6);
    }

    #[test]
    fn diff_lines_falls_back_when_matrix_exceeds_cap() {
        let old: Vec<String> = (0..2050).map(|i| format!("old-{i}")).collect();
        let new: Vec<String> = (0..2050).map(|i| format!("new-{i}")).collect();
        let diff = diff_lines(&old.join("\n"), &new.join("\n"));
        assert!(diff.truncated);
        assert_eq!(diff.removed, 2050);
        assert_eq!(diff.added, 2050);
        assert_eq!(diff.unchanged, 0);
    }
}
