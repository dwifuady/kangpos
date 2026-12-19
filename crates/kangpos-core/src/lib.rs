pub mod folder_tree;
pub mod http;
pub mod importers;
pub mod request;
pub mod response_tools;
pub mod scripts;
pub mod storage;
pub mod sync;
pub mod variables;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Same 16 curated space colors as Larik SQL Studio so `ArcSpaceTheme` keeps
/// WCAG AAA contrast across every space in both light and dark modes.
pub const SPACE_COLORS: &[(&str, &str)] = &[
    ("Sky Blue", "#82B7F8"),
    ("Indigo", "#6366F1"),
    ("Emerald", "#10B981"),
    ("Amber", "#F59E0B"),
    ("Coral", "#F27B5E"),
    ("Rose", "#F43F5E"),
    ("Sky", "#0EA5E9"),
    ("Violet", "#A855F7"),
    ("Cobalt", "#3B82F6"),
    ("Teal", "#14B8A6"),
    ("Mint", "#34D399"),
    ("Lime", "#84CC16"),
    ("Tangerine", "#FB923C"),
    ("Pink", "#EC4899"),
    ("Lavender", "#C084FC"),
    ("Slate", "#64748B"),
];

pub const DEFAULT_SPACE_COLOR: &str = "#6366F1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    System,
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowMode {
    #[default]
    Windowed,
    Maximized,
    Fullscreen,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowPlacementState {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub mode: WindowMode,
    #[serde(default)]
    pub display_uuid: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    #[default]
    GET,
    POST,
    PUT,
    PATCH,
    DELETE,
    HEAD,
    OPTIONS,
}

impl HttpMethod {
    pub const ALL: [Self; 7] = [
        Self::GET,
        Self::POST,
        Self::PUT,
        Self::PATCH,
        Self::DELETE,
        Self::HEAD,
        Self::OPTIONS,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::GET => "GET",
            Self::POST => "POST",
            Self::PUT => "PUT",
            Self::PATCH => "PATCH",
            Self::DELETE => "DELETE",
            Self::HEAD => "HEAD",
            Self::OPTIONS => "OPTIONS",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::GET => "GET",
            Self::POST => "POST",
            Self::PUT => "PUT",
            Self::PATCH => "PAT",
            Self::DELETE => "DEL",
            Self::HEAD => "HEAD",
            Self::OPTIONS => "OPT",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "GET" => Some(Self::GET),
            "POST" => Some(Self::POST),
            "PUT" => Some(Self::PUT),
            "PATCH" => Some(Self::PATCH),
            "DELETE" => Some(Self::DELETE),
            "HEAD" => Some(Self::HEAD),
            "OPTIONS" => Some(Self::OPTIONS),
            _ => None,
        }
    }
}

