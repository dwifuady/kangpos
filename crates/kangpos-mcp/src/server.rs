use std::sync::Arc;

use kangpos_core::RequestSpec;
use kangpos_core::http::HttpState;
use kangpos_core::storage::DatabaseManager;
use serde_json::{Value, json};
use studio_mcp::{
    BoxFuture, ERR_INVALID_PARAMS, McpHandler, McpServerInfo, handle_jsonrpc_message, run_stdio,
};

use crate::tools::{call_tool, format_template_compact, list_tool_definitions};

const SERVER_INSTRUCTIONS: &str = "KangPos is a template-first API client. \
Spaces contain environments (with secret variables masked as ••••••), template folders, and reusable request templates. \
In templates, {{name}} resolves to a declared template param in request.params first, otherwise an environment variable (or dynamic variable like {{$guid}}). \
Each entry in request.params supports typed form controls (`type`: text | number | boolean | radio | select | date | multiline | secret) along with optional `label`, `placeholder`, `description`, `default`, `required`, and `options` (for radio/select) so you can generate ergonomic mini-forms when authoring templates from codebases. \
Mutating tools keep YAML folder sync updated when a space has a sync_dir, and the KangPos desktop UI refreshes automatically on DB writes.";

pub struct McpServer {
    db: Arc<DatabaseManager>,
    http: Arc<HttpState>,
    read_only: bool,
}

impl McpServer {
    pub fn new(db: Arc<DatabaseManager>, http: Arc<HttpState>, read_only: bool) -> Self {
        Self {
            db,
            http,
            read_only,
        }
    }

    pub async fn run_stdio(self: Arc<Self>) -> std::io::Result<()> {
        run_stdio(self).await
    }

    #[allow(dead_code)]
    pub async fn handle_request(&self, msg: Value) -> Option<Value> {
        handle_jsonrpc_message(self, msg).await
    }
}

impl McpHandler for McpServer {
    fn server_info(&self) -> McpServerInfo {
        McpServerInfo {
            name: "kangpos-mcp".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            instructions: SERVER_INSTRUCTIONS.to_string(),
            supports_resources: true,
        }
    }

    fn list_tools(&self) -> Value {
        json!({ "tools": list_tool_definitions(self.read_only) })
    }

