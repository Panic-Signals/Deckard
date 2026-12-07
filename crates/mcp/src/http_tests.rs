use crate::{Info, MAX_BODY, Request, Server};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

fn info() -> Info {
    Info {
        name: "deckard".into(),
        version: "0".into(),
        instructions: String::new(),
        tools: vec![crate::ToolDef { name: "echo", description: "", schema: json!({"type": "object"}) }],
    }
}

fn half_minute(_: &str) -> Duration {
    Duration::from_secs(30)
}

fn briefly(_: &str) -> Duration {
    Duration::from_millis(50)
}

/// A server on a free port whose tools answer `{"echo": <tool>}`, and how often it woke the app.
fn serving(limit: fn(&str) -> Duration, answer: bool) -> (Server, Arc<AtomicUsize>, Option<mpsc::Receiver<Request>>) {
    let woken = Arc::new(AtomicUsize::new(0));
    let w = woken.clone();
    let (server, requests) = Server::start(
        0,
        info(),
        Arc::new(move || {
            w.fetch_add(1, Ordering::SeqCst);
        }),
        limit,
    )
    .unwrap();
    if !answer {
        return (server, woken, Some(requests));
    }
    std::thread::spawn(move || {
        for r in requests {
            let _ = r.reply.send(Ok(json!({"echo": r.tool})));
        }
    });
    (server, woken, None)
}

/// One HTTP exchange: the status and the body.
fn http(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> (u16, String) {
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let mut head =
        format!("{method} {path} HTTP/1.0\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n", body.len());
    for (k, v) in headers {
        head += &format!("{k}: {v}\r\n");
    }
    head += "\r\n";
    s.write_all(head.as_bytes()).unwrap();
    // (The server may answer and close before a large body is all sent.)
    let _ = s.write_all(body);
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let text = String::from_utf8_lossy(&out).to_string();
    let status = text.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    (status, text.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default())
}

fn call(tool: &str) -> Vec<u8> {
    json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool}}).to_string().into_bytes()
}