impl std::fmt::Display for HttpMethod {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyValue {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl Default for KeyValue {
    fn default() -> Self {
        Self {
            key: String::new(),
            value: String::new(),
            enabled: true,
            description: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BodyFieldKind {
    #[default]
    Text,
    File,
}

impl BodyFieldKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::File => "file",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyField {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub kind: BodyFieldKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl Default for BodyField {
    fn default() -> Self {
        Self {
            key: String::new(),
            value: String::new(),
            enabled: true,
            kind: BodyFieldKind::Text,
            description: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BodyType {
    #[default]
    None,
    Json,
    Text,
    Xml,
    FormUrlencoded,
    Multipart,
}

impl BodyType {
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::Json,
        Self::Text,
        Self::Xml,
        Self::FormUrlencoded,
        Self::Multipart,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Json => "JSON",
            Self::Text => "Text",
            Self::Xml => "XML",
            Self::FormUrlencoded => "Form URL",
            Self::Multipart => "Multipart",
        }
    }

    pub fn content_type(self) -> Option<&'static str> {
        match self {
            Self::Json => Some("application/json"),
            Self::Text => Some("text/plain"),
            Self::Xml => Some("application/xml"),
            Self::FormUrlencoded => Some("application/x-www-form-urlencoded"),
            Self::None | Self::Multipart => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RequestBodySpec {
    #[serde(rename = "type", default)]
    pub body_type: BodyType,
    #[serde(default)]
    pub raw: String,
    #[serde(default)]
    pub fields: Vec<BodyField>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ApiKeyLocation {
    #[default]
    Header,
    Query,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum AuthSpec {
    #[default]
    None,
    Bearer {
        #[serde(default)]
        token: String,
    },
    Basic {
        #[serde(default)]
        username: String,
        #[serde(default)]
        password: String,
    },
    #[serde(rename = "apikey")]
    ApiKey {
        #[serde(default)]
        key: String,
        #[serde(default)]
        value: String,
        #[serde(rename = "in", default)]
        location: ApiKeyLocation,
    },
}

impl AuthSpec {
    pub fn label(&self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Bearer { .. } => "Bearer",
            Self::Basic { .. } => "Basic",
            Self::ApiKey { .. } => "API Key",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InputType {
    #[default]
    Text,
    Number,
    Boolean,
    Radio,
    Select,
    Date,
    Multiline,
    Secret,
}

impl InputType {
    pub const ALL: [Self; 8] = [
        Self::Text,
        Self::Number,
        Self::Boolean,
        Self::Radio,
        Self::Select,
        Self::Date,
        Self::Multiline,
        Self::Secret,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Number => "Number",
            Self::Boolean => "Boolean",
            Self::Radio => "Radio",
            Self::Select => "Dropdown",
            Self::Date => "Date",
            Self::Multiline => "Multiline",
            Self::Secret => "Secret",
        }
    }

    pub fn has_options(self) -> bool {
        matches!(self, Self::Radio | Self::Select)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TemplateParam {
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default)]
    pub default: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub input_type: Option<InputType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<String>>,
}

impl TemplateParam {
    pub fn effective_type(&self) -> InputType {
        self.input_type.unwrap_or(InputType::Text)
    }

    pub fn display_label(&self) -> &str {
        self.label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.name)
    }

    pub fn is_select(&self) -> bool {
        self.input_type == Some(InputType::Select)
    }

    pub fn options_slice(&self) -> &[String] {
        self.options.as_deref().unwrap_or(&[])
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RequestScripts {
    #[serde(default)]
    pub before: String,
    #[serde(default)]
    pub after: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RequestSpec {
    #[serde(default)]
    pub method: HttpMethod,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub query: Vec<KeyValue>,
    #[serde(default)]
    pub headers: Vec<KeyValue>,
    #[serde(default)]
    pub body: RequestBodySpec,
    #[serde(default)]
    pub auth: AuthSpec,
    #[serde(default)]
    pub params: Vec<TemplateParam>,
    #[serde(default)]
    pub scripts: RequestScripts,
}

impl RequestSpec {
    pub fn from_value(value: &serde_json::Value) -> Self {
        serde_json::from_value(value.clone()).unwrap_or_default()
    }

    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_else(|_| serde_json::json!({}))
    }
}

pub type ParamValues = BTreeMap<String, String>;

pub fn param_values_from_value(value: &serde_json::Value) -> ParamValues {
    serde_json::from_value(value.clone()).unwrap_or_default()
}

pub fn param_values_to_value(values: &ParamValues) -> serde_json::Value {
    serde_json::to_value(values).unwrap_or_else(|_| serde_json::json!({}))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvVariable {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<bool>,
}

impl Default for EnvVariable {
    fn default() -> Self {
        Self {
            key: String::new(),
            value: String::new(),
            enabled: true,
            secret: None,
        }
    }
}

impl EnvVariable {
    pub fn is_secret(&self) -> bool {
        self.secret == Some(true)
    }
}

pub fn env_variables_from_value(value: &serde_json::Value) -> Vec<EnvVariable> {
    serde_json::from_value(value.clone()).unwrap_or_default()
}

pub fn env_variables_to_value(vars: &[EnvVariable]) -> serde_json::Value {
    serde_json::to_value(vars).unwrap_or_else(|_| serde_json::json!([]))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredResponse {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<http::HttpResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub sent_at: String,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_report: Option<scripts::ScriptExecutionReport>,
}

impl StoredResponse {
    pub fn from_value(value: &serde_json::Value) -> Option<Self> {
        serde_json::from_value(value.clone()).ok()
    }

    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_else(|_| serde_json::json!({}))
    }
}
