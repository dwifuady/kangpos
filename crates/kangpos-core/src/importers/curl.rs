// Parse pasted cURL commands (bash / POSIX / Chrome DevTools bash & cmd) into a RequestSpec.

use crate::request::normalize_url_query;
use crate::{AuthSpec, BodyField, BodyFieldKind, BodyType, HttpMethod, KeyValue, RequestSpec};

/// Quick check whether pasted text looks like a `curl` command.
pub fn looks_like_curl(text: &str) -> bool {
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    let lower = trimmed.to_ascii_lowercase();
    for prefix in [
        "curl ",
        "curl\t",
        "curl\r",
        "curl\n",
        "curl.exe ",
        "curl.exe\t",
    ] {
        if lower.starts_with(prefix) {
            return true;
        }
    }
    false
}

/// Parse a cURL command string into a KangPos `RequestSpec`.
pub fn parse_curl(input: &str) -> Result<RequestSpec, String> {
    let cleaned = input.trim_start_matches('\u{feff}').trim();
    if cleaned.is_empty() {
        return Err("Empty cURL command".into());
    }

    let is_cmd_style = looks_like_cmd_curl(cleaned);
    let normalized = strip_line_continuations(cleaned, is_cmd_style);
    let tokens = tokenize(&normalized, is_cmd_style)?;
    if tokens.is_empty() {
        return Err("Empty cURL command".into());
    }

    let first_lower = tokens[0].to_ascii_lowercase();
    let start_idx = if first_lower == "curl" || first_lower == "curl.exe" {
        1
    } else {
        return Err("Command does not start with 'curl'".into());
    };

    let mut spec = RequestSpec::default();
    let mut explicit_method: Option<HttpMethod> = None;
    let mut force_get = false;
    let mut data_parts: Vec<String> = Vec::new();
    let mut has_data = false;
    let mut form_fields: Vec<BodyField> = Vec::new();
    let mut basic_user: Option<String> = None;
    let mut url: Option<String> = None;

    let mut i = start_idx;
    while i < tokens.len() {
        let tok = tokens[i].as_str();
        let next_val = |idx: &mut usize| -> Result<String, String> {
            *idx += 1;
            tokens
                .get(*idx)
                .cloned()
                .ok_or_else(|| format!("Missing value for flag {tok}"))
        };

        if tok == "--" {
            i += 1;
            while i < tokens.len() {
                if url.is_none() {
                    url = Some(tokens[i].clone());
                }
                i += 1;
            }
            break;
        }

        // Combined short/long flags like `-XPOST`, `--header=...`, `--request=...`, `--url=...`
        if let Some(rest) = tok.strip_prefix("--request=") {
            explicit_method = parse_method_arg(rest)?;
        } else if let Some(rest) = tok.strip_prefix("--header=") {
            push_header(&mut spec, rest);
        } else if let Some(rest) = tok
            .strip_prefix("--data=")
            .or_else(|| tok.strip_prefix("--data-raw="))
            .or_else(|| tok.strip_prefix("--data-binary="))
            .or_else(|| tok.strip_prefix("--data-ascii="))
            .or_else(|| tok.strip_prefix("--data-urlencode="))
        {
            has_data = true;
            data_parts.push(rest.to_string());
        } else if let Some(rest) = tok.strip_prefix("--form=") {
            form_fields.push(parse_form_field(rest));
        } else if let Some(rest) = tok.strip_prefix("--user=") {
            basic_user = Some(rest.to_string());
        } else if let Some(rest) = tok.strip_prefix("--url=") {
            url = Some(rest.to_string());
        } else if let Some(rest) = tok.strip_prefix("--user-agent=") {
            spec.headers.push(kv("User-Agent", rest));
        } else if let Some(rest) = tok.strip_prefix("--referer=") {
            spec.headers.push(kv("Referer", rest));
        } else if let Some(rest) = tok.strip_prefix("--cookie=") {
            spec.headers.push(kv("Cookie", rest));
        } else {
            match tok {
                "-X" | "--request" => {
                    let v = next_val(&mut i)?;
                    explicit_method = parse_method_arg(&v)?;
                }
                "-H" | "--header" => {
                    let v = next_val(&mut i)?;
                    push_header(&mut spec, &v);
                }
                "-d" | "--data" | "--data-raw" | "--data-binary" | "--data-ascii"
                | "--data-urlencode" => {
                    let v = next_val(&mut i)?;
                    has_data = true;
                    data_parts.push(v);
                }
                "-F" | "--form" => {
                    let v = next_val(&mut i)?;
                    form_fields.push(parse_form_field(&v));
                }
                "-u" | "--user" => {
                    basic_user = Some(next_val(&mut i)?);
                }
                "--url" => {
                    url = Some(next_val(&mut i)?);
                }
                "-G" | "--get" => {
                    force_get = true;
                }
                "-A" | "--user-agent" => {
                    let v = next_val(&mut i)?;
                    spec.headers.push(kv("User-Agent", &v));
                }
                "-e" | "--referer" => {
                    let v = next_val(&mut i)?;
                    spec.headers.push(kv("Referer", &v));
                }
                "-b" | "--cookie" => {
                    let v = next_val(&mut i)?;
                    spec.headers.push(kv("Cookie", &v));
                }
                // Ignored boolean flags
                "-L" | "--location" | "-k" | "--insecure" | "-s" | "--silent" | "-S"
                | "--show-error" | "-i" | "--include" | "-v" | "--verbose" | "-f" | "--fail"
                | "--compressed" | "--http1.1" | "--http2" | "-g" | "--globoff" | "-N"
                | "--no-buffer" | "--raw" | "-q" | "-4" | "-6" | "-I" | "--head" => {
                    if matches!(tok, "-I" | "--head") && explicit_method.is_none() {
                        explicit_method = Some(HttpMethod::HEAD);
                    }
                }
                // Known value-taking ignored flags
                "-m" | "--max-time" | "--connect-timeout" | "-o" | "--output" | "-c"
                | "--cookie-jar" | "--resolve" | "-x" | "--proxy" | "--retry" | "--cacert"
                | "--cert" | "--key" | "-w" | "--write-out" | "-D" | "--dump-header" => {
                    let _ = next_val(&mut i)?;
                }
                t if t.starts_with("-X") && t.len() > 2 => {
                    explicit_method = parse_method_arg(&t[2..])?;
                }
                t if t.starts_with("-H") && t.len() > 2 => {
                    push_header(&mut spec, &t[2..]);
                }
                t if t.starts_with("-d") && t.len() > 2 => {
                    has_data = true;
                    data_parts.push(t[2..].to_string());
                }
                t if t.starts_with("--") && t.contains('=') => {
                    // Unknown --flag=value; ignore safely.
                }
                t if t.starts_with('-') && t.len() > 1 && !t.starts_with("--") => {
                    // Combined short boolean flags like `-sSLk`
                    if t.chars().skip(1).all(|c| {
                        matches!(
                            c,
                            'L' | 'k' | 's' | 'S' | 'i' | 'v' | 'f' | 'g' | 'N' | 'q' | 'G' | 'I'
                        )
                    }) {
                        if t.contains('G') {
                            force_get = true;
                        }
                        if t.contains('I') && explicit_method.is_none() {
                            explicit_method = Some(HttpMethod::HEAD);
                        }
                    }
                }
                t if t.starts_with('-') => {
                    // Unknown long flag; ignore safely.
                }
                positional => {
                    if url.is_none() {
                        url = Some(positional.to_string());
                    }
                }
            }
        }
        i += 1;
    }

    let Some(final_url) = url.filter(|u| !u.trim().is_empty()) else {
        return Err("No URL found in cURL command".into());
    };
    spec.url = final_url;

    // Extract Bearer auth from Authorization header if present.
    if let Some(auth_idx) = spec
        .headers
        .iter()
        .position(|h| h.key.eq_ignore_ascii_case("authorization"))
    {
        let auth_val = spec.headers[auth_idx].value.trim().to_string();
        if let Some(token) = strip_prefix_ignore_case(&auth_val, "bearer ") {
            spec.auth = AuthSpec::Bearer {
                token: token.trim().to_string(),
            };
            spec.headers.remove(auth_idx);
        } else if basic_user.is_none()
            && let Some(encoded) = strip_prefix_ignore_case(&auth_val, "basic ")
            && let Ok(decoded) =
                base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded.trim())
            && let Ok(pair) = String::from_utf8(decoded)
        {
            let (username, password) = pair.split_once(':').unwrap_or((&pair, ""));
            spec.auth = AuthSpec::Basic {
                username: username.to_string(),
                password: password.to_string(),
            };
            spec.headers.remove(auth_idx);
        }
    } else if let Some(user_pass) = basic_user {
        let (username, password) = user_pass.split_once(':').unwrap_or((&user_pass, ""));
        spec.auth = AuthSpec::Basic {
            username: username.to_string(),
            password: password.to_string(),
        };
    }

    if force_get && has_data {
        for part in &data_parts {
            for seg in part.split('&') {
                if seg.is_empty() {
                    continue;
                }
                let (k, v) = seg.split_once('=').unwrap_or((seg, ""));
                spec.query.push(kv(k, v));
            }
        }
        spec.method = explicit_method.unwrap_or(HttpMethod::GET);
    } else if !form_fields.is_empty() {
        spec.body.body_type = BodyType::Multipart;
        spec.body.fields = form_fields;
        spec.method = explicit_method.unwrap_or(HttpMethod::POST);
    } else if has_data {
        let raw_body = data_parts.join("&");
        let content_type = spec
            .headers
            .iter()
            .find(|h| h.key.eq_ignore_ascii_case("content-type"))
            .map(|h| h.value.to_ascii_lowercase());

        let body_type = detect_body_type(content_type.as_deref(), &raw_body);
        spec.body.body_type = body_type;
        if body_type == BodyType::FormUrlencoded {
            for seg in raw_body.split('&') {
                if seg.is_empty() {
                    continue;
                }
                let (k, v) = seg.split_once('=').unwrap_or((seg, ""));
                spec.body.fields.push(BodyField {
                    key: decode_form_component(k),
                    value: decode_form_component(v),
                    enabled: true,
                    kind: BodyFieldKind::Text,
                    description: None,
                });
            }
            spec.body.raw = raw_body;
        } else {
            spec.body.raw = raw_body;
        }
        spec.method = explicit_method.unwrap_or(HttpMethod::POST);
    } else {
        spec.method = explicit_method.unwrap_or(HttpMethod::GET);
    }

    normalize_url_query(&mut spec);
    Ok(spec)
}

