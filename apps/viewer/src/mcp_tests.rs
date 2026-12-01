//! The MCP server in the app: the tools, run as the server's thread would ask for them.

use crate::{App, PPQ, settings};
use serde_json::{Value, json};
use std::sync::mpsc;

/// The app with no project open (and none of the user's settings).
pub(crate) fn empty() -> App {
    App { settings: settings::Settings::default(), model: "M3".into(), follow: true, grid: PPQ / 4, prop_set: 1, ..Default::default() }
}

/// The app on a new project: one group of 16 empty sounds, one pattern, one scene.
pub(crate) fn blank() -> App {
    let mut app = empty();
    app.new_project();
    app
}

fn call(app: &mut App, tool: &str, args: Value) -> Value {
    app.mcp_call(tool, &args).unwrap_or_else(|e| panic!("{tool}: {e}"))
}

#[test]
fn settings_round_trip_mcp() {
    let d = settings::Settings::default();
    assert_eq!((d.mcp_enabled, d.mcp_port), (false, 7391));
    let s = settings::Settings { mcp_enabled: true, mcp_port: 9000, ..settings::Settings::default() };
    let back = settings::Settings::parse(&s.to_text());
    assert_eq!((back.mcp_enabled, back.mcp_port), (true, 9000));
}

#[test]
fn get_project_describes_a_new_project() {
    let mut app = blank();
    let p = call(&mut app, "get_project", json!({}));
    assert_eq!(p["open"], true);
    assert_eq!(p["ticks_per_quarter"], 960);
    assert!(p["tempo"].as_f64().unwrap() > 0.0);
    assert_eq!(p["time_signature"], "4/4");
    let groups = p["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0]["index"], 0);
    assert_eq!(groups[0]["label"], "A1");
    assert_eq!(groups[0]["sounds"].as_array().unwrap().len(), 16);
    assert_eq!(groups[0]["sounds"][3]["index"], 3);
    assert!(groups[0]["patterns"].is_array());
    assert_eq!(groups[0]["level_db"], 0.0);
    assert_eq!(p["scenes"].as_array().unwrap().len(), 1);
    for k in ["group", "sound", "pattern", "scene"] {
        assert!(p["focus"][k].is_u64(), "focus.{k}");
    }
    assert_eq!(p["transport"]["playing"], false);
}

#[test]
fn get_project_with_no_project_says_so() {
    assert_eq!(call(&mut empty(), "get_project", json!({})), json!({"open": false}));
}

#[test]
fn a_tool_that_needs_a_project_says_none_is_open() {
    assert_eq!(crate::mcp_tools::doc(&empty()).err(), Some("no project is open".to_string()));
}

#[test]
fn unknown_tool_is_an_error() {
    assert_eq!(blank().mcp_call("nope", &json!({})), Err("no tool named \"nope\"".into()));
}

#[test]
fn every_tool_has_an_object_schema_and_a_description() {
    for t in crate::mcp_tools::tools() {
        assert_eq!((t.schema)()["type"], "object", "{}", t.name);
        assert!(t.description.len() > 20, "{}", t.name);
    }
}

fn queue(app: &mut App, tool: &str, args: Value) -> mpsc::Receiver<Result<Value, String>> {
    let (reply, answer) = mpsc::channel();
    app.mcp.queue_for_test(deckard_mcp::Request { tool: tool.into(), args, reply });
    answer
}

#[test]
fn poll_answers_a_queued_request() {
    let mut app = blank();
    let answer = queue(&mut app, "get_project", json!({}));
    app.mcp_poll(&eframe::egui::Context::default());
    assert_eq!(answer.try_recv().unwrap().unwrap()["open"], true);
}

#[test]
fn poll_survives_a_dropped_reply() {
    let mut app = blank();
    drop(queue(&mut app, "get_project", json!({})));
    let after = queue(&mut app, "get_project", json!({}));
    app.mcp_poll(&eframe::egui::Context::default());
    assert!(after.try_recv().unwrap().is_ok(), "the request after the abandoned one is answered");
}

#[test]
fn poll_starts_and_stops_the_server_with_the_setting() {
    let mut app = blank();
    let ctx = eframe::egui::Context::default();
    app.settings.mcp_port = 0;
    app.mcp_poll(&ctx);
    assert_eq!(app.mcp.port(), None, "off until switched on");
    app.settings.mcp_enabled = true;
    app.mcp_poll(&ctx);
    let port = app.mcp.port().expect("listening");
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_ok());
    app.settings.mcp_enabled = false;
    app.mcp_poll(&ctx);
    assert_eq!(app.mcp.port(), None);
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());
}
