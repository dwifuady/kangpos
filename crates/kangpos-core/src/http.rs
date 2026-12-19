// HTTP execution via reqwest + rustls (including OS native certificate roots),
// with cancellation by request id.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use base64::Engine as _;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::task::AbortHandle;

/// Bodies larger than this are cut off (the response says `truncated`).
const MAX_BODY_BYTES: usize = 50 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendRequestInput {
    pub request_id: String,
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    #[serde(default)]
    pub body: RequestBody,
    #[serde(default)]
    pub options: SendOptions,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum RequestBody {
    #[default]
    None,
    Raw {
        content: String,
    },
    Multipart {
        fields: Vec<MultipartField>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultipartField {
    pub name: String,
    pub value: String,
    /// "text" or "file" (value is then a local path).
    pub kind: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SendOptions {
    pub timeout_ms: u64,
    pub follow_redirects: bool,
    pub verify_tls: bool,
}

impl Default for SendOptions {
    fn default() -> Self {
        Self {
            timeout_ms: 30_000,
            follow_redirects: true,
            verify_tls: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpResponse {
    pub status: u16,
    pub status_text: String,
    pub http_version: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
    pub body_base64: Option<String>,
    pub content_type: Option<String>,
    pub size_bytes: usize,
    pub duration_ms: u128,
    pub truncated: bool,
    pub final_url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    Png,
    Jpeg,
    Webp,
    Gif,
    Svg,
    Bmp,
    Tiff,
    Ico,
    Pnm,
    /// Recognized `image/*` MIME type that cannot be decoded natively (e.g. AVIF/HEIC).
    Other,
}

impl ImageKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Webp => "WebP",
            Self::Gif => "GIF",
            Self::Svg => "SVG",
            Self::Bmp => "BMP",
            Self::Tiff => "TIFF",
            Self::Ico => "ICO",
            Self::Pnm => "PNM",
            Self::Other => "Image",
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
            Self::Gif => "gif",
            Self::Svg => "svg",
            Self::Bmp => "bmp",
            Self::Tiff => "tiff",
            Self::Ico => "ico",
            Self::Pnm => "pnm",
            Self::Other => "img",
        }
    }

    pub const fn is_svg(self) -> bool {
        matches!(self, Self::Svg)
    }

    pub const fn is_previewable(self) -> bool {
        !matches!(self, Self::Other)
    }
}

fn image_kind_from_mime(mime: &str) -> Option<ImageKind> {
    let lower = mime.trim().to_ascii_lowercase();
    match lower.as_str() {
        "image/png" => Some(ImageKind::Png),
        "image/jpeg" | "image/jpg" | "image/pjpeg" => Some(ImageKind::Jpeg),
        "image/webp" => Some(ImageKind::Webp),
        "image/gif" => Some(ImageKind::Gif),
        "image/svg+xml" => Some(ImageKind::Svg),
        "image/bmp" | "image/x-ms-bmp" => Some(ImageKind::Bmp),
        "image/tiff" | "image/tif" => Some(ImageKind::Tiff),
        "image/x-icon" | "image/vnd.microsoft.icon" | "image/ico" => Some(ImageKind::Ico),
        "image/x-portable-anymap"
        | "image/x-portable-bitmap"
        | "image/x-portable-graymap"
        | "image/x-portable-pixmap" => Some(ImageKind::Pnm),
        s if s.starts_with("image/") => Some(ImageKind::Other),
        _ => None,
    }
}

/// Sniff unambiguous raster image signatures from the leading payload bytes.
fn sniff_image_magic(bytes: &[u8]) -> Option<ImageKind> {
    if bytes.len() >= 8 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(ImageKind::Png);
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some(ImageKind::Jpeg);
    }
    if bytes.len() >= 6 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return Some(ImageKind::Gif);
    }
    if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        return Some(ImageKind::Webp);
    }
    if bytes.len() >= 4
        && ((bytes[0] == b'I' && bytes[1] == b'I' && bytes[2] == 0x2A && bytes[3] == 0x00)
            || (bytes[0] == b'M' && bytes[1] == b'M' && bytes[2] == 0x00 && bytes[3] == 0x2A))
    {
        return Some(ImageKind::Tiff);
    }
    None
}

impl HttpResponse {
    /// True when the response declares `application/pdf` (ignoring parameters like `; charset=...`)
    /// or its payload starts with the `%PDF-` header.
    pub fn is_pdf(&self) -> bool {
        if let Some(ct) = self.content_type.as_deref() {
            let mime = ct.split(';').next().unwrap_or("").trim();
            if mime.eq_ignore_ascii_case("application/pdf")
                || mime.eq_ignore_ascii_case("application/x-pdf")
            {
                return true;
            }
        }
        if let Some(body) = self.body.as_deref() {
            return body.starts_with("%PDF-");
        }
        if let Some(b64) = self.body_base64.as_deref() {
            // Base64 of "%PDF-" (5 bytes) starts with "JVBERi0" (first 7 chars).
            if b64.starts_with("JVBERi0") {
                return true;
            }
        }
        false
    }

    /// Detect whether this response is an image, returning its format.
    /// Prefers unambiguous binary magic headers over mis-declared `image/*` or
    /// `application/octet-stream` MIME types, while honoring `image/svg+xml` and
    /// other declared `image/*` content types.
    pub fn image_kind(&self) -> Option<ImageKind> {
        let mime = self
            .content_type
            .as_deref()
            .and_then(|ct| ct.split(';').next())
            .map(str::trim);
        let declared = mime.and_then(image_kind_from_mime);

        // Decode only the first 16 raw bytes (24 base64 chars) for fast magic sniffing.
        let header_bytes: Option<Vec<u8>> = if let Some(b64) = self.body_base64.as_deref() {
            let prefix_len = b64.len().min(24);
            let aligned = (prefix_len / 4) * 4;
            if aligned >= 4 {
                base64::engine::general_purpose::STANDARD
                    .decode(&b64[..aligned])
                    .ok()
            } else {
                None
            }
        } else {
            self.body
                .as_deref()
                .map(|s| s.as_bytes()[..s.len().min(16)].to_vec())
        };

        let sniffed = header_bytes.as_deref().and_then(sniff_image_magic);

        if let Some(kind) = declared {
            // If server declared e.g. `image/jpeg` or `image/avif` but the payload is actually
            // PNG/WebP/GIF/JPEG/TIFF, use the real container format so decoding succeeds.
            if !kind.is_svg()
                && let Some(real) = sniffed
            {
                return Some(real);
            }
            return Some(kind);
        }

        // Only sniff non-image content types when missing or generic binary octet-stream.
        let allow_sniff = match mime {
            None | Some("") => true,
            Some(m) => {
                m.eq_ignore_ascii_case("application/octet-stream")
                    || m.eq_ignore_ascii_case("binary/octet-stream")
            }
        };
        if allow_sniff {
            return sniffed;
        }
        None
    }

    pub fn is_image(&self) -> bool {
        self.image_kind().is_some()
    }

    /// Recover the raw response bytes from either `body_base64` or UTF-8 `body`.
    pub fn body_bytes(&self) -> Option<Vec<u8>> {
        if let Some(b64) = self.body_base64.as_deref() {
            base64::engine::general_purpose::STANDARD.decode(b64).ok()
        } else {
            self.body.as_deref().map(|s| s.as_bytes().to_vec())
        }
    }
}

#[derive(Default)]
pub struct HttpState {
    in_flight: Mutex<HashMap<String, AbortHandle>>,
}

impl HttpState {
    pub fn cancel(&self, request_id: &str) -> bool {
        match self.in_flight.lock().remove(request_id) {
            Some(handle) => {
                handle.abort();
                true
            }
            None => false,
        }
    }
}

pub async fn send(state: &HttpState, input: SendRequestInput) -> Result<HttpResponse, String> {
    let request_id = input.request_id.clone();
    let task = tokio::spawn(execute(input));
    state
        .in_flight
        .lock()
        .insert(request_id.clone(), task.abort_handle());
    let result = task.await;
    state.in_flight.lock().remove(&request_id);
    match result {
        Ok(inner) => inner,
        Err(e) if e.is_cancelled() => Err("Request cancelled".into()),
        Err(e) => Err(format!("Request task failed: {e}")),
    }
}

fn build_client(options: &SendOptions) -> Result<reqwest::Client, String> {
    let redirect = if options.follow_redirects {
        reqwest::redirect::Policy::limited(10)
    } else {
        reqwest::redirect::Policy::none()
    };
    let mut builder = reqwest::Client::builder()
        .redirect(redirect)
        .danger_accept_invalid_certs(!options.verify_tls)
        .user_agent(concat!("KangPos/", env!("CARGO_PKG_VERSION")));
    if options.timeout_ms > 0 {
        builder = builder.timeout(Duration::from_millis(options.timeout_ms));
    }
    builder.build().map_err(|e| e.to_string())
}

async fn execute(input: SendRequestInput) -> Result<HttpResponse, String> {
    let client = build_client(&input.options)?;
    let method = reqwest::Method::from_bytes(input.method.trim().to_uppercase().as_bytes())
        .map_err(|_| format!("Invalid HTTP method: {}", input.method))?;
    let url = reqwest::Url::parse(input.url.trim()).map_err(|e| format!("Invalid URL: {e}"))?;

    let mut request = client.request(method, url);
    for (key, value) in &input.headers {
        if key.trim().is_empty() {
            continue;
        }
        request = request.header(key.trim(), value);
    }
    request = match input.body {
        RequestBody::None => request,
        RequestBody::Raw { content } => request.body(content),
        RequestBody::Multipart { fields } => request.multipart(build_multipart(fields)?),
    };

    let started = Instant::now();
    let response = request.send().await.map_err(describe_error)?;

    let status = response.status();
    let http_version = format!("{:?}", response.version());
    let final_url = response.url().to_string();
    let headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .map(|(k, v)| {
            (
                k.to_string(),
                String::from_utf8_lossy(v.as_bytes()).into_owned(),
            )
        })
        .collect();
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    let (bytes, truncated) = read_body(response).await?;
    let duration_ms = started.elapsed().as_millis();
    let size_bytes = bytes.len();

    let (body, body_base64) = match String::from_utf8(bytes) {
        Ok(text) => (Some(text), None),
        Err(e) => (
            None,
            Some(base64::engine::general_purpose::STANDARD.encode(e.into_bytes())),
        ),
    };

    Ok(HttpResponse {
        status: status.as_u16(),
        status_text: status.canonical_reason().unwrap_or("").to_string(),
        http_version,
        headers,
        body,
        body_base64,
        content_type,
        size_bytes,
        duration_ms,
        truncated,
        final_url,
    })
}

async fn read_body(mut response: reqwest::Response) -> Result<(Vec<u8>, bool), String> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(describe_error)? {
        if bytes.len() + chunk.len() > MAX_BODY_BYTES {
            let room = MAX_BODY_BYTES - bytes.len();
            bytes.extend_from_slice(&chunk[..room]);
            return Ok((bytes, true));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((bytes, false))
}

fn build_multipart(fields: Vec<MultipartField>) -> Result<reqwest::multipart::Form, String> {
    let mut form = reqwest::multipart::Form::new();
    for field in fields {
        if field.kind == "file" {
            let path = std::path::Path::new(&field.value);
            let data = std::fs::read(path)
                .map_err(|e| format!("Cannot read file for '{}': {e}", field.name))?;
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "file".into());
            form = form.part(
                field.name,
                reqwest::multipart::Part::bytes(data).file_name(file_name),
            );
        } else {
            form = form.text(field.name, field.value);
        }
    }
    Ok(form)
}

fn describe_error(error: reqwest::Error) -> String {
    let kind = if error.is_timeout() {
        "Request timed out"
    } else if error.is_connect() {
        "Could not connect"
    } else if error.is_redirect() {
        "Too many redirects"
    } else if error.is_body() || error.is_decode() {
        "Failed to read response"
    } else {
        "Request failed"
    };
    let mut detail = String::new();
    let mut source: Option<&dyn std::error::Error> = std::error::Error::source(&error);
    while let Some(s) = source {
        detail = s.to_string();
        source = s.source();
    }
    if detail.is_empty() {
        format!("{kind}: {error}")
    } else {
        format!("{kind}: {detail}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn serve_once(body: &'static [u8]) -> (String, tokio::task::JoinHandle<String>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let n = socket.read(&mut buf).await.unwrap();
            let request = String::from_utf8_lossy(&buf[..n]).into_owned();
            let head = format!(
                "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: {}\r\nX-Test: yes\r\nConnection: close\r\n\r\n",
                body.len()
            );
            socket.write_all(head.as_bytes()).await.unwrap();
            socket.write_all(body).await.unwrap();
            request
        });
        (format!("http://{addr}"), handle)
    }

    #[tokio::test]
    async fn sends_method_headers_and_body() {
        let (base, server) = serve_once(br#"{"ok":true}"#).await;
        let state = HttpState::default();
        let response = send(
            &state,
            SendRequestInput {
                request_id: "r1".into(),
                method: "post".into(),
                url: format!("{base}/contacts?x=1"),
                headers: vec![("X-Custom".into(), "abc".into())],
                body: RequestBody::Raw {
                    content: "{\"name\":\"a\"}".into(),
                },
                options: SendOptions::default(),
            },
        )
        .await
        .unwrap();

        assert_eq!(response.status, 201);
        assert_eq!(response.body.as_deref(), Some(r#"{"ok":true}"#));
        let raw = server.await.unwrap();
        assert!(raw.starts_with("POST /contacts?x=1 HTTP/1.1"));
    }

    #[test]
    fn detects_pdf_by_content_type_or_magic_header() {
        let b64 = base64::engine::general_purpose::STANDARD.encode(b"%PDF-1.7\nhello");
        let resp = HttpResponse {
            status: 200,
            status_text: "OK".into(),
            http_version: "HTTP/1.1".into(),
            headers: vec![],
            body: None,
            body_base64: Some(b64),
            content_type: Some("application/pdf; charset=binary".into()),
            size_bytes: 14,
            duration_ms: 5,
            truncated: false,
            final_url: "https://example.com/doc.pdf".into(),
        };
        assert!(resp.is_pdf());
        assert_eq!(resp.body_bytes().unwrap(), b"%PDF-1.7\nhello");

        let plain = HttpResponse {
            content_type: Some("application/octet-stream".into()),
            ..resp.clone()
        };
        assert!(plain.is_pdf());

        let json_resp = HttpResponse {
            content_type: Some("application/json".into()),
            body: Some(r#"{"ok":true}"#.into()),
            body_base64: None,
            ..resp
        };
        assert!(!json_resp.is_pdf());
    }

    #[test]
    fn detects_images_by_mime_and_magic_bytes() {
        let png_bytes = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";
        let webp_bytes = b"RIFF\x14\x00\x00\x00WEBPVP8 ";
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);

        let base = HttpResponse {
            status: 200,
            status_text: "OK".into(),
            http_version: "HTTP/1.1".into(),
            headers: vec![],
            body: None,
            body_base64: Some(b64(png_bytes)),
            content_type: Some("image/png".into()),
            size_bytes: png_bytes.len(),
            duration_ms: 4,
            truncated: false,
            final_url: "https://example.com/avatar.png".into(),
        };
        assert_eq!(base.image_kind(), Some(ImageKind::Png));
        assert!(base.is_image());

        // Magic header corrects mis-declared image MIME (e.g. WebP served as image/jpeg).
        let misdeclared = HttpResponse {
            content_type: Some("image/jpeg".into()),
            body_base64: Some(b64(webp_bytes)),
            ..base.clone()
        };
        assert_eq!(misdeclared.image_kind(), Some(ImageKind::Webp));

        // Sniffs application/octet-stream when PNG magic bytes are present.
        let octet_png = HttpResponse {
            content_type: Some("application/octet-stream".into()),
            ..base.clone()
        };
        assert_eq!(octet_png.image_kind(), Some(ImageKind::Png));

        // SVG detected by MIME type.
        let svg_resp = HttpResponse {
            content_type: Some("image/svg+xml; charset=utf-8".into()),
            body: Some("<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>".into()),
            body_base64: None,
            ..base.clone()
        };
        assert_eq!(svg_resp.image_kind(), Some(ImageKind::Svg));

        // Unsupported image/* MIME (e.g. AVIF) is still recognized as ImageKind::Other.
        let avif_resp = HttpResponse {
            content_type: Some("image/avif".into()),
            body_base64: Some(b64(b"\x00\x00\x00\x1cftypavif")),
            ..base.clone()
        };
        assert_eq!(avif_resp.image_kind(), Some(ImageKind::Other));
        assert!(avif_resp.is_image());

        // HTML containing an inline <svg> is NOT misclassified as an image.
        let html_resp = HttpResponse {
            content_type: Some("text/html; charset=utf-8".into()),
            body: Some("<html><body><svg></svg></body></html>".into()),
            body_base64: None,
            ..base
        };
        assert_eq!(html_resp.image_kind(), None);
        assert!(!html_resp.is_image());
    }
}