fn looks_like_cmd_curl(text: &str) -> bool {
    text.contains("^\r\n") || text.contains("^\n") || text.contains("^\"")
}

fn strip_line_continuations(input: &str, is_cmd: bool) -> String {
    let mut s = input.replace("\r\n", "\n").replace('\r', "\n");
    if is_cmd {
        s = s.replace("^\n", " ");
    }
    s = s.replace("\\\n", " ");
    s
}

fn tokenize(input: &str, is_cmd: bool) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];

        if ch.is_ascii_whitespace() {
            if in_token {
                tokens.push(std::mem::take(&mut current));
                in_token = false;
            }
            i += 1;
            continue;
        }

        // ANSI-C quoting: $'...'
        if ch == '$' && i + 1 < chars.len() && chars[i + 1] == '\'' {
            in_token = true;
            i += 2;
            while i < chars.len() && chars[i] != '\'' {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                    match chars[i] {
                        'n' => current.push('\n'),
                        'r' => current.push('\r'),
                        't' => current.push('\t'),
                        '\\' => current.push('\\'),
                        '\'' => current.push('\''),
                        '"' => current.push('"'),
                        'x' if i + 2 < chars.len() => {
                            let hex: String = chars[i + 1..i + 3].iter().collect();
                            if let Ok(byte) = u8::from_str_radix(&hex, 16) {
                                current.push(byte as char);
                                i += 2;
                            } else {
                                current.push('x');
                            }
                        }
                        'u' if i + 4 < chars.len() => {
                            let hex: String = chars[i + 1..i + 5].iter().collect();
                            if let Ok(code) = u32::from_str_radix(&hex, 16)
                                && let Some(c) = char::from_u32(code)
                            {
                                current.push(c);
                                i += 4;
                            } else {
                                current.push('u');
                            }
                        }
                        other => current.push(other),
                    }
                } else {
                    current.push(chars[i]);
                }
                i += 1;
            }
            if i < chars.len() && chars[i] == '\'' {
                i += 1;
            }
            continue;
        }

        // Single-quoted literal string (bash)
        if ch == '\'' {
            in_token = true;
            i += 1;
            while i < chars.len() && chars[i] != '\'' {
                current.push(chars[i]);
                i += 1;
            }
            if i >= chars.len() {
                return Err("Unterminated single quote in cURL command".into());
            }
            i += 1;
            continue;
        }

        // Double-quoted string
        if ch == '"' {
            in_token = true;
            i += 1;
            while i < chars.len() {
                let c = chars[i];
                if is_cmd && c == '^' && i + 1 < chars.len() {
                    if chars[i + 1] == '"' {
                        // Windows CMD DevTools escapes inner quotes as ^" (or ^\")
                        current.push('"');
                        i += 2;
                        continue;
                    }
                    if chars[i + 1] == '\\' && i + 2 < chars.len() && chars[i + 2] == '"' {
                        current.push('"');
                        i += 3;
                        continue;
                    }
                    if chars[i + 1] == '^' {
                        current.push('^');
                        i += 2;
                        continue;
                    }
                    if chars[i + 1] == '%' {
                        current.push('%');
                        i += 2;
                        continue;
                    }
                    if chars[i + 1] == '&' {
                        current.push('&');
                        i += 2;
                        continue;
                    }
                }
                if c == '"' {
                    i += 1;
                    break;
                }
                if c == '\\' && i + 1 < chars.len() {
                    let next = chars[i + 1];
                    match next {
                        '"' | '\\' | '$' | '`' => {
                            current.push(next);
                            i += 2;
                            continue;
                        }
                        'n' => {
                            current.push('\n');
                            i += 2;
                            continue;
                        }
                        _ => {}
                    }
                }
                current.push(c);
                i += 1;
            }
            continue;
        }

        // Windows CMD caret-escaped quote delimiter: ^"...^" (Chrome DevTools Copy as cURL cmd)
        if is_cmd && ch == '^' && i + 1 < chars.len() && chars[i + 1] == '"' {
            in_token = true;
            i += 2;
            while i < chars.len() {
                if chars[i] == '^' && i + 1 < chars.len() {
                    if chars[i + 1] == '"' {
                        i += 2;
                        break;
                    }
                    if chars[i + 1] == '\\' && i + 2 < chars.len() && chars[i + 2] == '"' {
                        current.push('"');
                        i += 3;
                        continue;
                    }
                    if matches!(chars[i + 1], '^' | '%' | '&' | '<' | '>' | '|') {
                        current.push(chars[i + 1]);
                        i += 2;
                        continue;
                    }
                }
                if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1] == '"' {
                    current.push('"');
                    i += 2;
                    continue;
                }
                current.push(chars[i]);
                i += 1;
            }
            continue;
        }

        // Windows CMD caret escape outside quotes
        if is_cmd && ch == '^' && i + 1 < chars.len() {
            in_token = true;
            current.push(chars[i + 1]);
            i += 2;
            continue;
        }

        // POSIX backslash escape outside quotes
        if !is_cmd && ch == '\\' && i + 1 < chars.len() {
            in_token = true;
            current.push(chars[i + 1]);
            i += 2;
            continue;
        }

        in_token = true;
        current.push(ch);
        i += 1;
    }

    if in_token {
        tokens.push(current);
    }

    Ok(tokens)
}

