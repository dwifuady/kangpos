// Pure-Rust Postman-compatible JavaScript execution engine (`pm` API) powered by boa_engine.
//
// Supports before-request and after-response scripts with loop iteration and recursion
// limits so runaway scripts cannot hang the desktop app.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use boa_engine::builtins::promise::PromiseState;
use boa_engine::object::builtins::JsPromise;
use boa_engine::{Context, JsString, JsValue, NativeFunction, Source, js_string};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::http::{self, HttpResponse, HttpState, RequestBody, SendOptions, SendRequestInput};
use crate::request::{format_url_with_query, normalize_url_query};
use crate::variables::param_value;
use crate::{BodyType, EnvVariable, HttpMethod, KeyValue, ParamValues, RequestSpec, TemplateParam};

const SCRIPT_LOOP_LIMIT: u64 = 100_000;
const SCRIPT_RECURSION_LIMIT: usize = 128;
const MAX_SCRIPT_SUBREQUESTS: usize = 20;

#[derive(Clone, Default)]
pub struct ScriptExecOptions {
    pub env_name: Option<String>,
    pub request_name: Option<String>,
    pub send_options: SendOptions,
    pub http_state: Option<Arc<HttpState>>,
    pub request_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptTestResult {
    pub name: String,
    pub passed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptLogEntry {
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptExecutionReport {
    #[serde(default)]
    pub tests: Vec<ScriptTestResult>,
    #[serde(default)]
    pub logs: Vec<ScriptLogEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_error: Option<String>,
}

impl ScriptExecutionReport {
    pub fn is_empty(&self) -> bool {
        self.tests.is_empty()
            && self.logs.is_empty()
            && self.before_error.is_none()
            && self.after_error.is_none()
    }

    pub fn passed_count(&self) -> usize {
        self.tests.iter().filter(|t| t.passed).count()
    }

    pub fn failed_count(&self) -> usize {
        self.tests.iter().filter(|t| !t.passed).count()
    }

    pub fn has_failures(&self) -> bool {
        self.failed_count() > 0 || self.before_error.is_some() || self.after_error.is_some()
    }

    pub fn merge_after(&mut self, after: Self) {
        self.tests.extend(after.tests);
        self.logs.extend(after.logs);
        if after.after_error.is_some() {
            self.after_error = after.after_error;
        }
    }
}

#[derive(Debug, Clone)]
pub struct BeforeScriptOutcome {
    pub request: RequestSpec,
    pub local_vars: BTreeMap<String, String>,
    pub env_mutations: BTreeMap<String, Option<String>>,
    pub report: ScriptExecutionReport,
}

#[derive(Debug, Clone)]
pub struct AfterScriptOutcome {
    pub env_mutations: BTreeMap<String, Option<String>>,
    pub report: ScriptExecutionReport,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsOutput {
    #[serde(default)]
    logs: Vec<ScriptLogEntry>,
    #[serde(default)]
    tests: Vec<ScriptTestResult>,
    #[serde(default)]
    env_mutations: BTreeMap<String, Option<String>>,
    #[serde(default)]
    locals: BTreeMap<String, String>,
    #[serde(default)]
    request: Option<JsRequestSnapshot>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsHeaderEntry {
    key: String,
    value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsRequestBody {
    raw: String,
    #[serde(default)]
    mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsRequestSnapshot {
    method: String,
    url: String,
    headers: Vec<JsHeaderEntry>,
    body: JsRequestBody,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsSendRequestInput {
    url: String,
    #[serde(default = "default_get_method")]
    method: String,
    #[serde(default)]
    headers: Vec<(String, String)>,
    #[serde(default)]
    body: RequestBody,
}

fn default_get_method() -> String {
    "GET".to_string()
}

struct SubrequestRunner {
    send_options: SendOptions,
    http_state: Option<Arc<HttpState>>,
    request_id: Option<String>,
    count: AtomicUsize,
}

impl SubrequestRunner {
    fn execute(&self, raw_json: &str) -> String {
        let seen = self.count.fetch_add(1, Ordering::Relaxed);
        if seen >= MAX_SCRIPT_SUBREQUESTS {
            return json!({
                "error": format!("pm.sendRequest limit exceeded (max {MAX_SCRIPT_SUBREQUESTS} requests per script)")
            })
            .to_string();
        }

        let parsed: JsSendRequestInput = match serde_json::from_str(raw_json) {
            Ok(v) => v,
            Err(e) => {
                return json!({ "error": format!("Invalid pm.sendRequest arguments: {e}") })
                    .to_string();
            }
        };

        if parsed.url.trim().is_empty() {
            return json!({ "error": "pm.sendRequest requires a non-empty url" }).to_string();
        }

        let req_id = self
            .request_id
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let send_input = SendRequestInput {
            request_id: req_id,
            method: parsed.method,
            url: parsed.url,
            headers: parsed.headers,
            body: parsed.body,
            options: self.send_options,
        };
        let http_state = self
            .http_state
            .clone()
            .unwrap_or_else(|| Arc::new(HttpState::default()));

        let result = run_http_sync(http_state, send_input);
        match result {
            Ok(resp) => {
                let headers: Vec<JsHeaderEntry> = resp
                    .headers
                    .into_iter()
                    .map(|(key, value)| JsHeaderEntry { key, value })
                    .collect();
                json!({
                    "response": {
                        "code": resp.status,
                        "status": resp.status_text,
                        "responseTime": resp.duration_ms as u64,
                        "responseSize": resp.size_bytes,
                        "headers": headers,
                        "body": resp.body,
                    }
                })
                .to_string()
            }
            Err(err) => json!({ "error": err }).to_string(),
        }
    }
}

fn run_http_sync(
    http_state: Arc<HttpState>,
    send_input: SendRequestInput,
) -> Result<HttpResponse, String> {
    if let Ok(handle) = tokio::runtime::Handle::try_current()
        && handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread
    {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        handle.spawn(async move {
            let res = http::send(&http_state, send_input).await;
            let _ = tx.send(res);
        });
        return rx
            .recv()
            .unwrap_or_else(|_| Err("HTTP subrequest worker dropped".into()));
    }

    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("Failed to initialize HTTP runtime: {e}"))?;
        rt.block_on(http::send(&http_state, send_input))
    })
    .join()
    .unwrap_or_else(|_| Err("HTTP subrequest thread panicked".into()))
}

const PM_BOOTSTRAP: &str = r##"
(function () {
    var __input = JSON.parse(__kp_input_json);
    var __env = Object.assign({}, __input.env || {});
    var __params = Object.assign({}, __input.params || {});
    var __locals = Object.assign({}, __input.locals || {});
    var __envMutations = {};
    var __logs = [];
    var __tests = [];
    var __legacyTests = {};
    var __asyncError = null;

    if (typeof globalThis.btoa !== "function") {
        var __b64Chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        globalThis.btoa = function (input) {
            var str = String(input == null ? "" : input);
            var out = "";
            for (var i = 0; i < str.length; i += 3) {
                var c1 = str.charCodeAt(i);
                var c2 = i + 1 < str.length ? str.charCodeAt(i + 1) : NaN;
                var c3 = i + 2 < str.length ? str.charCodeAt(i + 2) : NaN;
                if (c1 > 255 || (!isNaN(c2) && c2 > 255) || (!isNaN(c3) && c3 > 255)) {
                    throw new Error("btoa: string contains characters outside Latin1 range");
                }
                var b1 = c1 >> 2;
                var b2 = ((c1 & 3) << 4) | (isNaN(c2) ? 0 : (c2 >> 4));
                var b3 = isNaN(c2) ? 64 : (((c2 & 15) << 2) | (isNaN(c3) ? 0 : (c3 >> 6)));
                var b4 = isNaN(c3) ? 64 : (c3 & 63);
                out += __b64Chars.charAt(b1) + __b64Chars.charAt(b2)
                    + (b3 === 64 ? "=" : __b64Chars.charAt(b3))
                    + (b4 === 64 ? "=" : __b64Chars.charAt(b4));
            }
            return out;
        };
    }

    if (typeof globalThis.atob !== "function") {
        var __b64Lookup = {};
        var __b64Alpha = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        for (var __bi = 0; __bi < __b64Alpha.length; __bi++) {
            __b64Lookup[__b64Alpha.charAt(__bi)] = __bi;
        }
        globalThis.atob = function (input) {
            var str = String(input == null ? "" : input).replace(/[\t\n\f\r ]+/g, "");
            if (str.length % 4 === 1) throw new Error("atob: invalid base64 string");
            str = str.replace(/=+$/, "");
            var out = "";
            var bc = 0, bs = 0;
            for (var i = 0; i < str.length; i++) {
                var idx = __b64Lookup[str.charAt(i)];
                if (idx === undefined) throw new Error("atob: invalid character in base64 string");
                bs = bc % 4 ? bs * 64 + idx : idx;
                if (bc++ % 4) {
                    out += String.fromCharCode(255 & (bs >> ((-2 * bc) & 6)));
                }
            }
            return out;
        };
    }

    function __formatError(err) {
        if (err instanceof Error) {
            return err.name && err.message ? err.name + ": " + err.message : (err.message || String(err));
        }
        return __stringify(err);
    }

    function __stringify(val) {
        if (val === undefined) return "undefined";
        if (val === null) return "null";
        if (typeof val === "string") return val;
        if (typeof val === "number" || typeof val === "boolean") return String(val);
        if (val instanceof Error) return val.message || String(val);
        try {
            return JSON.stringify(val);
        } catch (_e) {
            try { return String(val); } catch (_e2) { return "[object]"; }
        }
    }

    function __pushLog(level, args) {
        var parts = [];
        for (var i = 0; i < args.length; i++) {
            parts.push(__stringify(args[i]));
        }
        __logs.push({ level: level, message: parts.join(" ") });
    }

    globalThis.console = {
        log: function () { __pushLog("log", arguments); },
        info: function () { __pushLog("info", arguments); },
        warn: function () { __pushLog("warn", arguments); },
        error: function () { __pushLog("error", arguments); }
    };

    function __replaceIn(template, lookupFn) {
        return String(template == null ? "" : template).replace(/\{\{\s*([^}]+?)\s*\}\}/g, function (match, name) {
            var val = lookupFn(name);
            return val === undefined ? match : String(val);
        });
    }

    function __envGet(key) {
        return Object.prototype.hasOwnProperty.call(__env, key) ? __env[key] : undefined;
    }

    function __envSet(key, value) {
        var k = String(key);
        var v = value === undefined || value === null ? "" : String(value);
        __env[k] = v;
        __envMutations[k] = v;
    }

    function __envUnset(key) {
        var k = String(key);
        delete __env[k];
        __envMutations[k] = null;
    }

    function __envHas(key) {
        return Object.prototype.hasOwnProperty.call(__env, String(key));
    }

    function __makeEnvStore(name) {
        var store = {
            get: __envGet,
            set: __envSet,
            unset: __envUnset,
            has: __envHas,
            toObject: function () { return Object.assign({}, __env); },
            replaceIn: function (tpl) { return __replaceIn(tpl, __envGet); }
        };
        if (name !== undefined) {
            store.name = name;
        }
        return store;
    }

    var __envStore = __makeEnvStore(__input.envName != null ? String(__input.envName) : undefined);
    var __collectionVarsStore = __makeEnvStore(undefined);
    var __globalsStore = __makeEnvStore(undefined);

    function __varGet(key) {
        var k = String(key);
        if (Object.prototype.hasOwnProperty.call(__locals, k)) return __locals[k];
        if (Object.prototype.hasOwnProperty.call(__params, k)) return __params[k];
        if (Object.prototype.hasOwnProperty.call(__env, k)) return __env[k];
        return undefined;
    }

    var __variablesStore = {
        get: __varGet,
        set: function (key, value) {
            var k = String(key);
            __locals[k] = value === undefined || value === null ? "" : String(value);
        },
        unset: function (key) {
            delete __locals[String(key)];
        },
        has: function (key) {
            return __varGet(key) !== undefined;
        },
        toObject: function () {
            return Object.assign({}, __env, __params, __locals);
        },
        replaceIn: function (tpl) {
            return __replaceIn(tpl, __varGet);
        }
    };

    function __makePropertyList(list, caseInsensitive, stringSep) {
        var entries = (list || []).map(function (h) {
            return { key: String(h.key || ""), value: String(h.value == null ? "" : h.value) };
        });

        function normKey(k) {
            var s = String(k || "");
            return caseInsensitive ? s.toLowerCase() : s;
        }

        function findIndex(name) {
            var target = normKey(name);
            for (var i = 0; i < entries.length; i++) {
                if (normKey(entries[i].key) === target) return i;
            }
            return -1;
        }

        function parseItem(item) {
            if (typeof item === "string" && stringSep) {
                var idx = item.indexOf(stringSep);
                if (idx > 0) {
                    var k = item.slice(0, idx).trim();
                    var v = item.slice(idx + stringSep.length);
                    if (stringSep === ":") v = v.trim();
                    return { key: k, value: v };
                }
                return null;
            }
            if (item && typeof item === "object" && item.key != null) {
                if (item.disabled) return null;
                return { key: String(item.key), value: String(item.value == null ? "" : item.value) };
            }
            return null;
        }

        var listApi = {
            get: function (name) {
                var idx = findIndex(name);
                return idx >= 0 ? entries[idx].value : undefined;
            },
            has: function (name) {
                return findIndex(name) >= 0;
            },
            add: function (item) {
                var parsed = parseItem(item);
                if (parsed) entries.push(parsed);
            },
            upsert: function (item) {
                var parsed = parseItem(item);
                if (!parsed) return;
                var idx = findIndex(parsed.key);
                if (idx >= 0) {
                    entries[idx].value = parsed.value;
                } else {
                    entries.push(parsed);
                }
            },
            remove: function (nameOrPred) {
                if (typeof nameOrPred === "function") {
                    entries = entries.filter(function (h, i) { return !nameOrPred(h, i); });
                } else {
                    var target = normKey(nameOrPred);
                    entries = entries.filter(function (h) { return normKey(h.key) !== target; });
                }
            },
            all: function () {
                return entries.map(function (h) { return { key: h.key, value: h.value }; });
            },
            each: function (fn) {
                for (var i = 0; i < entries.length; i++) {
                    fn(entries[i], i);
                }
            },
            map: function (fn) {
                return entries.map(fn);
            },
            filter: function (fn) {
                return entries.filter(fn);
            },
            count: function () {
                return entries.length;
            },
            clear: function () {
                entries = [];
            },
            idx: function (i) {
                return entries[i];
            },
            toObject: function () {
                var obj = {};
                for (var i = 0; i < entries.length; i++) {
                    obj[entries[i].key] = entries[i].value;
                }
                return obj;
            },
            __snapshot: function () {
                return entries.map(function (h) { return { key: h.key, value: h.value }; });
            }
        };
        Object.defineProperty(listApi, "members", {
            get: function () { return entries; },
            enumerable: true
        });
        return listApi;
    }

    function __makeHeaders(list) {
        return __makePropertyList(list, true, ":");
    }

    function __splitHost(hostStr) {
        if (!hostStr) return [];
        var parts = [];
        var cur = "";
        var inBraces = 0;
        var inBrackets = 0;
        for (var i = 0; i < hostStr.length; i++) {
            var ch = hostStr[i];
            if (ch === "{" && hostStr[i + 1] === "{") { inBraces++; cur += "{{"; i++; continue; }
            if (ch === "}" && hostStr[i + 1] === "}" && inBraces > 0) { inBraces--; cur += "}}"; i++; continue; }
            if (ch === "[") { inBrackets++; cur += ch; continue; }
            if (ch === "]" && inBrackets > 0) { inBrackets--; cur += ch; continue; }
            if (ch === "." && inBraces === 0 && inBrackets === 0) {
                parts.push(cur);
                cur = "";
            } else {
                cur += ch;
            }
        }
        parts.push(cur);
        return parts;
    }

    function __parseQueryString(qs) {
        if (!qs) return [];
        var out = [];
        var parts = qs.split("&");
        for (var i = 0; i < parts.length; i++) {
            var seg = parts[i];
            if (!seg) continue;
            var eq = seg.indexOf("=");
            if (eq >= 0) {
                out.push({ key: seg.slice(0, eq), value: seg.slice(eq + 1) });
            } else {
                out.push({ key: seg, value: "" });
            }
        }
        return out;
    }

    function __makeUrl(rawUrl) {
        var queryList = __makePropertyList([], false, "=");
        var varsList = __makePropertyList([], false, "=");
        var urlObj = {
            protocol: undefined,
            auth: undefined,
            host: [],
            port: undefined,
            path: [],
            query: queryList,
            hash: undefined,
            variables: varsList
        };

        function parseInto(input) {
            var s = input == null ? "" : String(input);
            urlObj.protocol = undefined;
            urlObj.auth = undefined;
            urlObj.host = [];
            urlObj.port = undefined;
            urlObj.path = [];
            urlObj.hash = undefined;
            queryList.clear();

            if (!s) return;

            var hashIdx = s.indexOf("#");
            var beforeHash = s;
            if (hashIdx >= 0) {
                urlObj.hash = s.slice(hashIdx + 1);
                beforeHash = s.slice(0, hashIdx);
            }

            var qIdx = beforeHash.indexOf("?");
            var basePart = beforeHash;
            if (qIdx >= 0) {
                var qs = beforeHash.slice(qIdx + 1);
                basePart = beforeHash.slice(0, qIdx);
                var qItems = __parseQueryString(qs);
                for (var qi = 0; qi < qItems.length; qi++) {
                    queryList.add(qItems[qi]);
                }
            }

            if (!basePart) return;

            var schemeMatch = /^([a-zA-Z][a-zA-Z0-9+.-]*):\/\/(.*)$/.exec(basePart);
            var rest;
            if (schemeMatch) {
                urlObj.protocol = schemeMatch[1];
                rest = schemeMatch[2];
            } else if (basePart.charAt(0) === "/") {
                urlObj.path = basePart.slice(1).split("/");
                return;
            } else {
                rest = basePart;
            }

            var slashIdx = rest.indexOf("/");
            var authority = slashIdx >= 0 ? rest.slice(0, slashIdx) : rest;
            if (slashIdx >= 0) {
                urlObj.path = rest.slice(slashIdx + 1).split("/");
            }

            var hostPort = authority;
            var atIdx = authority.lastIndexOf("@");
            if (atIdx >= 0) {
                var authStr = authority.slice(0, atIdx);
                hostPort = authority.slice(atIdx + 1);
                var colonAuth = authStr.indexOf(":");
                if (colonAuth >= 0) {
                    urlObj.auth = { user: authStr.slice(0, colonAuth), password: authStr.slice(colonAuth + 1) };
                } else {
                    urlObj.auth = { user: authStr, password: "" };
                }
            }

            var hostStr = hostPort;
            if (hostPort.charAt(0) === "[") {
                var closeBr = hostPort.indexOf("]");
                if (closeBr >= 0 && hostPort.charAt(closeBr + 1) === ":") {
                    hostStr = hostPort.slice(0, closeBr + 1);
                    urlObj.port = hostPort.slice(closeBr + 2);
                }
            } else {
                var portMatch = /^(.*):(\d+|\{\{[^}]+\}\})$/.exec(hostPort);
                if (portMatch) {
                    hostStr = portMatch[1];
                    urlObj.port = portMatch[2];
                }
            }

            urlObj.host = __splitHost(hostStr);
        }

        urlObj.getHost = function () {
            if (Array.isArray(urlObj.host)) return urlObj.host.join(".");
            return urlObj.host == null ? "" : String(urlObj.host);
        };

        urlObj.getPath = function () {
            if (Array.isArray(urlObj.path) && urlObj.path.length > 0) {
                return "/" + urlObj.path.join("/");
            }
            if (typeof urlObj.path === "string" && urlObj.path.length > 0) {
                return urlObj.path.charAt(0) === "/" ? urlObj.path : "/" + urlObj.path;
            }
            if (urlObj.getHost() || urlObj.protocol) {
                return "/";
            }
            return "";
        };

        urlObj.getQueryString = function () {
            var all = queryList.all();
            if (!all.length) return "";
            return all.map(function (q) {
                return q.key + "=" + q.value;
            }).join("&");
        };

        urlObj.getPathWithQuery = function () {
            var p = urlObj.getPath();
            var qs = urlObj.getQueryString();
            return qs ? p + "?" + qs : p;
        };

        urlObj.getRemote = function (forcePort) {
            var h = urlObj.getHost();
            var p = urlObj.port;
            if (!p && forcePort) {
                p = urlObj.protocol === "https" ? "443" : (urlObj.protocol === "http" ? "80" : undefined);
            }
            return p ? h + ":" + p : h;
        };

        urlObj.toString = function () {
            var out = "";
            if (urlObj.protocol) out += urlObj.protocol + "://";
            if (urlObj.auth && (urlObj.auth.user || urlObj.auth.password)) {
                out += String(urlObj.auth.user || "");
                if (urlObj.auth.password) out += ":" + String(urlObj.auth.password);
                out += "@";
            }
            var host = urlObj.getHost();
            if (host) out += host;
            if (urlObj.port !== undefined && urlObj.port !== null && String(urlObj.port) !== "") {
                out += ":" + String(urlObj.port);
            }
            if (Array.isArray(urlObj.path) && urlObj.path.length > 0) {
                out += "/" + urlObj.path.join("/");
            } else if (typeof urlObj.path === "string" && urlObj.path.length > 0) {
                out += urlObj.path.charAt(0) === "/" ? urlObj.path : "/" + urlObj.path;
            }
            var qs = urlObj.getQueryString();
            if (qs) out += "?" + qs;
            if (urlObj.hash !== undefined && urlObj.hash !== null) {
                out += "#" + String(urlObj.hash);
            }
            return out;
        };

        urlObj.getRaw = urlObj.toString;
        urlObj.valueOf = urlObj.toString;
        urlObj.toJSON = urlObj.toString;

        urlObj.update = function (next) {
            if (next && typeof next === "object" && typeof next.toString === "function") {
                parseInto(next.toString());
            } else {
                parseInto(next);
            }
        };

        urlObj.addQueryParams = function (params) {
            if (typeof params === "string") {
                var items = __parseQueryString(params.replace(/^\?/, ""));
                for (var i = 0; i < items.length; i++) queryList.add(items[i]);
            } else if (Array.isArray(params)) {
                for (var j = 0; j < params.length; j++) queryList.add(params[j]);
            } else if (params && typeof params === "object") {
                if (params.key != null) {
                    queryList.add(params);
                } else {
                    var keys = Object.keys(params);
                    for (var k = 0; k < keys.length; k++) {
                        queryList.add({ key: keys[k], value: params[keys[k]] });
                    }
                }
            }
        };

        urlObj.removeQueryParams = function (params) {
            if (typeof params === "string") {
                queryList.remove(params);
            } else if (Array.isArray(params)) {
                for (var i = 0; i < params.length; i++) {
                    var item = params[i];
                    queryList.remove(typeof item === "string" ? item : (item && item.key));
                }
            }
        };

        Object.defineProperty(urlObj, "raw", {
            get: function () { return urlObj.toString(); },
            set: function (v) { urlObj.update(v); },
            enumerable: true
        });

        ["includes", "startsWith", "endsWith", "indexOf", "lastIndexOf", "replace", "match", "split", "slice", "trim"].forEach(function (fnName) {
            urlObj[fnName] = function () {
                var str = urlObj.toString();
                return String.prototype[fnName].apply(str, arguments);
            };
        });

        parseInto(rawUrl);
        return urlObj;
    }

    var __reqInput = __input.request || { method: "GET", url: "", headers: [], body: { raw: "", mode: "none" } };
    var __reqHeaders = __makeHeaders(__reqInput.headers);
    var __reqUrl = __makeUrl(String(__reqInput.url || ""));
    var __reqBody = {
        mode: String((__reqInput.body && __reqInput.body.mode) || "raw"),
        raw: String((__reqInput.body && __reqInput.body.raw) || ""),
        toString: function () { return String(this.raw == null ? "" : this.raw); },
        update: function (next) {
            if (typeof next === "string") {
                this.raw = next;
            } else if (next && typeof next === "object" && next.raw !== undefined) {
                this.raw = String(next.raw == null ? "" : next.raw);
                if (next.mode) this.mode = String(next.mode);
            }
        }
    };
    var __request = {
        method: String(__reqInput.method || "GET"),
        headers: __reqHeaders,
        body: __reqBody,
        addHeader: function (header) { __reqHeaders.add(header); },
        removeHeader: function (name) { __reqHeaders.remove(name); }
    };
    Object.defineProperty(__request, "url", {
        get: function () { return __reqUrl; },
        set: function (v) { __reqUrl.update(v); },
        enumerable: true
    });

    function __deepEqual(a, b) {
        if (a === b) return true;
        if (typeof a === "number" && typeof b === "number" && isNaN(a) && isNaN(b)) return true;
        if (a === null || b === null || typeof a !== "object" || typeof b !== "object") return false;
        if (Array.isArray(a) !== Array.isArray(b)) return false;
        if (Array.isArray(a)) {
            if (a.length !== b.length) return false;
            for (var i = 0; i < a.length; i++) {
                if (!__deepEqual(a[i], b[i])) return false;
            }
            return true;
        }
        var ka = Object.keys(a);
        var kb = Object.keys(b);
        if (ka.length !== kb.length) return false;
        for (var j = 0; j < ka.length; j++) {
            var k = ka[j];
            if (!Object.prototype.hasOwnProperty.call(b, k)) return false;
            if (!__deepEqual(a[k], b[k])) return false;
        }
        return true;
    }

    function __typeOf(val) {
        if (val === null) return "null";
        if (val === undefined) return "undefined";
        if (Array.isArray(val)) return "array";
        return typeof val;
    }

    function __expect(actual) {
        function makeAssertion(negated) {
            function assert(cond, msg, negMsg) {
                var ok = negated ? !cond : !!cond;
                if (!ok) {
                    throw new Error(negated ? negMsg : msg);
                }
            }

            function fmt(v) {
                return __stringify(v);
            }

            var api = {
                equal: function (expected) {
                    assert(actual === expected, "Expected " + fmt(actual) + " to equal " + fmt(expected), "Expected " + fmt(actual) + " not to equal " + fmt(expected));
                    return api;
                },
                eql: function (expected) {
                    assert(__deepEqual(actual, expected), "Expected " + fmt(actual) + " to deeply equal " + fmt(expected), "Expected " + fmt(actual) + " not to deeply equal " + fmt(expected));
                    return api;
                },
                a: function (typeName) {
                    var expected = String(typeName).toLowerCase();
                    var got = __typeOf(actual);
                    assert(got === expected, "Expected " + fmt(actual) + " to be a " + expected + " (got " + got + ")", "Expected " + fmt(actual) + " not to be a " + expected);
                    return api;
                },
                include: function (needle) {
                    var ok = false;
                    if (typeof actual === "string") {
                        ok = actual.indexOf(String(needle)) !== -1;
                    } else if (Array.isArray(actual)) {
                        ok = actual.some(function (el) { return __deepEqual(el, needle); });
                    } else if (actual && typeof actual === "object") {
                        if (typeof needle === "object" && needle !== null) {
                            ok = Object.keys(needle).every(function (k) {
                                return Object.prototype.hasOwnProperty.call(actual, k) && __deepEqual(actual[k], needle[k]);
                            });
                        } else {
                            ok = Object.prototype.hasOwnProperty.call(actual, String(needle));
                        }
                    }
                    assert(ok, "Expected " + fmt(actual) + " to include " + fmt(needle), "Expected " + fmt(actual) + " not to include " + fmt(needle));
                    return api;
                },
                property: function (propName, propVal) {
                    var hasProp = actual !== null && actual !== undefined && Object.prototype.hasOwnProperty.call(Object(actual), propName);
                    if (arguments.length >= 2) {
                        var actualVal = hasProp ? actual[propName] : undefined;
                        var matches = hasProp && __deepEqual(actualVal, propVal);
                        assert(matches, "Expected " + fmt(actual) + " to have property '" + propName + "' equal to " + fmt(propVal), "Expected " + fmt(actual) + " not to have property '" + propName + "' equal to " + fmt(propVal));
                    } else {
                        assert(hasProp, "Expected " + fmt(actual) + " to have property '" + propName + "'", "Expected " + fmt(actual) + " not to have property '" + propName + "'");
                    }
                    return api;
                },
                lengthOf: function (n) {
                    var len = (actual !== null && actual !== undefined) ? actual.length : undefined;
                    assert(len === n, "Expected length " + fmt(len) + " to equal " + fmt(n), "Expected length " + fmt(len) + " not to equal " + fmt(n));
                    return api;
                },
                above: function (n) {
                    assert(actual > n, "Expected " + fmt(actual) + " to be above " + fmt(n), "Expected " + fmt(actual) + " not to be above " + fmt(n));
                    return api;
                },
                below: function (n) {
                    assert(actual < n, "Expected " + fmt(actual) + " to be below " + fmt(n), "Expected " + fmt(actual) + " not to be below " + fmt(n));
                    return api;
                },
                least: function (n) {
                    assert(actual >= n, "Expected " + fmt(actual) + " to be at least " + fmt(n), "Expected " + fmt(actual) + " not to be at least " + fmt(n));
                    return api;
                },
                most: function (n) {
                    assert(actual <= n, "Expected " + fmt(actual) + " to be at most " + fmt(n), "Expected " + fmt(actual) + " not to be at most " + fmt(n));
                    return api;
                },
                match: function (re) {
                    var regex = re instanceof RegExp ? re : new RegExp(String(re));
                    var ok = regex.test(String(actual));
                    assert(ok, "Expected " + fmt(actual) + " to match " + regex, "Expected " + fmt(actual) + " not to match " + regex);
                    return api;
                },
                oneOf: function (arr) {
                    var ok = Array.isArray(arr) && arr.indexOf(actual) !== -1;
                    assert(ok, "Expected " + fmt(actual) + " to be one of " + fmt(arr), "Expected " + fmt(actual) + " not to be one of " + fmt(arr));
                    return api;
                },
                keys: function () {
                    var expectedKeys = arguments.length === 1 && Array.isArray(arguments[0])
                        ? arguments[0]
                        : Array.prototype.slice.call(arguments);
                    var actualKeys = actual && typeof actual === "object" ? Object.keys(actual) : [];
                    var ok = expectedKeys.every(function (k) { return actualKeys.indexOf(k) !== -1; });
                    assert(ok, "Expected keys " + fmt(actualKeys) + " to include " + fmt(expectedKeys), "Expected keys " + fmt(actualKeys) + " not to include " + fmt(expectedKeys));
                    return api;
                }
            };

            // Aliases
            api.eq = api.equal;
            api.equals = api.equal;
            api.eqls = api.eql;
            api.an = api.a;
            api.includes = api.include;
            api.contain = api.include;
            api.contains = api.include;
            api.length = api.lengthOf;
            api.greaterThan = api.above;
            api.gt = api.above;
            api.lessThan = api.below;
            api.lt = api.below;
            api.gte = api.least;
            api.lte = api.most;

            // Chainable getters
            ["to", "be", "been", "is", "that", "which", "and", "has", "have", "with", "at", "of", "same", "but", "does", "still", "deep"].forEach(function (word) {
                Object.defineProperty(api, word, { get: function () { return api; }, enumerable: false });
            });

            Object.defineProperty(api, "not", {
                get: function () { return makeAssertion(!negated); },
                enumerable: false
            });
            Object.defineProperty(api, "true", {
                get: function () {
                    assert(actual === true, "Expected " + fmt(actual) + " to be true", "Expected " + fmt(actual) + " not to be true");
                    return api;
                },
                enumerable: false
            });
            Object.defineProperty(api, "false", {
                get: function () {
                    assert(actual === false, "Expected " + fmt(actual) + " to be false", "Expected " + fmt(actual) + " not to be false");
                    return api;
                },
                enumerable: false
            });
            Object.defineProperty(api, "null", {
                get: function () {
                    assert(actual === null, "Expected " + fmt(actual) + " to be null", "Expected " + fmt(actual) + " not to be null");
                    return api;
                },
                enumerable: false
            });
            Object.defineProperty(api, "undefined", {
                get: function () {
                    assert(actual === undefined, "Expected " + fmt(actual) + " to be undefined", "Expected " + fmt(actual) + " not to be undefined");
                    return api;
                },
                enumerable: false
            });
            Object.defineProperty(api, "ok", {
                get: function () {
                    assert(Boolean(actual), "Expected " + fmt(actual) + " to be truthy", "Expected " + fmt(actual) + " not to be truthy");
                    return api;
                },
                enumerable: false
            });
            Object.defineProperty(api, "exist", {
                get: function () {
                    assert(actual !== null && actual !== undefined, "Expected value to exist", "Expected value not to exist");
                    return api;
                },
                enumerable: false
            });
            Object.defineProperty(api, "empty", {
                get: function () {
                    var isEmpty = false;
                    if (actual === null || actual === undefined) isEmpty = true;
                    else if (typeof actual === "string" || Array.isArray(actual)) isEmpty = actual.length === 0;
                    else if (typeof actual === "object") isEmpty = Object.keys(actual).length === 0;
                    assert(isEmpty, "Expected " + fmt(actual) + " to be empty", "Expected " + fmt(actual) + " not to be empty");
                    return api;
                },
                enumerable: false
            });

            return api;
        }
        return makeAssertion(false);
    }

    function __makeResponse(r) {
        var respHeaders = __makeHeaders(r.headers);
        var respBodyText = r.body == null ? "" : String(r.body);
        var parsedJsonCached = undefined;
        var parsedJsonDone = false;
        var parsedJsonError = null;

        function parseJson() {
            if (!parsedJsonDone) {
                parsedJsonDone = true;
                try {
                    parsedJsonCached = JSON.parse(respBodyText);
                } catch (e) {
                    parsedJsonError = e;
                }
            }
            if (parsedJsonError) {
                throw new Error("Response body is not valid JSON: " + parsedJsonError.message);
            }
            return parsedJsonCached;
        }

        function isJsonResponse() {
            var ct = respHeaders.get("content-type") || "";
            if (ct.toLowerCase().indexOf("json") !== -1) return true;
            try { parseJson(); return true; } catch (_e) { return false; }
        }

        var responseTo = {
            have: {
                status: function (expected) {
                    if (typeof expected === "number") {
                        if (r.code !== expected) {
                            throw new Error("Expected status " + expected + " but got " + r.code);
                        }
                    } else if (String(r.status).toLowerCase() !== String(expected).toLowerCase()) {
                        throw new Error("Expected status '" + expected + "' but got '" + r.status + "'");
                    }
                },
                header: function (name, expectedValue) {
                    if (!respHeaders.has(name)) {
                        throw new Error("Expected response to have header '" + name + "'");
                    }
                    if (expectedValue !== undefined) {
                        var got = respHeaders.get(name);
                        if (got !== String(expectedValue)) {
                            throw new Error("Expected header '" + name + "' to be '" + expectedValue + "' but got '" + got + "'");
                        }
                    }
                },
                jsonBody: function (pathOrObj, expectedVal) {
                    var json = parseJson();
                    if (arguments.length === 0) return;
                    if (typeof pathOrObj === "string") {
                        var parts = pathOrObj.split(".");
                        var cur = json;
                        for (var i = 0; i < parts.length; i++) {
                            if (cur === null || cur === undefined || !Object.prototype.hasOwnProperty.call(Object(cur), parts[i])) {
                                throw new Error("Expected JSON body to have path '" + pathOrObj + "'");
                            }
                            cur = cur[parts[i]];
                        }
                        if (arguments.length >= 2 && !__deepEqual(cur, expectedVal)) {
                            throw new Error("Expected JSON body path '" + pathOrObj + "' to equal " + __stringify(expectedVal) + " but got " + __stringify(cur));
                        }
                    } else if (!__deepEqual(json, pathOrObj)) {
                        throw new Error("Expected JSON body to equal " + __stringify(pathOrObj) + " but got " + __stringify(json));
                    }
                }
            },
            be: {}
        };
        Object.defineProperty(responseTo.be, "ok", {
            get: function () {
                if (r.code < 200 || r.code >= 300) throw new Error("Expected 2xx status but got " + r.code);
            }
        });
        Object.defineProperty(responseTo.be, "success", {
            get: function () {
                if (r.code < 200 || r.code >= 300) throw new Error("Expected 2xx status but got " + r.code);
            }
        });
        Object.defineProperty(responseTo.be, "clientError", {
            get: function () {
                if (r.code < 400 || r.code >= 500) throw new Error("Expected 4xx status but got " + r.code);
            }
        });
        Object.defineProperty(responseTo.be, "serverError", {
            get: function () {
                if (r.code < 500 || r.code >= 600) throw new Error("Expected 5xx status but got " + r.code);
            }
        });
        Object.defineProperty(responseTo.be, "json", {
            get: function () {
                if (!isJsonResponse()) throw new Error("Expected response to be JSON");
            }
        });

        return {
            code: r.code,
            status: r.status,
            reason: function () { return r.status; },
            responseTime: r.responseTime,
            responseSize: r.responseSize,
            headers: respHeaders,
            text: function () { return respBodyText; },
            json: parseJson,
            to: responseTo
        };
    }

    var __response = undefined;
    if (__input.response) {
        __response = __makeResponse(__input.response);
        globalThis.responseBody = __response.text();
        globalThis.responseCode = {
            code: __response.code,
            name: __response.status,
            detail: __response.status
        };
    }

    function __normalizeSendRequest(req) {
        if (typeof req === "string") {
            return { url: req, method: "GET", headers: [], body: { type: "none" } };
        }
        if (!req || typeof req !== "object") {
            throw new TypeError("pm.sendRequest expects a URL string or request object");
        }
        var url = req.url == null
            ? ""
            : (typeof req.url === "object" && typeof req.url.toString === "function"
                ? req.url.toString()
                : String(req.url));
        var method = req.method ? String(req.method).toUpperCase() : "GET";
        var headers = [];

        function pushHeader(k, v) {
            var key = String(k == null ? "" : k).trim();
            if (!key) return;
            headers.push([key, v == null ? "" : String(v)]);
        }

        function hasHeader(name) {
            var lower = name.toLowerCase();
            for (var i = 0; i < headers.length; i++) {
                if (headers[i][0].toLowerCase() === lower) return true;
            }
            return false;
        }

        var rawHeaders = req.header !== undefined ? req.header : req.headers;
        if (typeof rawHeaders === "string") {
            var lines = rawHeaders.split(/\r?\n/);
            for (var li = 0; li < lines.length; li++) {
                var line = lines[li];
                var ci = line.indexOf(":");
                if (ci > 0) pushHeader(line.slice(0, ci), line.slice(ci + 1).trim());
            }
        } else if (Array.isArray(rawHeaders)) {
            for (var hi = 0; hi < rawHeaders.length; hi++) {
                var h = rawHeaders[hi];
                if (typeof h === "string") {
                    var c = h.indexOf(":");
                    if (c > 0) pushHeader(h.slice(0, c), h.slice(c + 1).trim());
                } else if (h && typeof h === "object" && !h.disabled && h.key != null) {
                    pushHeader(h.key, h.value);
                }
            }
        } else if (rawHeaders && typeof rawHeaders === "object") {
            if (typeof rawHeaders.all === "function") {
                var allH = rawHeaders.all();
                for (var ai = 0; ai < allH.length; ai++) {
                    if (allH[ai] && allH[ai].key != null) pushHeader(allH[ai].key, allH[ai].value);
                }
            } else {
                var hKeys = Object.keys(rawHeaders);
                for (var ki = 0; ki < hKeys.length; ki++) {
                    var hk = hKeys[ki];
                    if (rawHeaders[hk] !== undefined && rawHeaders[hk] !== null) {
                        pushHeader(hk, rawHeaders[hk]);
                    }
                }
            }
        }

        if (req.auth && typeof req.auth === "object") {
            var authType = String(req.auth.type || "").toLowerCase();
            function authParam(list, key) {
                if (!list) return "";
                if (Array.isArray(list)) {
                    for (var i = 0; i < list.length; i++) {
                        if (list[i] && list[i].key === key) {
                            return String(list[i].value == null ? "" : list[i].value);
                        }
                    }
                    return "";
                }
                return list[key] == null ? "" : String(list[key]);
            }
            if (authType === "bearer" && !hasHeader("authorization")) {
                var tok = authParam(req.auth.bearer, "token");
                if (tok) pushHeader("Authorization", "Bearer " + tok);
            } else if (authType === "basic" && !hasHeader("authorization")) {
                var u = authParam(req.auth.basic, "username");
                var p = authParam(req.auth.basic, "password");
                pushHeader("Authorization", "Basic " + globalThis.btoa(u + ":" + p));
            } else if (authType === "apikey") {
                var ak = authParam(req.auth.apikey, "key");
                var av = authParam(req.auth.apikey, "value");
                var aIn = authParam(req.auth.apikey, "in") || "header";
                if (ak && aIn === "header" && !hasHeader(ak)) {
                    pushHeader(ak, av);
                }
            }
        }

        var body = { type: "none" };
        if (typeof req.body === "string") {
            body = { type: "raw", content: req.body };
        } else if (req.body && typeof req.body === "object") {
            var mode = req.body.mode ? String(req.body.mode).toLowerCase() : "";
            if (mode === "raw" || (!mode && typeof req.body.raw === "string")) {
                var rawText = req.body.raw == null
                    ? ""
                    : (typeof req.body.raw === "string" ? req.body.raw : JSON.stringify(req.body.raw));
                body = { type: "raw", content: rawText };
                if (!hasHeader("content-type")
                    && req.body.options
                    && req.body.options.raw
                    && req.body.options.raw.language === "json") {
                    pushHeader("Content-Type", "application/json");
                }
            } else if (mode === "urlencoded" && Array.isArray(req.body.urlencoded)) {
                var pairs = [];
                for (var ui = 0; ui < req.body.urlencoded.length; ui++) {
                    var row = req.body.urlencoded[ui];
                    if (!row || row.disabled || row.key == null) continue;
                    pairs.push(
                        encodeURIComponent(String(row.key)) + "="
                        + encodeURIComponent(String(row.value == null ? "" : row.value))
                    );
                }
                body = { type: "raw", content: pairs.join("&") };
                if (!hasHeader("content-type")) {
                    pushHeader("Content-Type", "application/x-www-form-urlencoded");
                }
            } else if (mode === "formdata" && Array.isArray(req.body.formdata)) {
                var fields = [];
                for (var fi = 0; fi < req.body.formdata.length; fi++) {
                    var f = req.body.formdata[fi];
                    if (!f || f.disabled || f.key == null) continue;
                    var isFile = String(f.type || "").toLowerCase() === "file";
                    fields.push({
                        name: String(f.key),
                        value: String(isFile
                            ? (f.src != null ? f.src : (f.value || ""))
                            : (f.value == null ? "" : f.value)),
                        kind: isFile ? "file" : "text"
                    });
                }
                body = { type: "multipart", fields: fields };
            } else if (mode === "graphql" && req.body.graphql && typeof req.body.graphql === "object") {
                var gqlVars = req.body.graphql.variables;
                if (typeof gqlVars === "string" && gqlVars.trim()) {
                    try { gqlVars = JSON.parse(gqlVars); } catch (_e) {}
                }
                body = {
                    type: "raw",
                    content: JSON.stringify({
                        query: String(req.body.graphql.query || ""),
                        variables: gqlVars || undefined
                    })
                };
                if (!hasHeader("content-type")) {
                    pushHeader("Content-Type", "application/json");
                }
            } else if (mode !== "none") {
                body = { type: "raw", content: JSON.stringify(req.body) };
                if (!hasHeader("content-type")) {
                    pushHeader("Content-Type", "application/json");
                }
            }
        }

        return { url: url, method: method, headers: headers, body: body };
    }

    function __sendRequest(req, callback) {
        var normalized;
        try {
            normalized = __normalizeSendRequest(req);
        } catch (normErr) {
            if (typeof callback === "function") {
                return Promise.resolve().then(function () {
                    try {
                        callback(normErr, undefined);
                    } catch (cbErr) {
                        if (!__asyncError) __asyncError = __formatError(cbErr);
                    }
                });
            }
            return Promise.reject(normErr);
        }

        return Promise.resolve().then(function () {
            var rawResult = __kp_send_request(JSON.stringify(normalized));
            var parsed = JSON.parse(rawResult);
            if (parsed.error) {
                __logs.push({
                    level: "error",
                    message: "pm.sendRequest " + normalized.method + " " + normalized.url + " failed: " + parsed.error
                });
                var errObj = new Error(parsed.error);
                if (typeof callback === "function") {
                    try {
                        callback(errObj, undefined);
                    } catch (cbErr) {
                        if (!__asyncError) __asyncError = __formatError(cbErr);
                    }
                    return undefined;
                }
                throw errObj;
            }
            var r = parsed.response;
            __logs.push({
                level: "info",
                message: "pm.sendRequest " + normalized.method + " " + normalized.url + " -> " + r.code + (r.status ? " " + r.status : "") + " (" + r.responseTime + " ms)"
            });
            var respObj = __makeResponse(r);
            if (typeof callback === "function") {
                try {
                    callback(null, respObj);
                } catch (cbErr) {
                    if (!__asyncError) __asyncError = __formatError(cbErr);
                }
                return respObj;
            }
            return respObj;
        });
    }

    globalThis.pm = {
        environment: __envStore,
        collectionVariables: __collectionVarsStore,
        globals: __globalsStore,
        variables: __variablesStore,
        request: __request,
        response: __response,
        info: {
            eventName: String(__input.eventName || "prerequest"),
            requestName: String(__input.requestName || ""),
            iteration: 0,
            iterationCount: 1
        },
        sendRequest: __sendRequest,
        test: function (name, fn) {
            var testName = String(name == null ? "Unnamed test" : name);
            try {
                var ret = fn();
                if (ret && typeof ret.then === "function") {
                    var entry = { name: testName, passed: true, error: null };
                    __tests.push(entry);
                    ret.then(
                        function () {},
                        function (err) {
                            entry.passed = false;
                            entry.error = err && err.message ? String(err.message) : __stringify(err);
                        }
                    );
                } else {
                    __tests.push({ name: testName, passed: true, error: null });
                }
            } catch (err) {
                var msg = err && err.message ? String(err.message) : __stringify(err);
                __tests.push({ name: testName, passed: false, error: msg });
            }
        },
        expect: __expect
    };

    globalThis.postman = {
        setEnvironmentVariable: __envSet,
        getEnvironmentVariable: __envGet,
        clearEnvironmentVariable: __envUnset,
        setGlobalVariable: __envSet,
        getGlobalVariable: __envGet,
        clearGlobalVariable: __envUnset
    };

    globalThis.tests = __legacyTests;

    globalThis.__kp_collect_output = function (errMsg) {
        var legacyKeys = Object.keys(__legacyTests);
        for (var i = 0; i < legacyKeys.length; i++) {
            var k = legacyKeys[i];
            var passed = Boolean(__legacyTests[k]);
            __tests.push({
                name: k,
                passed: passed,
                error: passed ? null : "Assertion evaluated to false"
            });
        }
        return JSON.stringify({
            logs: __logs,
            tests: __tests,
            envMutations: __envMutations,
            locals: __locals,
            request: {
                method: String(__request.method || __reqInput.method),
                url: __reqUrl.toString(),
                headers: __reqHeaders.__snapshot(),
                body: { raw: String((__request.body && __request.body.raw) == null ? "" : __request.body.raw) }
            },
            error: errMsg || __asyncError || null
        });
    };
})();
"##;

fn build_env_map(env: &[EnvVariable]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for v in env {
        if v.enabled && !v.key.trim().is_empty() {
            map.insert(v.key.clone(), v.value.clone());
        }
    }
    map
}

fn build_params_map(params: &[TemplateParam], values: &ParamValues) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for p in params {
        if !p.name.trim().is_empty() {
            map.insert(p.name.clone(), param_value(p, values).to_string());
        }
    }
    map
}

fn body_mode_name(body_type: BodyType) -> &'static str {
    match body_type {
        BodyType::None => "none",
        BodyType::Json | BodyType::Text | BodyType::Xml => "raw",
        BodyType::FormUrlencoded => "urlencoded",
        BodyType::Multipart => "formdata",
    }
}

fn request_snapshot(request: &RequestSpec) -> JsRequestSnapshot {
    let url = format_url_with_query(&request.url, &request.query);
    let headers = request
        .headers
        .iter()
        .filter(|h| h.enabled && !h.key.trim().is_empty())
        .map(|h| JsHeaderEntry {
            key: h.key.clone(),
            value: h.value.clone(),
        })
        .collect();
    JsRequestSnapshot {
        method: request.method.as_str().to_string(),
        url,
        headers,
        body: JsRequestBody {
            raw: request.body.raw.clone(),
            mode: body_mode_name(request.body.body_type).to_string(),
        },
    }
}

fn apply_request_snapshot(
    base: &RequestSpec,
    initial: &JsRequestSnapshot,
    next: JsRequestSnapshot,
) -> RequestSpec {
    let mut out = base.clone();

    if next.method != initial.method
        && let Some(method) = HttpMethod::parse(&next.method)
    {
        out.method = method;
    }

    if next.url != initial.url {
        out.url = next.url;
        out.query.clear();
        normalize_url_query(&mut out);
    }

    let headers_changed = next.headers.len() != initial.headers.len()
        || next
            .headers
            .iter()
            .zip(initial.headers.iter())
            .any(|(a, b)| a.key != b.key || a.value != b.value);
    if headers_changed {
        let disabled: Vec<KeyValue> = out.headers.iter().filter(|h| !h.enabled).cloned().collect();
        let mut updated: Vec<KeyValue> = next
            .headers
            .into_iter()
            .filter(|h| !h.key.trim().is_empty())
            .map(|h| KeyValue {
                key: h.key,
                value: h.value,
                enabled: true,
                description: None,
            })
            .collect();
        updated.extend(disabled);
        out.headers = updated;
    }

    if next.body.raw != initial.body.raw {
        out.body.raw = next.body.raw;
    }

    out
}

fn execute_script_inner(script: &str, input_json: Value, options: &ScriptExecOptions) -> JsOutput {
    let mut context = Context::default();
    context
        .runtime_limits_mut()
        .set_loop_iteration_limit(SCRIPT_LOOP_LIMIT);
    context
        .runtime_limits_mut()
        .set_recursion_limit(SCRIPT_RECURSION_LIMIT);

    let input_str = serde_json::to_string(&input_json).unwrap_or_else(|_| "{}".into());
    if let Err(err) = context.register_global_property(
        js_string!("__kp_input_json"),
        JsString::from(input_str.as_str()),
        boa_engine::property::Attribute::READONLY,
    ) {
        return JsOutput {
            error: Some(format!("Script initialization error: {err}")),
            ..Default::default()
        };
    }

    let runner = Arc::new(SubrequestRunner {
        send_options: options.send_options,
        http_state: options.http_state.clone(),
        request_id: options.request_id.clone(),
        count: AtomicUsize::new(0),
    });
    // SAFETY: The closure captures only `Arc<SubrequestRunner>`, which holds no Boa GC handles.
    let send_fn = unsafe {
        NativeFunction::from_closure(move |_this, args, ctx| {
            let arg = args
                .first()
                .map(|v| v.to_string(ctx))
                .transpose()?
                .map(|s| s.to_std_string_escaped())
                .unwrap_or_else(|| "{}".to_string());
            let result_json = runner.execute(&arg);
            Ok(JsValue::from(JsString::from(result_json.as_str())))
        })
    };
    if let Err(err) =
        context.register_global_builtin_callable(js_string!("__kp_send_request"), 1, send_fn)
    {
        return JsOutput {
            error: Some(format!("Script host registration error: {err}")),
            ..Default::default()
        };
    }

    if let Err(err) = context.eval(Source::from_bytes(PM_BOOTSTRAP.as_bytes())) {
        return JsOutput {
            error: Some(format!("Script bootstrap error: {err}")),
            ..Default::default()
        };
    }

    let mut script_err: Option<String> = None;
    match context.eval(Source::from_bytes(script.as_bytes())) {
        Ok(val) => {
            if let Err(err) = context.run_jobs() {
                script_err = Some(err.to_string());
            } else if let Some(obj) = val.as_object()
                && let Ok(promise) = JsPromise::from_object(obj.clone())
                && let PromiseState::Rejected(reason) = promise.state()
            {
                let msg = reason
                    .to_string(&mut context)
                    .map(|s| s.to_std_string_escaped())
                    .unwrap_or_else(|_| "Unhandled promise rejection".to_string());
                script_err = Some(msg);
            }
        }
        Err(err) => {
            script_err = Some(err.to_string());
        }
    }

    let collect_code = match &script_err {
        Some(msg) => {
            let quoted = serde_json::to_string(msg).unwrap_or_else(|_| "\"Script error\"".into());
            format!("__kp_collect_output({quoted})")
        }
        None => "__kp_collect_output(null)".to_string(),
    };

    let collected = context
        .eval(Source::from_bytes(collect_code.as_bytes()))
        .ok()
        .and_then(|val| val.as_string().map(|s| s.to_std_string_escaped()));

    match collected.and_then(|json_str| serde_json::from_str::<JsOutput>(&json_str).ok()) {
        Some(mut out) => {
            if out.error.is_none() {
                out.error = script_err;
            }
            out
        }
        None => JsOutput {
            error: script_err.or_else(|| Some("Failed to collect script output".into())),
            ..Default::default()
        },
    }
}

pub fn run_before_script(
    script: &str,
    request: &RequestSpec,
    params: &[TemplateParam],
    param_values: &ParamValues,
    env: &[EnvVariable],
) -> BeforeScriptOutcome {
    run_before_script_with_options(
        script,
        request,
        params,
        param_values,
        env,
        &ScriptExecOptions::default(),
    )
}

pub fn run_before_script_with_options(
    script: &str,
    request: &RequestSpec,
    params: &[TemplateParam],
    param_values: &ParamValues,
    env: &[EnvVariable],
    options: &ScriptExecOptions,
) -> BeforeScriptOutcome {
    if script.trim().is_empty() {
        return BeforeScriptOutcome {
            request: request.clone(),
            local_vars: BTreeMap::new(),
            env_mutations: BTreeMap::new(),
            report: ScriptExecutionReport::default(),
        };
    }

    let initial_req = request_snapshot(request);
    let input = json!({
        "env": build_env_map(env),
        "envName": options.env_name,
        "eventName": "prerequest",
        "requestName": options.request_name,
        "params": build_params_map(params, param_values),
        "locals": {},
        "request": initial_req,
        "response": Value::Null,
    });

    let out = execute_script_inner(script, input, options);
    let next_request = match out.request {
        Some(snapshot) => apply_request_snapshot(request, &initial_req, snapshot),
        None => request.clone(),
    };

    BeforeScriptOutcome {
        request: next_request,
        local_vars: out.locals,
        env_mutations: out.env_mutations,
        report: ScriptExecutionReport {
            tests: out.tests,
            logs: out.logs,
            before_error: out.error,
            after_error: None,
        },
    }
}

pub fn run_after_script(
    script: &str,
    request: &RequestSpec,
    response: &HttpResponse,
    params: &[TemplateParam],
    param_values: &ParamValues,
    env: &[EnvVariable],
    initial_locals: &BTreeMap<String, String>,
) -> AfterScriptOutcome {
    run_after_script_with_options(
        script,
        request,
        response,
        params,
        param_values,
        env,
        initial_locals,
        &ScriptExecOptions::default(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_after_script_with_options(
    script: &str,
    request: &RequestSpec,
    response: &HttpResponse,
    params: &[TemplateParam],
    param_values: &ParamValues,
    env: &[EnvVariable],
    initial_locals: &BTreeMap<String, String>,
    options: &ScriptExecOptions,
) -> AfterScriptOutcome {
    if script.trim().is_empty() {
        return AfterScriptOutcome {
            env_mutations: BTreeMap::new(),
            report: ScriptExecutionReport::default(),
        };
    }

    let headers: Vec<JsHeaderEntry> = response
        .headers
        .iter()
        .map(|(k, v)| JsHeaderEntry {
            key: k.clone(),
            value: v.clone(),
        })
        .collect();
    let input = json!({
        "env": build_env_map(env),
        "envName": options.env_name,
        "eventName": "test",
        "requestName": options.request_name,
        "params": build_params_map(params, param_values),
        "locals": initial_locals,
        "request": request_snapshot(request),
        "response": {
            "code": response.status,
            "status": response.status_text,
            "responseTime": response.duration_ms as u64,
            "responseSize": response.size_bytes,
            "headers": headers,
            "body": response.body,
        },
    });

    let out = execute_script_inner(script, input, options);
    AfterScriptOutcome {
        env_mutations: out.env_mutations,
        report: ScriptExecutionReport {
            tests: out.tests,
            logs: out.logs,
            before_error: None,
            after_error: out.error,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BodyType;

    fn sample_response(status: u16, status_text: &str, body: &str) -> HttpResponse {
        HttpResponse {
            status,
            status_text: status_text.into(),
            http_version: "HTTP/1.1".into(),
            headers: vec![
                ("content-type".into(), "application/json".into()),
                ("x-request-id".into(), "req-99".into()),
            ],
            body: Some(body.into()),
            body_base64: None,
            content_type: Some("application/json".into()),
            size_bytes: body.len(),
            duration_ms: 42,
            truncated: false,
            final_url: "https://api.example.com/users".into(),
        }
    }

    #[test]
    fn before_script_mutates_request_locals_env_and_logs() {
        let mut req = RequestSpec {
            method: HttpMethod::GET,
            url: "https://api.example.com/items".into(),
            body: crate::RequestBodySpec {
                body_type: BodyType::Json,
                raw: r#"{"a":1}"#.into(),
                fields: vec![],
            },
            ..Default::default()
        };
        req.headers.push(KeyValue {
            key: "X-Old".into(),
            value: "1".into(),
            enabled: true,
            description: None,
        });

        let env = vec![EnvVariable {
            key: "token".into(),
            value: "abc".into(),
            enabled: true,
            secret: None,
        }];

        let script = r#"
            console.log("starting", pm.environment.get("token"));
            console.warn("changing method");
            pm.request.method = "POST";
            pm.request.url = "https://api.example.com/v2/items?dryRun=true";
            pm.request.headers.upsert({ key: "X-Trace", value: "trace-123" });
            pm.request.headers.remove("x-old");
            pm.request.body.raw = JSON.stringify({ updated: true });
            pm.variables.set("localKey", "localVal");
            pm.environment.set("lastToken", pm.environment.get("token"));
            pm.collectionVariables.set("colVar", "yes");
            pm.globals.unset("unused");
            postman.setEnvironmentVariable("legacy", "ok");
        "#;

        let out = run_before_script(script, &req, &[], &ParamValues::new(), &env);
        assert!(out.report.before_error.is_none());
        assert_eq!(out.request.method, HttpMethod::POST);
        assert_eq!(out.request.url, "https://api.example.com/v2/items");
        assert_eq!(out.request.query.len(), 1);
        assert_eq!(out.request.query[0].key, "dryRun");
        assert_eq!(out.request.query[0].value, "true");
        assert_eq!(out.request.body.raw, r#"{"updated":true}"#);
        assert!(
            out.request
                .headers
                .iter()
                .any(|h| h.key == "X-Trace" && h.value == "trace-123")
        );
        assert!(!out.request.headers.iter().any(|h| h.key == "X-Old"));
        assert_eq!(
            out.local_vars.get("localKey").map(String::as_str),
            Some("localVal")
        );
        assert_eq!(
            out.env_mutations.get("lastToken"),
            Some(&Some("abc".into()))
        );
        assert_eq!(out.env_mutations.get("colVar"), Some(&Some("yes".into())));
        assert_eq!(out.env_mutations.get("unused"), Some(&None));
        assert_eq!(out.env_mutations.get("legacy"), Some(&Some("ok".into())));
        assert_eq!(out.report.logs.len(), 2);
        assert_eq!(out.report.logs[0].level, "log");
        assert_eq!(out.report.logs[0].message, "starting abc");
        assert_eq!(out.report.logs[1].level, "warn");
    }

    #[test]
    fn after_script_runs_pm_tests_chai_assertions_and_legacy_globals() {
        let req = RequestSpec::default();
        let resp = sample_response(
            200,
            "OK",
            r#"{"user":{"name":"Dwi","roles":["admin","dev"]},"count":3,"active":true,"empty":null}"#,
        );
        let script = r#"
            pm.test("status is 200", function () {
                pm.response.to.have.status(200);
                pm.response.to.be.ok;
                pm.response.to.be.success;
                pm.response.to.be.json;
                pm.response.to.have.header("x-request-id", "req-99");
            });
            pm.test("chai assertions pass", function () {
                const body = pm.response.json();
                pm.expect(body.user.name).to.equal("Dwi");
                pm.expect(body.user).to.eql({ name: "Dwi", roles: ["admin", "dev"] });
                pm.expect(body.user.roles).to.be.an("array").and.have.lengthOf(2);
                pm.expect(body.user.roles).to.include("admin");
                pm.expect(body.user).to.have.property("name", "Dwi");
                pm.expect(body.count).to.be.above(1).and.below(10);
                pm.expect(body.active).to.be.true;
                pm.expect(body.active).to.not.be.false;
                pm.expect(body.empty).to.be.null;
                pm.expect(body.missing).to.be.undefined;
                pm.expect(body.user.name).to.match(/^D/);
                pm.expect(body.count).to.be.oneOf([1, 2, 3]);
                pm.environment.set("userName", body.user.name);
            });
            pm.test("intentional failure", function () {
                pm.expect(pm.response.code).to.equal(404);
            });
            tests["legacy status check"] = responseCode.code === 200 && responseBody.includes("Dwi");
        "#;

        let out = run_after_script(
            script,
            &req,
            &resp,
            &[],
            &ParamValues::new(),
            &[],
            &BTreeMap::new(),
        );
        assert!(out.report.after_error.is_none());
        assert_eq!(out.report.tests.len(), 4);
        assert_eq!(out.report.passed_count(), 3);
        assert_eq!(out.report.failed_count(), 1);
        assert!(!out.report.tests[2].passed);
        assert!(out.report.tests[2].error.is_some());
        assert_eq!(out.env_mutations.get("userName"), Some(&Some("Dwi".into())));
    }

    #[test]
    fn variable_precedence_and_replace_in() {
        let req = RequestSpec::default();
        let params = vec![TemplateParam {
            name: "id".into(),
            default: "10".into(),
            required: false,
            ..Default::default()
        }];
        let mut param_values = ParamValues::new();
        param_values.insert("id".into(), "42".into());
        let env = vec![
            EnvVariable {
                key: "baseUrl".into(),
                value: "https://api.test".into(),
                enabled: true,
                secret: None,
            },
            EnvVariable {
                key: "id".into(),
                value: "999".into(),
                enabled: true,
                secret: None,
            },
        ];

        let script = r#"
            console.log(pm.variables.replaceIn("{{baseUrl}}/users/{{id}}"));
            pm.variables.set("id", "7");
            console.log(pm.variables.get("id"));
            console.log(pm.environment.replaceIn("env={{id}}"));
        "#;

        let out = run_before_script(script, &req, &params, &param_values, &env);
        assert!(out.report.before_error.is_none());
        assert_eq!(out.report.logs[0].message, "https://api.test/users/42");
        assert_eq!(out.report.logs[1].message, "7");
        assert_eq!(out.report.logs[2].message, "env=999");
    }

    #[test]
    fn infinite_loop_hits_limit_safely() {
        let req = RequestSpec::default();
        let out = run_before_script("while (true) {}", &req, &[], &ParamValues::new(), &[]);
        assert!(out.report.before_error.is_some());
    }

    #[test]
    fn syntax_error_reports_before_error() {
        let req = RequestSpec::default();
        let out = run_before_script("function (broken", &req, &[], &ParamValues::new(), &[]);
        assert!(out.report.before_error.is_some());
    }

    #[test]
    fn request_url_object_parses_and_mutates_template_and_full_urls() {
        let req = RequestSpec {
            method: HttpMethod::POST,
            url: "{{baseUrl}}/api/v1/auth/token".into(),
            query: vec![KeyValue {
                key: "grant".into(),
                value: "client".into(),
                enabled: true,
                description: None,
            }],
            ..Default::default()
        };

        let script = r#"
            console.log(pm.request.url.getPath());
            console.log(pm.request.url.getPathWithQuery());
            console.log(pm.request.url.getHost());
            console.log(pm.request.url.toString());
            console.log(String(pm.request.url.getPath().endsWith("/auth/token")));
            console.log(String(pm.request.url.includes("/auth/token")));
            pm.request.url.query.add({ key: "scope", value: "hub" });
        "#;

        let out = run_before_script(script, &req, &[], &ParamValues::new(), &[]);
        assert!(
            out.report.before_error.is_none(),
            "err: {:?}",
            out.report.before_error
        );
        assert_eq!(out.report.logs[0].message, "/api/v1/auth/token");
        assert_eq!(
            out.report.logs[1].message,
            "/api/v1/auth/token?grant=client"
        );
        assert_eq!(out.report.logs[2].message, "{{baseUrl}}");
        assert_eq!(
            out.report.logs[3].message,
            "{{baseUrl}}/api/v1/auth/token?grant=client"
        );
        assert_eq!(out.report.logs[4].message, "true");
        assert_eq!(out.report.logs[5].message, "true");
        assert_eq!(out.request.url, "{{baseUrl}}/api/v1/auth/token");
        assert_eq!(out.request.query.len(), 2);
        assert_eq!(out.request.query[1].key, "scope");
        assert_eq!(out.request.query[1].value, "hub");
    }

    #[test]
    fn env_name_pm_info_and_base64_helpers_work() {
        let req = RequestSpec {
            url: "https://api.example.com:8443/v1/orders?page=2#top".into(),
            ..Default::default()
        };
        let opts = ScriptExecOptions {
            env_name: Some("Staging".into()),
            request_name: Some("List Orders".into()),
            ..Default::default()
        };
        let script = r#"
            console.log(pm.environment.name);
            console.log(pm.info.eventName, pm.info.requestName);
            console.log(pm.request.url.protocol, pm.request.url.port, pm.request.url.hash);
            console.log(atob(btoa("hello:world")));
        "#;
        let out =
            run_before_script_with_options(script, &req, &[], &ParamValues::new(), &[], &opts);
        assert!(out.report.before_error.is_none());
        assert_eq!(out.report.logs[0].message, "Staging");
        assert_eq!(out.report.logs[1].message, "prerequest List Orders");
        assert_eq!(out.report.logs[2].message, "https 8443 top");
        assert_eq!(out.report.logs[3].message, "hello:world");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn blazex_hub_before_script_fetches_and_caches_jwt_via_send_request() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let n = socket.read(&mut buf).await.unwrap();
            let raw = String::from_utf8_lossy(&buf[..n]).into_owned();
            let body = r#"{"accessToken":"jwt-live-123","expiresIn":1800}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(resp.as_bytes()).await.unwrap();
            raw
        });

        let base_url = format!("http://{addr}");
        let script = r#"
// From collection "BlazeX Hub"
(() => {
const v = k => pm.variables.get(k);
const save = (k, val) => (pm.environment.name ? pm.environment : pm.collectionVariables).set(k, val);

pm.variables.set('today', new Date().toISOString().slice(0, 10));

if (v('clientId')) pm.request.headers.upsert({ key: 'X-Client-Id', value: v('clientId') });

const userToken = v('customerToken') || v('guestToken');
if (userToken && v('sendUserToken') !== 'false' && !pm.request.headers.has('X-User-Authorization'))
  pm.request.headers.upsert({ key: 'X-User-Authorization', value: 'Bearer ' + userToken });

if (pm.request.url.getPath().endsWith('/auth/token')) return;
if (v('hubToken') && Date.now() < Number(v('hubTokenExpiresAt') || 0) - 60000) return;
if (!v('clientId') || !v('clientSecret')) {
  console.warn('Hub token not fetched: set clientId and clientSecret in the environment.');
  return;
}
pm.sendRequest({
  url: v('baseUrl') + '/api/v1/auth/token',
  method: 'POST',
  header: { 'Content-Type': 'application/json', 'X-Client-Id': v('clientId') },
  body: { mode: 'raw', raw: JSON.stringify({ clientId: v('clientId'), clientSecret: v('clientSecret') }) },
}, (err, res) => {
  if (err || res.code !== 200) { console.error('Hub token request failed', err || res.code + ' ' + res.text()); return; }
  const body = res.json();
  save('hubToken', body.accessToken);
  save('hubTokenExpiresAt', String(Date.now() + (body.expiresIn || 3600) * 1000));
});
})();
"#;

        let env = vec![
            EnvVariable {
                key: "baseUrl".into(),
                value: base_url.clone(),
                enabled: true,
                secret: None,
            },
            EnvVariable {
                key: "clientId".into(),
                value: "cid-42".into(),
                enabled: true,
                secret: None,
            },
            EnvVariable {
                key: "clientSecret".into(),
                value: "sec-99".into(),
                enabled: true,
                secret: None,
            },
            EnvVariable {
                key: "customerToken".into(),
                value: "cust-tok".into(),
                enabled: true,
                secret: None,
            },
        ];

        // 1. Calling /auth/token itself returns early via pm.request.url.getPath().endsWith('/auth/token')
        let auth_req = RequestSpec {
            method: HttpMethod::POST,
            url: "{{baseUrl}}/api/v1/auth/token".into(),
            ..Default::default()
        };
        let opts = ScriptExecOptions {
            env_name: Some("Dev".into()),
            ..Default::default()
        };
        let early_out = tokio::task::spawn_blocking({
            let env = env.clone();
            let opts = opts.clone();
            move || {
                run_before_script_with_options(
                    script,
                    &auth_req,
                    &[],
                    &ParamValues::new(),
                    &env,
                    &opts,
                )
            }
        })
        .await
        .unwrap();
        assert!(
            early_out.report.before_error.is_none(),
            "err: {:?}",
            early_out.report.before_error
        );
        assert!(early_out.env_mutations.is_empty());
        assert!(
            early_out
                .request
                .headers
                .iter()
                .any(|h| h.key == "X-Client-Id" && h.value == "cid-42")
        );
        assert!(
            early_out
                .request
                .headers
                .iter()
                .any(|h| h.key == "X-User-Authorization" && h.value == "Bearer cust-tok")
        );
        assert!(early_out.local_vars.contains_key("today"));

        // 2. Calling a normal endpoint fetches the JWT via pm.sendRequest and caches it in env
        let orders_req = RequestSpec {
            method: HttpMethod::GET,
            url: "{{baseUrl}}/api/v1/orders".into(),
            ..Default::default()
        };
        let fetched_out = tokio::task::spawn_blocking({
            let env = env.clone();
            let opts = opts.clone();
            move || {
                run_before_script_with_options(
                    script,
                    &orders_req,
                    &[],
                    &ParamValues::new(),
                    &env,
                    &opts,
                )
            }
        })
        .await
        .unwrap();
        assert!(
            fetched_out.report.before_error.is_none(),
            "err: {:?}",
            fetched_out.report.before_error
        );
        assert_eq!(
            fetched_out.env_mutations.get("hubToken"),
            Some(&Some("jwt-live-123".into()))
        );
        assert!(fetched_out.env_mutations.contains_key("hubTokenExpiresAt"));

        let raw_http = server.await.unwrap();
        assert!(raw_http.starts_with("POST /api/v1/auth/token HTTP/1.1"));
        assert!(
            raw_http
                .to_ascii_lowercase()
                .contains("x-client-id: cid-42")
        );
        assert!(raw_http.contains(r#""clientId":"cid-42""#));
        assert!(raw_http.contains(r#""clientSecret":"sec-99""#));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn send_request_supports_await_async_tests_and_callback_errors() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let body = r#"{"status":"healthy"}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });

        let url = format!("http://{addr}/health");
        let async_script = format!(
            r#"
            pm.test("async sendRequest works", async () => {{
                const res = await pm.sendRequest("{url}");
                pm.expect(res.code).to.equal(200);
                pm.expect(res.json().status).to.equal("healthy");
                pm.environment.set("health", res.json().status);
            }});
            "#
        );
        let out = tokio::task::spawn_blocking(move || {
            run_before_script(
                &async_script,
                &RequestSpec::default(),
                &[],
                &ParamValues::new(),
                &[],
            )
        })
        .await
        .unwrap();
        assert!(out.report.before_error.is_none());
        assert_eq!(out.report.tests.len(), 1);
        assert!(
            out.report.tests[0].passed,
            "test err: {:?}",
            out.report.tests[0].error
        );
        assert_eq!(
            out.env_mutations.get("health"),
            Some(&Some("healthy".into()))
        );

        let err_cb_script = format!(
            r#"
            pm.sendRequest("{url}", (err, res) => {{
                throw new Error("boom in callback");
            }});
            "#
        );
        let err_out = tokio::task::spawn_blocking(move || {
            run_before_script(
                &err_cb_script,
                &RequestSpec::default(),
                &[],
                &ParamValues::new(),
                &[],
            )
        })
        .await
        .unwrap();
        assert!(
            err_out
                .report
                .before_error
                .as_deref()
                .is_some_and(|e| e.contains("boom in callback")),
            "expected callback error, got: {:?}",
            err_out.report.before_error
        );
    }
}
