use crate::{Headers, Info, Reply, ToolDef, handle};
use serde_json::{Value, json};

const MODERN: &str = "io.modelcontextprotocol/protocolVersion";

fn info() -> Info {
    Info {
        name: "deckard".into(),
        version: "0.1.0".into(),
        instructions: "Call get_project first.".into(),
        tools: vec![ToolDef {
            name: "echo",
            description: "Says it back",
            schema: json!({"type": "object", "properties": {"text": {"type": "string"}}}),
        }],
    }
}

/// The reply to `body`, with a tool that answers `{"said": <args>}` (or fails on "boom").
fn ask_with(body: &str, headers: &Headers, calls: &mut Vec<String>) -> Reply {
    handle(&info(), headers, body, &mut |tool, args| {
        calls.push(tool.to_string());
        if args.get("text") == Some(&json!("boom")) { Err("it broke".into()) } else { Ok(json!({"said": args})) }
    })
}

fn ask(body: Value) -> Value {
    let r = ask_with(&body.to_string(), &Headers::default(), &mut Vec::new());
    serde_json::from_str(&r.body.expect("an answer")).unwrap()
}

fn modern_headers(method: &str, name: Option<&str>) -> Headers {
    Headers { version: Some("2026-07-28".into()), method: Some(method.into()), name: name.map(str::to_string) }
}

#[test]
fn initialize_reports_tools_capability_and_instructions() {
    let a = ask(
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}}),
    );
    assert_eq!(a["id"], 1);
    let r = &a["result"];
    assert_eq!(r["serverInfo"]["name"], "deckard");
    assert_eq!(r["serverInfo"]["version"], "0.1.0");
    assert!(r["capabilities"]["tools"].is_object());
    assert_eq!(r["instructions"], "Call get_project first.");
    assert_eq!(r["protocolVersion"], "2025-11-25");
}

#[test]
fn initialize_answers_an_older_version_it_knows_with_the_same() {
    let a = ask(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}));
    assert_eq!(a["result"]["protocolVersion"], "2025-06-18");
}

#[test]
fn initialize_answers_an_unknown_version_with_its_latest_legacy_one() {
    let a = ask(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "1999-01-01"}}));
    assert_eq!(a["result"]["protocolVersion"], "2025-11-25");
}

#[test]
fn initialized_notification_has_no_answer() {
    let r = ask_with(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(), &Headers::default(), &mut Vec::new());
    assert_eq!((r.status, r.body), (202, None));
}

#[test]
fn ping_answers_empty_result() {
    let a = ask(json!({"jsonrpc": "2.0", "id": "p", "method": "ping"}));
    assert_eq!(a, json!({"jsonrpc": "2.0", "id": "p", "result": {}}));
}

#[test]
fn tools_list_names_every_tool_with_its_schema() {
    let a = ask(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
    let tools = a["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], "echo");
    assert_eq!(tools[0]["description"], "Says it back");
    assert_eq!(tools[0]["inputSchema"], info().tools[0].schema);
    assert!(a["result"].get("resultType").is_none(), "the legacy era has no resultType");
}

#[test]
fn tools_call_ok_wraps_json_as_text_content() {
    let a = ask(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "echo", "arguments": {"text": "hi"}}}));
    let c = &a["result"]["content"][0];
    assert_eq!(c["type"], "text");
    let back: Value = serde_json::from_str(c["text"].as_str().unwrap()).unwrap();
    assert_eq!(back, json!({"said": {"text": "hi"}}));
    assert_ne!(a["result"]["isError"], true);
}

#[test]
fn tools_call_without_arguments_passes_an_empty_object() {
    let a = ask(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "echo"}}));
    let back: Value = serde_json::from_str(a["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(back, json!({"said": {}}));
}

#[test]
fn tools_call_err_is_an_error_result_not_a_protocol_error() {
    let a = ask(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "echo", "arguments": {"text": "boom"}}}));
    assert_eq!(a["result"]["isError"], true);
    assert_eq!(a["result"]["content"][0]["text"], "it broke");
    assert!(a.get("error").is_none());
}

#[test]
fn unknown_tool_is_invalid_params_and_nothing_runs() {
    let mut calls = Vec::new();
    let r = ask_with(
        &json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "x"}}).to_string(),
        &Headers::default(),
        &mut calls,
    );
    let a: Value = serde_json::from_str(&r.body.unwrap()).unwrap();
    assert_eq!(a["error"]["code"], -32602);
    assert_eq!(a["error"]["message"], "Unknown tool: x");
    assert!(calls.is_empty());
}