fn parse_method_arg(raw: &str) -> Result<Option<HttpMethod>, String> {
    HttpMethod::parse(raw)
        .map(Some)
        .ok_or_else(|| format!("Unsupported HTTP method in cURL: {raw}"))
}

fn kv(key: &str, value: &str) -> KeyValue {
    KeyValue {
        key: key.trim().to_string(),
        value: value.trim().to_string(),
        enabled: true,
        description: None,
    }
}

fn push_header(spec: &mut RequestSpec, raw: &str) {
    if let Some((key, value)) = raw.split_once(':') {
        let k = key.trim();
        if !k.is_empty() {
            spec.headers.push(KeyValue {
                key: k.to_string(),
                value: value.trim().to_string(),
                enabled: true,
                description: None,
            });
        }
    }
}

fn parse_form_field(raw: &str) -> BodyField {
    let (key, val) = raw.split_once('=').unwrap_or((raw, ""));
    let (kind, value) = if let Some(path) = val.strip_prefix('@') {
        (BodyFieldKind::File, path.to_string())
    } else {
        (BodyFieldKind::Text, val.to_string())
    };
    BodyField {
        key: key.trim().to_string(),
        value,
        enabled: true,
        kind,
        description: None,
    }
}

fn detect_body_type(content_type: Option<&str>, raw_body: &str) -> BodyType {
    if let Some(ct) = content_type {
        if ct.contains("json") {
            return BodyType::Json;
        }
        if ct.contains("x-www-form-urlencoded") {
            return BodyType::FormUrlencoded;
        }
        if ct.contains("xml") {
            return BodyType::Xml;
        }
    }
    let trimmed = raw_body.trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return BodyType::Json;
    }
    if trimmed.starts_with("<?xml") || (trimmed.starts_with('<') && trimmed.ends_with('>')) {
        return BodyType::Xml;
    }
    if !trimmed.contains('\n')
        && !trimmed.contains('\r')
        && trimmed.contains('=')
        && trimmed.split('&').all(|pair| {
            pair.split_once('=')
                .is_some_and(|(k, _)| !k.trim().is_empty() && !k.contains(' '))
        })
    {
        return BodyType::FormUrlencoded;
    }
    BodyType::Text
}