    fn call_tool(&self, name: String, arguments: Value) -> BoxFuture<'_, Result<Value, Value>> {
        let db = Arc::clone(&self.db);
        let http = Arc::clone(&self.http);
        let read_only = self.read_only;
        Box::pin(async move { Ok(call_tool(&db, &http, read_only, &name, arguments).await) })
    }

    fn list_resources(&self) -> Value {
        let mut resources = vec![json!({
            "uri": "kangpos://spaces",
            "name": "Spaces",
            "description": "All KangPos spaces.",
            "mimeType": "application/json"
        })];

        if let Ok(spaces) = self.db.list_spaces() {
            for space in spaces {
                resources.push(json!({
                    "uri": format!("kangpos://space/{}/templates", space.id),
                    "name": format!("{} Templates", space.name),
                    "description": format!("Folders and templates in space '{}'.", space.name),
                    "mimeType": "application/json"
                }));
            }
        }

        json!({ "resources": resources })
    }

    fn list_resource_templates(&self) -> Value {
        json!({
            "resourceTemplates": [
                {
                    "uriTemplate": "kangpos://space/{space_id}/templates",
                    "name": "Space Templates",
                    "description": "Compact list of folders and templates in a KangPos space.",
                    "mimeType": "application/json"
                },
                {
                    "uriTemplate": "kangpos://template/{template_id}",
                    "name": "Template Definition",
                    "description": "Full template record including its parsed RequestSpec.",
                    "mimeType": "application/json"
                }
            ]
        })
    }

    fn read_resource(&self, params: &Value) -> Result<Value, (i64, String)> {
        let uri = match params.get("uri").and_then(Value::as_str) {
            Some(u) if !u.trim().is_empty() => u,
            _ => {
                return Err((
                    ERR_INVALID_PARAMS,
                    "Missing or empty 'params.uri'".to_string(),
                ));
            }
        };

        let payload = if uri == "kangpos://spaces" {
            self.db.list_spaces().map(|spaces| {
                let items: Vec<Value> = spaces
                    .into_iter()
                    .map(|s| {
                        json!({
                            "id": s.id,
                            "name": s.name,
                            "color": s.color,
                            "icon": s.icon,
                            "active_environment_id": s.active_environment_id,
                            "sync_dir": s.sync_dir,
                        })
                    })
                    .collect();
                json!({ "spaces": items })
            })
        } else if let Some(rest) = uri.strip_prefix("kangpos://space/") {
            if let Some(space_id) = rest.strip_suffix("/templates") {
                self.db.get_space(space_id).and_then(|_| {
                    let folders = self.db.list_template_folders(space_id)?;
                    let templates = self.db.list_templates(space_id)?;
                    Ok(json!({
                        "space_id": space_id,
                        "folders": folders.into_iter().map(|f| json!({
                            "id": f.id,
                            "path": f.path,
                            "sort_order": f.sort_order,
                        })).collect::<Vec<_>>(),
                        "templates": templates.into_iter().map(|t| format_template_compact(&t)).collect::<Vec<_>>(),
                    }))
                })
            } else {
                return Err((ERR_INVALID_PARAMS, format!("Unknown resource URI: {uri}")));
            }
        } else if let Some(template_id) = uri.strip_prefix("kangpos://template/") {
            self.db.get_template(template_id).map(|t| {
                json!({
                    "id": t.id,
                    "space_id": t.space_id,
                    "name": t.name,
                    "folder": t.folder,
                    "is_pinned": t.is_pinned,
                    "sort_order": t.sort_order,
                    "request": RequestSpec::from_value(&t.request),
                })
            })
        } else {
            return Err((ERR_INVALID_PARAMS, format!("Unknown resource URI: {uri}")));
        };

        match payload {
            Ok(data) => {
                let text = serde_json::to_string_pretty(&data).unwrap_or_else(|_| data.to_string());
                Ok(json!({
                    "contents": [
                        {
                            "uri": uri,
                            "mimeType": "application/json",
                            "text": text
                        }
                    ]
                }))
            }
            Err(err) => Err((ERR_INVALID_PARAMS, err.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::SECRET_MASK;
    use studio_mcp::ERR_METHOD_NOT_FOUND;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn test_server(read_only: bool) -> (McpServer, Arc<DatabaseManager>) {
        let db = Arc::new(DatabaseManager::in_memory().unwrap());
        let http = Arc::new(HttpState::default());
        let server = McpServer::new(Arc::clone(&db), http, read_only);
        (server, db)
    }

    async fn call_ok(server: &McpServer, name: &str, arguments: Value) -> Value {
        let resp = server
            .handle_request(json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": name,
                    "arguments": arguments
                }
            }))
            .await
            .expect("tool call must return response");
        let result = &resp["result"];
        assert_eq!(
            result["isError"], false,
            "tool {name} returned error: {result}"
        );
        let text = result["content"][0]["text"].as_str().unwrap();
        serde_json::from_str(text).unwrap()
    }

    async fn call_err(server: &McpServer, name: &str, arguments: Value) -> String {
        let resp = server
            .handle_request(json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": name,
                    "arguments": arguments
                }
            }))
            .await
            .expect("tool call must return response");
        let result = &resp["result"];
        assert_eq!(result["isError"], true, "expected error for {name}");
        result["content"][0]["text"].as_str().unwrap().to_string()
    }

    #[tokio::test]
    async fn protocol_lifecycle_and_resources() {
        let (server, _db) = test_server(false);

        let init = server
            .handle_request(json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": { "protocolVersion": "2024-11-05" }
            }))
            .await
            .unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(init["result"]["serverInfo"]["name"], "kangpos-mcp");

        let init_fallback = server
            .handle_request(json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "initialize",
                "params": { "protocolVersion": "1999-01-01" }
            }))
            .await
            .unwrap();
        assert_eq!(init_fallback["result"]["protocolVersion"], "2025-03-26");

        let notif = server
            .handle_request(json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            }))
            .await;
        assert!(notif.is_none());

        let ping = server
            .handle_request(json!({ "jsonrpc": "2.0", "id": 3, "method": "ping" }))
            .await
            .unwrap();
        assert_eq!(ping["result"], json!({}));

        let tools_list = server
            .handle_request(json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/list" }))
            .await
            .unwrap();
        assert_eq!(tools_list["result"]["tools"].as_array().unwrap().len(), 25);

        let space = call_ok(&server, "create_space", json!({ "name": "Demo Space" })).await;
        let space_id = space["id"].as_str().unwrap().to_string();
        let tmpl = call_ok(
            &server,
            "create_template",
            json!({
                "space_id": space_id,
                "name": "Get Health",
                "request": { "method": "GET", "url": "https://example.com/health" }
            }),
        )
        .await;
        let tmpl_id = tmpl["id"].as_str().unwrap().to_string();

        let resources = server
            .handle_request(json!({ "jsonrpc": "2.0", "id": 5, "method": "resources/list" }))
            .await
            .unwrap();
        let res_arr = resources["result"]["resources"].as_array().unwrap();
        assert!(res_arr.iter().any(|r| r["uri"] == "kangpos://spaces"));
        assert!(
            res_arr
                .iter()
                .any(|r| r["uri"] == format!("kangpos://space/{space_id}/templates"))
        );

        let r_templates = server
            .handle_request(json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "resources/templates/list"
            }))
            .await
            .unwrap();
        assert_eq!(
            r_templates["result"]["resourceTemplates"]
                .as_array()
                .unwrap()
                .len(),
            2
        );

        let read_spaces = server
            .handle_request(json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "resources/read",
                "params": { "uri": "kangpos://spaces" }
            }))
            .await
            .unwrap();
        let spaces_text = read_spaces["result"]["contents"][0]["text"]
            .as_str()
            .unwrap();
        assert!(spaces_text.contains("Demo Space"));

        let read_space_templates = server
            .handle_request(json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "resources/read",
                "params": { "uri": format!("kangpos://space/{space_id}/templates") }
            }))
            .await
            .unwrap();
        let st_text = read_space_templates["result"]["contents"][0]["text"]
            .as_str()
            .unwrap();
        assert!(st_text.contains("Get Health"));

        let read_tmpl = server
            .handle_request(json!({
                "jsonrpc": "2.0",
                "id": 9,
                "method": "resources/read",
                "params": { "uri": format!("kangpos://template/{tmpl_id}") }
            }))
            .await
            .unwrap();
        let t_text = read_tmpl["result"]["contents"][0]["text"].as_str().unwrap();
        assert!(t_text.contains("/health"));

        let unknown = server
            .handle_request(json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "does/not/exist"
            }))
            .await
            .unwrap();
        assert_eq!(unknown["error"]["code"], ERR_METHOD_NOT_FOUND);
    }

    #[tokio::test]
    async fn authoring_and_reorganizing_templates_and_folders() {
        let (server, _db) = test_server(false);

        let space = call_ok(
            &server,
            "create_space",
            json!({ "name": "API", "color": "#10B981", "icon": "rocket" }),
        )
        .await;
        let space_id = space["id"].as_str().unwrap();
        assert_eq!(space["icon"], "rocket");

        let folder_a = call_ok(
            &server,
            "create_folder",
            json!({ "space_id": space_id, "path": "Auth" }),
        )
        .await;
        let folder_a_id = folder_a["id"].as_str().unwrap();
        let folder_b = call_ok(
            &server,
            "create_folder",
            json!({ "space_id": space_id, "path": "Users" }),
        )
        .await;
        let folder_b_id = folder_b["id"].as_str().unwrap();

        let t1 = call_ok(
            &server,
            "create_template",
            json!({
                "space_id": space_id,
                "name": "Login",
                "folder": "Auth",
                "is_pinned": true,
                "request": {
                    "method": "POST",
                    "url": "https://api.test/login?debug=1",
                    "params": [
                        {
                            "name": "remember",
                            "label": "Remember session",
                            "type": "boolean",
                            "default": "true",
                            "description": "Keep user signed in"
                        },
                        {
                            "name": "scope",
                            "label": "Scope",
                            "type": "radio",
                            "options": ["read", "write"],
                            "default": "read",
                            "required": true
                        },
                        {
                            "name": "region",
                            "label": "Region",
                            "type": "select",
                            "options": ["us-east-1", "us-west-2", "eu-central-1", "ap-southeast-1", "sa-east-1"],
                            "placeholder": "Pick a region",
                            "description": "Target auth cluster"
                        }
                    ]
                }
            }),
        )
        .await;
        let t1_id = t1["id"].as_str().unwrap();
        assert_eq!(t1["request"]["url"], "https://api.test/login");
        assert_eq!(t1["request"]["query"][0]["key"], "debug");
        assert_eq!(t1["request"]["params"][0]["type"], "boolean");
        assert_eq!(t1["request"]["params"][0]["label"], "Remember session");
        assert_eq!(
            t1["request"]["params"][0]["description"],
            "Keep user signed in"
        );
        assert_eq!(t1["request"]["params"][1]["type"], "radio");
        assert_eq!(t1["request"]["params"][2]["type"], "select");
        assert_eq!(t1["request"]["params"][2]["placeholder"], "Pick a region");

        let t2 = call_ok(
            &server,
            "create_template",
            json!({
                "space_id": space_id,
                "name": "List Users",
                "folder": "Users",
                "request": { "method": "GET", "url": "https://api.test/users" }
            }),
        )
        .await;
        let t2_id = t2["id"].as_str().unwrap();

        let filtered = call_ok(
            &server,
            "list_templates",
            json!({ "space_id": space_id, "pinned_only": true, "method": "POST", "query": "log" }),
        )
        .await;
        assert_eq!(filtered["templates"].as_array().unwrap().len(), 1);
        assert_eq!(filtered["templates"][0]["id"], t1_id);

        let updated = call_ok(
            &server,
            "update_template",
            json!({ "template_id": t2_id, "name": "Fetch Users", "is_pinned": true }),
        )
        .await;
        assert_eq!(updated["name"], "Fetch Users");
        assert_eq!(updated["is_pinned"], true);

        let reorg = call_ok(
            &server,
            "reorganize_templates",
            json!({
                "space_id": space_id,
                "folder_renames": [{ "folder_id": folder_a_id, "new_path": "Authentication" }],
                "template_moves": [
                    { "id": t2_id, "folder": "Authentication" },
                    { "id": t1_id, "folder": "Authentication" }
                ],
                "folder_order": [folder_b_id, folder_a_id]
            }),
        )
        .await;
        assert_eq!(reorg["updated_template_count"], 2);
        assert_eq!(reorg["reordered_folders"], true);

        let listed = call_ok(&server, "list_templates", json!({ "space_id": space_id })).await;
        let folders = listed["folders"].as_array().unwrap();
        assert_eq!(folders[0]["id"], folder_b_id);
        assert_eq!(folders[1]["path"], "Authentication");

        let got_t2 = call_ok(&server, "get_template", json!({ "template_id": t2_id })).await;
        assert_eq!(got_t2["folder"], "Authentication");
        assert_eq!(got_t2["sort_order"], 0);

        call_ok(&server, "delete_template", json!({ "template_id": t1_id })).await;
        call_ok(&server, "delete_template", json!({ "template_id": t2_id })).await;
        let del_folder = call_ok(
            &server,
            "delete_folder",
            json!({ "folder_id": folder_b_id }),
        )
        .await;
        assert_eq!(del_folder["deleted"], true);
    }

    #[tokio::test]
    async fn environment_secret_hygiene_and_curl_export() {
        let (server, db) = test_server(false);

        let space = call_ok(&server, "create_space", json!({ "name": "Secrets" })).await;
        let space_id = space["id"].as_str().unwrap();
        let env = db
            .create_environment(
                space_id,
                "Prod",
                &json!([
                    { "key": "baseUrl", "value": "https://secret.test", "enabled": true },
                    { "key": "apiKey", "value": "super-secret-token-123", "enabled": true, "secret": true }
                ]),
            )
            .unwrap();
        db.update_space(
            space_id,
            kangpos_core::storage::UpdateSpaceInput {
                active_environment_id: Some(Some(env.id.clone())),
                ..Default::default()
            },
        )
        .unwrap();

        let listed_envs = call_ok(
            &server,
            "list_environments",
            json!({ "space_id": space_id }),
        )
        .await;
        assert!(!listed_envs.to_string().contains("super-secret-token-123"));

        let got_env = call_ok(
            &server,
            "get_environment",
            json!({ "environment_id": env.id }),
        )
        .await;
        let vars = got_env["variables"].as_array().unwrap();
        let secret_entry = vars.iter().find(|v| v["key"] == "apiKey").unwrap();
        assert_eq!(secret_entry["value"], SECRET_MASK);

        // Preserve secret when value is omitted or equals SECRET_MASK.
        let up1 = call_ok(
            &server,
            "upsert_environment_vars",
            json!({
                "environment_id": env.id,
                "variables": [
                    { "key": "apiKey", "enabled": true },
                    { "key": "baseUrl", "value": "https://api.secret.test" }
                ]
            }),
        )
        .await;
        assert!(up1.to_string().contains("https://api.secret.test"));
        assert!(!up1.to_string().contains("super-secret-token-123"));

        let up2 = call_ok(
            &server,
            "upsert_environment_vars",
            json!({
                "environment_id": env.id,
                "variables": [
                    { "key": "apiKey", "value": SECRET_MASK, "secret": true }
                ]
            }),
        )
        .await;
        assert!(!up2.to_string().contains("super-secret-token-123"));

        let raw_after = db.get_environment(&env.id).unwrap();
        assert!(
            raw_after
                .variables
                .to_string()
                .contains("super-secret-token-123")
        );

        let tmpl = call_ok(
            &server,
            "create_template",
            json!({
                "space_id": space_id,
                "name": "Secret Call",
                "request": {
                    "method": "GET",
                    "url": "{{baseUrl}}/items",
                    "headers": [{ "key": "Authorization", "value": "Bearer {{apiKey}}", "enabled": true }]
                }
            }),
        )
        .await;
        let exported = call_ok(&server, "export_curl", json!({ "template_id": tmpl["id"] })).await;
        let curl = exported["curl"].as_str().unwrap();
        assert!(curl.contains("https://api.secret.test/items"));
        assert!(curl.contains(SECRET_MASK));
        assert!(!curl.contains("super-secret-token-123"));
    }

    #[tokio::test]
    async fn importers_curl_and_openapi() {
        let (server, _db) = test_server(false);
        let space = call_ok(&server, "create_space", json!({ "name": "Imports" })).await;
        let space_id = space["id"].as_str().unwrap();

        let imported_curl = call_ok(
            &server,
            "import_curl",
            json!({
                "space_id": space_id,
                "curl": "curl -X POST https://example.com/v1/items?active=true -H 'Content-Type: application/json' -d '{\"a\":1}'",
                "folder": "Imported"
            }),
        )
        .await;
        assert_eq!(imported_curl["request"]["method"], "POST");
        assert_eq!(imported_curl["template"]["folder"], "Imported");

        let openapi_yaml = r#"
openapi: "3.0.3"
info:
  title: Orders API
servers:
  - url: https://orders.example.com
paths:
  /orders:
    get:
      tags: [Orders]
      summary: List orders
"#;
        let imported_oa = call_ok(
            &server,
            "import_openapi",
            json!({
                "space_id": space_id,
                "content": openapi_yaml,
                "folder_prefix": "External"
            }),
        )
        .await;
        assert_eq!(imported_oa["kind"], "OpenAPI / Swagger");
        assert_eq!(
            imported_oa["created_templates"].as_array().unwrap().len(),
            1
        );
        assert_eq!(
            imported_oa["created_templates"][0]["folder"],
            "External / Orders"
        );
        assert_eq!(
            imported_oa["created_environments"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn execution_runs_scripts_redacts_secrets_truncates_and_logs_history() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured_header = Arc::new(tokio::sync::Mutex::new(String::new()));
        let captured_clone = Arc::clone(&captured_header);

        let mock = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                *captured_clone.lock().await = req;

                let payload = "X".repeat(2048);
                let body = format!(r#"{{"ok":true,"pad":"{payload}"}}"#);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                socket.write_all(resp.as_bytes()).await.unwrap();
            }
        });

        let (server, db) = test_server(false);
        let space = call_ok(&server, "create_space", json!({ "name": "Exec" })).await;
        let space_id = space["id"].as_str().unwrap();
        let env = db
            .create_environment(
                space_id,
                "Local",
                &json!([
                    { "key": "baseUrl", "value": format!("http://{addr}"), "enabled": true },
                    { "key": "apiToken", "value": "top-secret-xyz-999", "enabled": true, "secret": true }
                ]),
            )
            .unwrap();
        db.update_space(
            space_id,
            kangpos_core::storage::UpdateSpaceInput {
                active_environment_id: Some(Some(env.id.clone())),
                ..Default::default()
            },
        )
        .unwrap();

        let tmpl = call_ok(
            &server,
            "create_template",
            json!({
                "space_id": space_id,
                "name": "Echo Secret",
                "request": {
                    "method": "GET",
                    "url": "{{baseUrl}}/echo/{{id}}?token={{apiToken}}",
                    "headers": [
                        { "key": "X-Api-Token", "value": "{{apiToken}}", "enabled": true }
                    ],
                    "params": [
                        { "name": "id", "default": "1", "required": true }
                    ],
                    "scripts": {
                        "before": "console.log('using ' + pm.environment.get('apiToken'));",
                        "after": "pm.test('status 200', function () { if (pm.response.code !== 200) throw new Error('bad'); }); pm.environment.set('lastStatus', String(pm.response.code));"
                    }
                }
            }),
        )
        .await;

        let run = call_ok(
            &server,
            "run_template",
            json!({
                "template_id": tmpl["id"],
                "param_values": { "id": "42" },
                "max_body_bytes": 1024
            }),
        )
        .await;

        let wire = captured_header.lock().await.clone();
        assert!(wire.contains("GET /echo/42?token=top-secret-xyz-999"));
        assert!(
            wire.to_ascii_lowercase()
                .contains("x-api-token: top-secret-xyz-999")
        );

        assert_eq!(run["status"], 200);
        assert_eq!(run["body_truncated"], true);
        assert!(run["body"].as_str().unwrap().len() <= 1024);
        assert!(
            !run["resolved_url"]
                .as_str()
                .unwrap()
                .contains("top-secret-xyz-999")
        );
        assert!(run["resolved_url"].as_str().unwrap().contains(SECRET_MASK));
        assert!(
            !run["scripts"]["logs"]
                .to_string()
                .contains("top-secret-xyz-999")
        );
        assert_eq!(run["scripts"]["tests"][0]["passed"], true);

        // Verify after-script mutation persisted to env.
        let env_after = db.get_environment(&env.id).unwrap();
        assert!(env_after.variables.to_string().contains("lastStatus"));

        // Ad-hoc send_request.
        let send = call_ok(
            &server,
            "send_request",
            json!({
                "space_id": space_id,
                "request": {
                    "method": "GET",
                    "url": format!("http://{addr}/adhoc")
                }
            }),
        )
        .await;
        assert_eq!(send["status"], 200);

        let history = call_ok(&server, "list_history", json!({ "space_id": space_id })).await;
        assert_eq!(history["history"].as_array().unwrap().len(), 2);

        mock.await.unwrap();
    }

    #[tokio::test]
    async fn read_only_mode_hides_and_rejects_mutating_and_exec_tools() {
        let (server, _db) = test_server(true);

        let list = server
            .handle_request(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
            .await
            .unwrap();
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(names.len(), 8);
        assert!(names.contains(&"list_spaces"));
        assert!(names.contains(&"export_postman"));
        assert!(!names.contains(&"create_environment"));
        assert!(!names.contains(&"create_template"));
        assert!(!names.contains(&"send_request"));

        let err1 = call_err(
            &server,
            "create_template",
            json!({ "space_id": "s", "name": "t", "request": {} }),
        )
        .await;
        assert!(err1.to_ascii_lowercase().contains("read-only"));

        let err2 = call_err(
            &server,
            "send_request",
            json!({ "space_id": "s", "request": {} }),
        )
        .await;
        assert!(err2.to_ascii_lowercase().contains("read-only"));
    }

    #[tokio::test]
    async fn environment_lifecycle_and_postman_export_tools() {
        let (server, _db) = test_server(false);
        let space = call_ok(&server, "create_space", json!({ "name": "Checkout API" })).await;
        let space_id = space["id"].as_str().unwrap();

        let created = call_ok(
            &server,
            "create_environment",
            json!({
                "space_id": space_id,
                "name": "Staging",
                "set_active": true,
                "variables": [
                    { "key": "baseUrl", "value": "https://staging.example.com" },
                    { "key": "token", "value": "secret-abc-999", "secret": true }
                ]
            }),
        )
        .await;
        let env_id = created["id"].as_str().unwrap().to_string();
        assert_eq!(created["name"], "Staging");
        assert_eq!(created["is_active"], true);
        assert!(!created.to_string().contains("secret-abc-999"));
        assert!(created.to_string().contains(SECRET_MASK));

        let renamed = call_ok(
            &server,
            "update_environment",
            json!({ "environment_id": env_id, "name": "Staging EU" }),
        )
        .await;
        assert_eq!(renamed["name"], "Staging EU");
        assert_eq!(renamed["is_active"], true);

        let cleared = call_ok(
            &server,
            "set_active_environment",
            json!({ "space_id": space_id, "environment_id": null }),
        )
        .await;
        assert!(cleared["active_environment_id"].is_null());

        let reactivated = call_ok(
            &server,
            "set_active_environment",
            json!({ "space_id": space_id, "environment_id": env_id }),
        )
        .await;
        assert_eq!(reactivated["active_environment_id"], env_id);

        call_ok(
            &server,
            "create_template",
            json!({
                "space_id": space_id,
                "name": "Create Order",
                "folder": "Orders",
                "request": {
                    "method": "POST",
                    "url": "{{baseUrl}}/orders"
                }
            }),
        )
        .await;

        let exported_col = call_ok(
            &server,
            "export_postman",
            json!({
                "space_id": space_id,
                "kind": "collection",
                "include_collection_variables": true
            }),
        )
        .await;
        assert_eq!(exported_col["kind"], "collection");
        assert_eq!(exported_col["template_count"], 1);
        assert!(!exported_col.to_string().contains("secret-abc-999"));
        assert_eq!(exported_col["postman"]["info"]["name"], "Checkout API");

        let exported_env = call_ok(
            &server,
            "export_postman",
            json!({
                "space_id": space_id,
                "kind": "environment"
            }),
        )
        .await;
        assert_eq!(exported_env["kind"], "environment");
        assert_eq!(exported_env["postman"]["name"], "Staging EU");
        assert!(!exported_env.to_string().contains("secret-abc-999"));

        let deleted = call_ok(
            &server,
            "delete_environment",
            json!({ "environment_id": env_id }),
        )
        .await;
        assert_eq!(deleted["deleted"], true);

        let envs_after = call_ok(
            &server,
            "list_environments",
            json!({ "space_id": space_id }),
        )
        .await;
        assert!(envs_after["environments"].as_array().unwrap().is_empty());
    }
}