#[test]
fn post_tools_call_reaches_the_handler_and_returns_its_answer() {
    let (server, woken, _) = serving(half_minute, true);
    let (status, body) = http(server.port(), "POST", "/mcp", &[], &call("echo"));
    assert_eq!(status, 200);
    let a: Value = serde_json::from_str(&body).unwrap();
    let said: Value = serde_json::from_str(a["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(said, json!({"echo": "echo"}));
    assert_eq!(woken.load(Ordering::SeqCst), 1);
}

#[test]
fn a_notification_is_202_with_no_body() {
    let (server, ..) = serving(half_minute, true);
    let body = json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string();
    assert_eq!(http(server.port(), "POST", "/mcp", &[], body.as_bytes()), (202, String::new()));
}

#[test]
fn get_is_405() {
    let (server, ..) = serving(half_minute, true);
    assert_eq!(http(server.port(), "GET", "/mcp", &[], b"").0, 405);
}

#[test]
fn other_paths_are_404() {
    let (server, ..) = serving(half_minute, true);
    assert_eq!(http(server.port(), "POST", "/", &[], &call("echo")).0, 404);
}

#[test]
fn foreign_origin_is_403() {
    let (server, ..) = serving(half_minute, true);
    assert_eq!(http(server.port(), "POST", "/mcp", &[("Origin", "https://example.com")], &call("echo")).0, 403);
    assert_eq!(http(server.port(), "POST", "/mcp", &[("Origin", "http://localhost.example.com")], &call("echo")).0, 403);
    for ok in ["http://localhost:3000", "http://127.0.0.1:1", "http://localhost", "http://[::1]:8080"] {
        assert_eq!(http(server.port(), "POST", "/mcp", &[("Origin", ok)], &call("echo")).0, 200, "{ok}");
    }
}

#[test]
fn oversized_body_is_413() {
    let (server, woken, _) = serving(half_minute, true);
    let big = vec![b' '; MAX_BODY + 1];
    assert_eq!(http(server.port(), "POST", "/mcp", &[], &big).0, 413);
    assert_eq!(woken.load(Ordering::SeqCst), 0);
}

#[test]
fn invalid_json_gets_a_parse_error_and_the_server_keeps_serving() {
    let (server, ..) = serving(half_minute, true);
    let (status, body) = http(server.port(), "POST", "/mcp", &[], b"{nope");
    assert_eq!(status, 400);
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["error"]["code"], -32700);
    assert_eq!(http(server.port(), "POST", "/mcp", &[], &call("echo")).0, 200);
}

#[test]
fn stateless_headers_reach_the_protocol() {
    let (server, ..) = serving(half_minute, true);
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {"_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}}})
        .to_string();
    assert_eq!(http(server.port(), "POST", "/mcp", &[], body.as_bytes()).0, 400, "no headers: a mismatch");
    let h = [("MCP-Protocol-Version", "2026-07-28"), ("Mcp-Method", "tools/list")];
    let (status, answer) = http(server.port(), "POST", "/mcp", &h, body.as_bytes());
    assert_eq!(status, 200);
    assert_eq!(serde_json::from_str::<Value>(&answer).unwrap()["result"]["resultType"], "complete");
}

fn error_text(body: &str) -> String {
    let a: Value = serde_json::from_str(body).unwrap();
    assert_eq!(a["result"]["isError"], true, "{body}");
    a["result"]["content"][0]["text"].as_str().unwrap().to_string()
}

#[test]
fn a_call_not_taken_in_time_is_an_error_and_can_no_longer_be_run() {
    let (server, _, requests) = serving(briefly, false);
    let (status, body) = http(server.port(), "POST", "/mcp", &[], &call("echo"));
    assert_eq!(status, 200);
    assert_eq!(error_text(&body), crate::NOT_IN_TIME);
    // The app gets to it late: it must not run it (the client may have sent it again).
    let late = requests.unwrap().try_recv().expect("still queued");
    assert!(!late.claim());
}

#[test]
fn a_call_the_app_has_taken_is_waited_for_past_the_limit() {
    let (server, _, requests) = serving(briefly, false);
    let port = server.port();
    let client = std::thread::spawn(move || http(port, "POST", "/mcp", &[], &call("echo")));
    let r = requests.unwrap().recv_timeout(Duration::from_secs(5)).unwrap();
    // (Taken at once in the app; here, as soon as the test's thread gets to it.)
    if r.claim() {
        std::thread::sleep(Duration::from_millis(300));
        r.reply.send(Ok(json!({"done": true}))).unwrap();
        let (_, body) = client.join().unwrap();
        assert!(body.contains("done"), "{body}");
        assert!(!r.claim(), "taken once");
    } else {
        assert_eq!(error_text(&client.join().unwrap().1), crate::NOT_IN_TIME);
    }
}

#[test]
fn a_slow_call_does_not_hold_up_another_request() {
    let (server, _, _requests) = serving(|_| Duration::from_secs(5), false);
    let port = server.port();
    let slow = std::thread::spawn(move || http(port, "POST", "/mcp", &[], &call("echo")));
    std::thread::sleep(Duration::from_millis(100));
    let start = std::time::Instant::now();
    let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}).to_string();
    assert_eq!(http(port, "POST", "/mcp", &[], list.as_bytes()).0, 200);
    assert!(start.elapsed() < Duration::from_secs(2));
    drop(server);
    // Stopping the server ends the wait.
    let (_, body) = slow.join().unwrap();
    assert!(body.contains("isError"), "{body}");
}

#[test]
fn dropping_the_server_frees_the_port() {
    let (server, ..) = serving(half_minute, true);
    let port = server.port();
    drop(server);
    assert!(std::net::TcpListener::bind(("127.0.0.1", port)).is_ok());
}

#[test]
fn port_in_use_is_an_error() {
    let (server, ..) = serving(half_minute, true);
    let e = Server::start(server.port(), info(), Arc::new(|| ()), half_minute).err().expect("the port is taken");
    assert_eq!(e.kind(), std::io::ErrorKind::AddrInUse);
}

#[test]
fn it_listens_on_this_machine_only() {
    let (server, ..) = serving(half_minute, true);
    assert!(server.address().ip().is_loopback());
}
