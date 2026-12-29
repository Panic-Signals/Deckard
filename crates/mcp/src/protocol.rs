//! MCP's messages (JSON-RPC 2.0), as pure functions: one HTTP body in, one out.
//!
//! Two eras of the specification are served, chosen by how a request opens:
//! - legacy (2025-11-25 and before): `initialize`, then requests with no version in them;
//! - stateless (2026-07-28): every request carries its version in `params._meta`, the
//!   server describes itself in `server/discover`, and every result has a `resultType`.

use serde_json::{Value, json};

/// The stateless era's versions served, latest first.
pub const STATELESS: &[&str] = &["2026-07-28"];
/// The legacy era's, latest first.
pub const LEGACY: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26"];

const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_SERVER: &str = "io.modelcontextprotocol/serverInfo";

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const HEADER_MISMATCH: i64 = -32020;
const UNSUPPORTED_VERSION: i64 = -32022;

/// A tool as the client is told of it.
#[derive(Debug, Clone)]
pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    /// The JSON Schema of its arguments (an object schema).
    pub schema: Value,
}

/// What the server says of itself.
#[derive(Debug, Clone)]
pub struct Info {
    pub name: String,
    pub version: String,
    /// How to use the tools, for the client's model.
    pub instructions: String,
    pub tools: Vec<ToolDef>,
}

/// The request's MCP headers (the stateless era's must agree with its body).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Headers {
    /// `MCP-Protocol-Version`
    pub version: Option<String>,
    /// `Mcp-Method`
    pub method: Option<String>,
    /// `Mcp-Name`
    pub name: Option<String>,
}

/// The HTTP answer: its status, and its JSON body (none: 202, a notification taken).
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub status: u16,
    pub body: Option<String>,
}

fn error(status: u16, id: Value, code: i64, message: &str, data: Option<Value>) -> Reply {
    let mut e = json!({"code": code, "message": message});
    if let Some(d) = data {
        e["data"] = d;
    }
    Reply { status, body: Some(json!({"jsonrpc": "2.0", "id": id, "error": e}).to_string()) }
}

/// Answer one HTTP body. `call` runs a tool: `Ok` is its JSON result, `Err` its error
/// text (which the client's model reads, to correct itself).
pub fn handle(info: &Info, headers: &Headers, body: &str, call: &mut dyn FnMut(&str, Value) -> Result<Value, String>) -> Reply {
    let Ok(msg) = serde_json::from_str::<Value>(body) else {
        return error(400, Value::Null, PARSE_ERROR, "Parse error", None);
    };
    let Some(method) = msg.get("method").and_then(Value::as_str) else {
        // A batch (no longer allowed), a response (the server asks nothing), or not a message.
        return error(400, msg.get("id").cloned().unwrap_or(Value::Null), INVALID_REQUEST, "Invalid request", None);
    };
    let Some(id) = msg.get("id").filter(|i| !i.is_null()).cloned() else {
        return Reply { status: 202, body: None };
    };
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
    let tool = params.get("name").and_then(Value::as_str);
    let stateless = params.get("_meta").and_then(|m| m.get(META_VERSION)).and_then(Value::as_str);
    if let Some(version) = stateless {
        if !STATELESS.contains(&version) {
            let data = json!({"supported": STATELESS, "requested": version});
            return error(400, id, UNSUPPORTED_VERSION, "Unsupported protocol version", Some(data));
        }
        let named = method != "tools/call" || (tool.is_some() && headers.name.as_deref() == tool);
        if headers.version.as_deref() != Some(version) || headers.method.as_deref() != Some(method) || !named {
            return error(400, id, HEADER_MISMATCH, "The MCP headers don't match the request", None);
        }
    }
    let mut result = match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let version = LEGACY.iter().find(|v| **v == asked).unwrap_or(&LEGACY[0]);
            json!({
                "protocolVersion": version,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": info.name, "version": info.version},
                "instructions": info.instructions,
            })
        }
        "server/discover" => json!({
            "supportedVersions": STATELESS,
            "capabilities": {"tools": {}},
            "_meta": {META_SERVER: {"name": info.name, "version": info.version}},
            "instructions": info.instructions,
        }),
        "ping" => json!({}),
        "tools/list" => {
            let tools: Vec<Value> =
                info.tools.iter().map(|t| json!({"name": t.name, "description": t.description, "inputSchema": t.schema})).collect();
            json!({"tools": tools})
        }
        "tools/call" => {
            let Some(name) = tool.filter(|n| info.tools.iter().any(|t| t.name == *n)) else {
                return error(200, id, INVALID_PARAMS, &format!("Unknown tool: {}", tool.unwrap_or("")), None);
            };
            let args = params.get("arguments").filter(|a| !a.is_null()).cloned().unwrap_or_else(|| json!({}));
            let (text, failed) = match call(name, args) {
                Ok(v) => (serde_json::to_string_pretty(&v).unwrap_or_default(), false),
                Err(e) => (e, true),
            };
            json!({"content": [{"type": "text", "text": text}], "isError": failed})
        }
        _ => return error(200, id, METHOD_NOT_FOUND, &format!("Method not found: {method}"), None),
    };
    if stateless.is_some() {
        result["resultType"] = json!("complete");
    }
    Reply { status: 200, body: Some(json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()) }
}