#[test]
fn unknown_method_is_method_not_found() {
    let a = ask(json!({"jsonrpc": "2.0", "id": 4, "method": "resources/list"}));
    assert_eq!(a["error"]["code"], -32601);
    assert_eq!(a["id"], 4);
}

#[test]
fn unknown_notification_has_no_answer() {
    let r = ask_with(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled"}).to_string(), &Headers::default(), &mut Vec::new());
    assert_eq!((r.status, r.body), (202, None));
}

#[test]
fn invalid_json_is_parse_error() {
    let r = ask_with("{not json", &Headers::default(), &mut Vec::new());
    let a: Value = serde_json::from_str(&r.body.unwrap()).unwrap();
    assert_eq!(a["error"]["code"], -32700);
    assert!(a["id"].is_null());
    assert_eq!(r.status, 400);
}

#[test]
fn batch_array_is_invalid_request() {
    let r = ask_with(&json!([{"jsonrpc": "2.0", "id": 1, "method": "ping"}]).to_string(), &Headers::default(), &mut Vec::new());
    let a: Value = serde_json::from_str(&r.body.unwrap()).unwrap();
    assert_eq!(a["error"]["code"], -32600);
}

// The stateless era (2026-07-28): the version rides in each request's `_meta`.

fn modern(method: &str, mut params: Value) -> Value {
    params["_meta"] = json!({MODERN: "2026-07-28", "io.modelcontextprotocol/clientCapabilities": {}});
    json!({"jsonrpc": "2.0", "id": 9, "method": method, "params": params})
}

fn ask_modern(method: &str, params: Value) -> (u16, Value) {
    let name = params.get("name").and_then(Value::as_str).map(str::to_string);
    let r = ask_with(&modern(method, params).to_string(), &modern_headers(method, name.as_deref()), &mut Vec::new());
    (r.status, serde_json::from_str(&r.body.unwrap()).unwrap())
}

#[test]
fn discover_reports_the_server_for_stateless_clients() {
    let (status, a) = ask_modern("server/discover", json!({}));
    assert_eq!(status, 200);
    let r = &a["result"];
    assert_eq!(r["resultType"], "complete");
    assert!(r["supportedVersions"].as_array().unwrap().contains(&json!("2026-07-28")));
    assert!(r["capabilities"]["tools"].is_object());
    assert_eq!(r["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "deckard");
    assert_eq!(r["instructions"], "Call get_project first.");
}

#[test]
fn stateless_results_carry_result_type() {
    let (_, list) = ask_modern("tools/list", json!({}));
    assert_eq!(list["result"]["resultType"], "complete");
    assert_eq!(list["result"]["tools"][0]["name"], "echo");
    let (_, call) = ask_modern("tools/call", json!({"name": "echo", "arguments": {"text": "hi"}}));
    assert_eq!(call["result"]["resultType"], "complete");
    assert_eq!(call["result"]["isError"], false);
    let (_, bad) = ask_modern("tools/call", json!({"name": "echo", "arguments": {"text": "boom"}}));
    assert_eq!(bad["result"]["resultType"], "complete");
    assert_eq!(bad["result"]["isError"], true);
}

#[test]
fn stateless_unsupported_version_is_refused_with_the_supported_ones() {
    let body = json!({"jsonrpc": "2.0", "id": 9, "method": "tools/list", "params": {"_meta": {MODERN: "1900-01-01"}}});
    let h = Headers { version: Some("1900-01-01".into()), method: Some("tools/list".into()), name: None };
    let r = ask_with(&body.to_string(), &h, &mut Vec::new());
    let a: Value = serde_json::from_str(&r.body.unwrap()).unwrap();
    assert_eq!(r.status, 400);
    assert_eq!(a["error"]["code"], -32022);
    assert_eq!(a["error"]["data"]["requested"], "1900-01-01");
    assert!(a["error"]["data"]["supported"].as_array().unwrap().contains(&json!("2026-07-28")));
}

#[test]
fn stateless_header_mismatch_is_refused_and_nothing_runs() {
    let body = modern("tools/call", json!({"name": "echo"})).to_string();
    for h in [
        Headers::default(),
        Headers { version: Some("2025-11-25".into()), ..modern_headers("tools/call", Some("echo")) },
        modern_headers("tools/list", Some("echo")),
        modern_headers("tools/call", None),
        modern_headers("tools/call", Some("other")),
    ] {
        let mut calls = Vec::new();
        let r = ask_with(&body, &h, &mut calls);
        let a: Value = serde_json::from_str(&r.body.unwrap()).unwrap();
        assert_eq!((r.status, &a["error"]["code"]), (400, &json!(-32020)), "{h:?}");
        assert!(calls.is_empty());
    }
}
