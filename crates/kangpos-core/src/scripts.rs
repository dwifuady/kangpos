// Pure-Rust Postman-compatible JavaScript execution engine (`pm` API) powered by boa_engine.
//
// Supports before-request and after-response scripts with loop iteration and recursion
// limits so runaway scripts cannot hang the desktop app.

use std::collections::BTreeMap;

use boa_engine::{Context, JsString, Source, js_string};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::http::HttpResponse;
use crate::request::{format_url_with_query, normalize_url_query};
use crate::variables::param_value;
use crate::{EnvVariable, HttpMethod, KeyValue, ParamValues, RequestSpec, TemplateParam};

const SCRIPT_LOOP_LIMIT: u64 = 100_000;
const SCRIPT_RECURSION_LIMIT: usize = 128;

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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsRequestSnapshot {
    method: String,
    url: String,
    headers: Vec<JsHeaderEntry>,
    body: JsRequestBody,
}

const PM_BOOTSTRAP: &str = r#"
(function () {
    var __input = JSON.parse(__kp_input_json);
    var __env = Object.assign({}, __input.env || {});
    var __params = Object.assign({}, __input.params || {});
    var __locals = Object.assign({}, __input.locals || {});
    var __envMutations = {};
    var __logs = [];
    var __tests = [];
    var __legacyTests = {};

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

    var __envStore = {
        get: __envGet,
        set: __envSet,
        unset: __envUnset,
        has: __envHas,
        toObject: function () { return Object.assign({}, __env); },
        replaceIn: function (tpl) { return __replaceIn(tpl, __envGet); }
    };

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

    function __makeHeaders(list) {
        var entries = (list || []).map(function (h) {
            return { key: String(h.key || ""), value: String(h.value || "") };
        });

        function findIndex(name) {
            var lower = String(name || "").toLowerCase();
            for (var i = 0; i < entries.length; i++) {
                if (entries[i].key.toLowerCase() === lower) return i;
            }
            return -1;
        }

        return {
            get: function (name) {
                var idx = findIndex(name);
                return idx >= 0 ? entries[idx].value : undefined;
            },
            has: function (name) {
                return findIndex(name) >= 0;
            },
            add: function (header) {
                if (header && header.key != null) {
                    entries.push({ key: String(header.key), value: String(header.value == null ? "" : header.value) });
                }
            },
            upsert: function (header) {
                if (!header || header.key == null) return;
                var idx = findIndex(header.key);
                var val = String(header.value == null ? "" : header.value);
                if (idx >= 0) {
                    entries[idx].value = val;
                } else {
                    entries.push({ key: String(header.key), value: val });
                }
            },
            remove: function (name) {
                var lower = String(name || "").toLowerCase();
                entries = entries.filter(function (h) { return h.key.toLowerCase() !== lower; });
            },
            all: function () {
                return entries.map(function (h) { return { key: h.key, value: h.value }; });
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
    }

    var __reqInput = __input.request || { method: "GET", url: "", headers: [], body: { raw: "" } };
    var __reqHeaders = __makeHeaders(__reqInput.headers);
    var __request = {
        method: String(__reqInput.method || "GET"),
        url: String(__reqInput.url || ""),
        headers: __reqHeaders,
        body: { raw: String((__reqInput.body && __reqInput.body.raw) || "") }
    };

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

    var __response = undefined;
    if (__input.response) {
        var r = __input.response;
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

        __response = {
            code: r.code,
            status: r.status,
            responseTime: r.responseTime,
            responseSize: r.responseSize,
            headers: respHeaders,
            text: function () { return respBodyText; },
            json: parseJson,
            to: responseTo
        };

        globalThis.responseBody = respBodyText;
        globalThis.responseCode = { code: r.code, name: r.status, detail: r.status };
    }

    globalThis.pm = {
        environment: __envStore,
        collectionVariables: __envStore,
        globals: __envStore,
        variables: __variablesStore,
        request: __request,
        response: __response,
        test: function (name, fn) {
            var testName = String(name == null ? "Unnamed test" : name);
            try {
                fn();
                __tests.push({ name: testName, passed: true, error: null });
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
                url: String(__request.url == null ? "" : __request.url),
                headers: __reqHeaders.__snapshot(),
                body: { raw: String((__request.body && __request.body.raw) == null ? "" : __request.body.raw) }
            },
            error: errMsg || null
        });
    };
})();
"#;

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

fn execute_script_inner(script: &str, input_json: Value) -> JsOutput {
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

    if let Err(err) = context.eval(Source::from_bytes(PM_BOOTSTRAP.as_bytes())) {
        return JsOutput {
            error: Some(format!("Script bootstrap error: {err}")),
            ..Default::default()
        };
    }

    let script_err = context
        .eval(Source::from_bytes(script.as_bytes()))
        .err()
        .map(|e| e.to_string());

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
        "params": build_params_map(params, param_values),
        "locals": {},
        "request": initial_req,
        "response": Value::Null,
    });

    let out = execute_script_inner(script, input);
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

    let out = execute_script_inner(script, input);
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
}