fn decode_form_component(s: &str) -> String {
    let replaced = s.replace('+', " ");
    let bytes = replaced.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_digit(bytes[i + 1]), hex_digit(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or(replaced)
}

fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn strip_prefix_ignore_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_curl_commands() {
        assert!(looks_like_curl("curl https://example.com"));
        assert!(looks_like_curl("  curl -X POST 'https://example.com'"));
        assert!(looks_like_curl("curl.exe -L https://example.com"));
        assert!(!looks_like_curl("https://example.com"));
        assert!(!looks_like_curl("curling iron"));
    }

    #[test]
    fn parses_chrome_devtools_bash_post_json() {
        let cmd = r#"curl 'https://api.example.com/v1/users?active=true&role=admin' \
  -H 'Accept: application/json' \
  -H 'Authorization: Bearer my-secret-token' \
  -H 'Content-Type: application/json' \
  --data-raw '{"name":"Alice","count":2}' \
  --compressed -L -k"#;

        let spec = parse_curl(cmd).unwrap();
        assert_eq!(spec.method, HttpMethod::POST);
        assert_eq!(spec.url, "https://api.example.com/v1/users");
        assert_eq!(spec.query.len(), 2);
        assert_eq!(spec.query[0].key, "active");
        assert_eq!(spec.query[0].value, "true");
        assert_eq!(spec.query[1].key, "role");
        assert_eq!(spec.query[1].value, "admin");
        assert_eq!(
            spec.auth,
            AuthSpec::Bearer {
                token: "my-secret-token".into()
            }
        );
        assert_eq!(spec.body.body_type, BodyType::Json);
        assert_eq!(spec.body.raw, r#"{"name":"Alice","count":2}"#);
        assert!(
            !spec
                .headers
                .iter()
                .any(|h| h.key.eq_ignore_ascii_case("authorization"))
        );
    }

    #[test]
    fn parses_windows_cmd_curl_with_caret_continuations() {
        let cmd = "curl ^\"https://api.example.com/orders^\" ^\r\n  -X PUT ^\r\n  -H ^\"Content-Type: application/json^\" ^\r\n  --data-raw ^\"{\\\"id\\\":7}^\"";
        let spec = parse_curl(cmd).unwrap();
        assert_eq!(spec.method, HttpMethod::PUT);
        assert_eq!(spec.url, "https://api.example.com/orders");
        assert_eq!(spec.body.body_type, BodyType::Json);
        assert_eq!(spec.body.raw, r#"{"id":7}"#);
    }

    #[test]
    fn parses_basic_auth_and_form_urlencoded() {
        let cmd = r#"curl -u alice:s3cr3t -d "first=Jane+Doe" --data "city=Jakarta" https://example.com/submit"#;
        let spec = parse_curl(cmd).unwrap();
        assert_eq!(spec.method, HttpMethod::POST);
        assert_eq!(
            spec.auth,
            AuthSpec::Basic {
                username: "alice".into(),
                password: "s3cr3t".into()
            }
        );
        assert_eq!(spec.body.body_type, BodyType::FormUrlencoded);
        assert_eq!(spec.body.fields.len(), 2);
        assert_eq!(spec.body.fields[0].key, "first");
        assert_eq!(spec.body.fields[0].value, "Jane Doe");
        assert_eq!(spec.body.fields[1].key, "city");
        assert_eq!(spec.body.fields[1].value, "Jakarta");
    }

    #[test]
    fn parses_multipart_and_file_upload() {
        let cmd =
            r#"curl -F "title=Report" -F "file=@C:\tmp\report.pdf" https://example.com/upload"#;
        let spec = parse_curl(cmd).unwrap();
        assert_eq!(spec.method, HttpMethod::POST);
        assert_eq!(spec.body.body_type, BodyType::Multipart);
        assert_eq!(spec.body.fields.len(), 2);
        assert_eq!(spec.body.fields[0].kind, BodyFieldKind::Text);
        assert_eq!(spec.body.fields[0].key, "title");
        assert_eq!(spec.body.fields[1].kind, BodyFieldKind::File);
        assert_eq!(spec.body.fields[1].value, r"C:\tmp\report.pdf");
    }

    #[test]
    fn parses_get_flag_with_data_as_query_params() {
        let cmd = r#"curl -G --url "https://example.com/search" -d "q=rust" -d "page=2""#;
        let spec = parse_curl(cmd).unwrap();
        assert_eq!(spec.method, HttpMethod::GET);
        assert_eq!(spec.url, "https://example.com/search");
        assert_eq!(spec.query.len(), 2);
        assert_eq!(spec.query[0].key, "q");
        assert_eq!(spec.query[0].value, "rust");
        assert_eq!(spec.query[1].key, "page");
        assert_eq!(spec.query[1].value, "2");
    }

    #[test]
    fn parses_ansi_c_quoting_and_json_detection_without_header() {
        let cmd = r#"curl --data-raw $'{"msg":"hello\nworld"}' https://example.com/echo"#;
        let spec = parse_curl(cmd).unwrap();
        assert_eq!(spec.method, HttpMethod::POST);
        assert_eq!(spec.body.body_type, BodyType::Json);
        assert_eq!(spec.body.raw, "{\"msg\":\"hello\nworld\"}");
    }

    #[test]
    fn errors_when_url_missing() {
        assert!(parse_curl("curl -X GET -H 'Accept: */*'").is_err());
    }
}
