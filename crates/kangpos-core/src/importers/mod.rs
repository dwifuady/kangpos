pub mod curl;
pub mod openapi;
pub mod postman;

use std::collections::HashSet;

use serde_json::Value;

use crate::{EnvVariable, RequestSpec, TemplateParam};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportKind {
    PostmanCollection,
    PostmanEnvironment,
    OpenApi,
}

impl ImportKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::PostmanCollection => "Postman Collection",
            Self::PostmanEnvironment => "Postman Environment",
            Self::OpenApi => "OpenAPI / Swagger",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ImportedTemplate {
    pub name: String,
    pub folder: String,
    pub request: RequestSpec,
}

#[derive(Debug, Clone)]
pub struct ImportedEnvironment {
    pub name: String,
    pub variables: Vec<EnvVariable>,
}

#[derive(Debug, Clone)]
pub struct ImportResult {
    pub kind: ImportKind,
    pub name: String,
    pub templates: Vec<ImportedTemplate>,
    pub environments: Vec<ImportedEnvironment>,
    pub warnings: Vec<String>,
}

#[derive(Default)]
pub(crate) struct WarningList {
    seen: HashSet<String>,
    items: Vec<String>,
}

impl WarningList {
    pub fn add(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        if self.seen.insert(msg.clone()) {
            self.items.push(msg);
        }
    }

    pub fn into_vec(self) -> Vec<String> {
        self.items
    }
}

pub(crate) fn add_param(params: &mut Vec<TemplateParam>, param: TemplateParam) {
    if param.name.trim().is_empty() {
        return;
    }
    if !params.iter().any(|p| p.name == param.name) {
        params.push(param);
    }
}

/// Auto-detect and parse a Postman collection, Postman environment, or
/// OpenAPI 3.x / Swagger 2.0 document (JSON or YAML).
pub fn parse_import_text(text: &str) -> Result<ImportResult, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("File is empty".into());
    }
    let doc: Value = serde_json::from_str(trimmed)
        .or_else(|_| serde_yaml_ng::from_str::<Value>(trimmed))
        .map_err(|e| format!("Could not parse file as JSON or YAML: {e}"))?;

    if postman::is_postman_collection(&doc) {
        Ok(postman::import_postman_collection(&doc))
    } else if postman::is_postman_environment(&doc) {
        Ok(postman::import_postman_environment(&doc))
    } else if openapi::is_openapi(&doc) {
        Ok(openapi::import_openapi(&doc))
    } else {
        Err("Unrecognized format. Expected a Postman Collection v2.0/v2.1, Postman Environment, or OpenAPI 3.x / Swagger 2.0 file.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_postman_collection_with_nested_folders_and_path_params() {
        let json = r#"{
            "info": { "name": "Contacts API" },
            "variable": [{ "key": "baseUrl", "value": "https://api.test" }],
            "item": [{
                "name": "Internal",
                "item": [{
                    "name": "Get Contact",
                    "request": {
                        "method": "GET",
                        "url": {
                            "raw": "{{baseUrl}}/contacts/:id?expand=1",
                            "variable": [{ "key": "id", "value": "123" }]
                        },
                        "header": [{ "key": "Accept", "value": "application/json" }]
                    }
                }]
            }]
        }"#;
        let res = parse_import_text(json).unwrap();
        assert_eq!(res.kind, ImportKind::PostmanCollection);
        assert_eq!(res.templates.len(), 1);
        assert_eq!(res.templates[0].folder, "Internal");
        assert_eq!(res.templates[0].request.url, "{{baseUrl}}/contacts/{{id}}");
        assert_eq!(res.templates[0].request.params.len(), 1);
        assert_eq!(res.templates[0].request.params[0].name, "id");
        assert_eq!(res.templates[0].request.params[0].default, "123");
        assert_eq!(res.environments.len(), 1);
    }

    #[test]
    fn imports_openapi_3_yaml() {
        let yaml = r#"
openapi: "3.0.3"
info:
  title: Pet Store
servers:
  - url: https://pets.example.com/v1
paths:
  /pets/{petId}:
    get:
      tags: [Pets]
      summary: Get pet by id
      parameters:
        - name: petId
          in: path
          required: true
          schema:
            type: string
            example: "42"
"#;
        let res = parse_import_text(yaml).unwrap();
        assert_eq!(res.kind, ImportKind::OpenApi);
        assert_eq!(res.templates.len(), 1);
        assert_eq!(res.templates[0].name, "Get pet by id");
        assert_eq!(res.templates[0].folder, "Pets");
        assert_eq!(res.templates[0].request.url, "{{baseUrl}}/pets/{{petId}}");
        assert_eq!(res.environments.len(), 1);
        assert_eq!(
            res.environments[0].variables[0].value,
            "https://pets.example.com/v1"
        );
    }
}
