//! The MCP server in the app (docs/superpowers/specs/2026-12-01-mcp-server-design.md):
//! an AI client reads and changes the open project through tools. The listener
//! (`deckard_mcp`) runs on its own threads; each tool call it takes is queued, and run
//! here on the UI thread, once per frame, by the function the UI calls for that action.
//! So what a client changes shows at once, plays at once and is undone by Undo.

use crate::App;
use crate::export::Offline;
use crate::mcp_tools::export::{self, Begun};
use deckard_mcp::{Info, Request, Server, ToolDef};
use eframe::egui;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::Duration;

/// The port the server listens on unless Preferences says another.
pub const DEFAULT_PORT: u16 = 7391;

/// How long the listener waits for the app to answer a tool call, and an export.
const CALL_LIMIT: Duration = Duration::from_secs(30);
pub(crate) const EXPORT_LIMIT: Duration = Duration::from_secs(600);

/// What the client's model is told about using the tools.
pub(crate) const INSTRUCTIONS: &str = "\
DECKARD is a groovebox app (a Maschine-style sequencer) with a project open. These tools read and change that project while it runs: the user hears and sees every change at once.

- Call get_project first: it lists the groups, their sounds and patterns, the scenes, the tempo and what the user has focused in the app.
- Groups, sounds, patterns, scenes and chain slots are numbered from 0. The user calls them by label or name (\"group A1\", \"Pattern 3\", \"the bass\"): match those against get_project.
- When the user doesn't say which group, sound or pattern they mean, use the focused one if that is plainly what they mean. Otherwise ask them before changing anything.
- Unless told to change a pattern in place, duplicate it and change the copy.
- Each tool call is one step of the app's Undo. Say what you changed, so the user knows what Undo will take back.
- Time is in ticks, 960 per quarter note (3840 per 4/4 bar). Pitch is a MIDI note number (60 = C3), velocity 1-127.
- An instrument or effect's knobs are set by field name with the stored value, mostly 0..1: read get_chain for each knob's range and the text the app shows for its value, set it, and read the text that comes back to check you got what you meant.
- A tool that returns an error has changed nothing: read the message, correct the call and try again.";

/// The server's state: the listener when it runs, and the calls waiting to be run.
#[derive(Default)]
pub struct Mcp {
    server: Option<Server>,
    requests: Option<mpsc::Receiver<Request>>,
    /// The port asked for when the server was last started or stopped (none: off).
    wanted: Option<u16>,
    /// Why it couldn't start, for Preferences.
    error: Option<String>,
    /// An export rendering for a client: the job, what to tell of it, and where the
    /// answer goes when it ends.
    export: Option<(Offline<Vec<PathBuf>>, Vec<String>, mpsc::Sender<Result<Value, String>>)>,
    #[cfg(test)]
    test_requests: Option<mpsc::Sender<Request>>,
}

impl Mcp {
    /// The port it is listening on, when it is.
    #[cfg(test)]
    pub fn port(&self) -> Option<u16> {
        self.server.as_ref().map(Server::port)
    }

    /// Why the server isn't running though it is switched on.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Whether an export asked for by a client is rendering.
    pub fn exporting(&self) -> bool {
        self.export.is_some()
    }

    /// As when a client's export is rendering (its answer goes nowhere).
    #[cfg(test)]
    pub(crate) fn set_export_for_test(&mut self, job: Offline<Vec<PathBuf>>) {
        self.export = Some((job, Vec::new(), mpsc::channel().0));
    }

    /// Queue a call as the listener would.
    #[cfg(test)]
    pub(crate) fn queue_for_test(&mut self, r: Request) {
        if self.test_requests.is_none() {
            let (tx, rx) = mpsc::channel();
            (self.test_requests, self.requests) = (Some(tx), Some(rx));
        }
        self.test_requests.as_ref().expect("made above").send(r).expect("the app holds the other end");
    }

    /// Start or stop the listener to match the setting (`want`: the port, when on).
    fn follow_setting(&mut self, want: Option<u16>, ctx: &egui::Context) {
        if self.wanted == want {
            return;
        }
        self.wanted = want;
        (self.server, self.requests, self.error) = (None, None, None);
        let Some(port) = want else { return };
        let ctx = ctx.clone();
        let wake = Arc::new(move || ctx.request_repaint());
        let limit = |tool: &str| if tool == "export" { EXPORT_LIMIT } else { CALL_LIMIT };
        match Server::start(port, info(), wake, limit) {
            Ok((server, requests)) => (self.server, self.requests) = (Some(server), Some(requests)),
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                self.error = Some(format!("Port {port} is in use by another program. Pick another port."))
            }
            Err(e) => self.error = Some(format!("Can't listen on port {port}: {e}")),
        }
    }
}

/// Where a client connects to.
pub(crate) fn url(port: u16) -> String {
    format!("http://127.0.0.1:{port}/mcp")
}

/// The command that adds the server to Claude Code.
pub(crate) fn claude_command(port: u16) -> String {
    format!("claude mcp add --transport http deckard {}", url(port))
}

fn info() -> Info {
    let tools = crate::mcp_tools::tools().iter().map(|t| ToolDef { name: t.name, description: t.description, schema: (t.schema)() });
    Info { name: "deckard".into(), version: env!("CARGO_PKG_VERSION").into(), instructions: INSTRUCTIONS.into(), tools: tools.collect() }
}

impl App {
    /// Once a frame: keep the server as the setting says, and run the calls that came in.
    pub(crate) fn mcp_poll(&mut self, ctx: &egui::Context) {
        let want = self.settings.mcp_enabled.then_some(self.settings.mcp_port);
        self.mcp.follow_setting(want, ctx);
        let waiting: Vec<Request> = self.mcp.requests.as_ref().map_or(Vec::new(), |r| r.try_iter().collect());
        for r in waiting {
            // A call the client was told wasn't made (it waited too long) must not be made
            // now: it may have sent it again.
            if !r.claim() {
                continue;
            }
            // An export renders in the background, and is answered when it ends.
            if r.tool == "export" {
                match export::begin(self, &r.args) {
                    Ok(Begun::Rendering(job, warnings)) => self.mcp.export = Some((job, warnings, r.reply)),
                    Ok(Begun::Done(v)) => drop(r.reply.send(Ok(v))),
                    Err(e) => drop(r.reply.send(Err(e))),
                }
                continue;
            }
            let result = self.mcp_call(&r.tool, &r.args);
            // (The client may have given up waiting: the call was still made.)
            let _ = r.reply.send(result);
        }
        if let Some((job, ..)) = &self.mcp.export {
            match job.poll() {
                Some(result) => {
                    let (_, warnings, reply) = self.mcp.export.take().expect("checked above");
                    self.status = match &result {
                        Ok(files) => format!("MCP: exported {} file(s)", files.len()),
                        Err(e) => format!("MCP: can't export: {e}"),
                    };
                    let _ = reply.send(export::rendered(result, &warnings));
                }
                None => ctx.request_repaint_after(Duration::from_millis(100)),
            }
        }
    }

    /// Run a tool. An error has changed nothing, and says what to correct.
    pub(crate) fn mcp_call(&mut self, tool: &str, args: &Value) -> Result<Value, String> {
        let t = crate::mcp_tools::tools().iter().find(|t| t.name == tool).ok_or_else(|| format!("no tool named \"{tool}\""))?;
        let result = (t.run)(self, args)?;
        if let Some(label) = t.label {
            self.status = format!("MCP: {label}");
        }
        Ok(result)
    }
}

impl App {
    /// Preferences ▸ General: the server's switch (off until the user switches it on),
    /// its port, whether it runs, and how to use it.
    pub(crate) fn mcp_preferences(&mut self, ui: &mut egui::Ui) {
        let wrapped = |ui: &mut egui::Ui, text: egui::RichText| ui.add(egui::Label::new(text).wrap());
        ui.add_space(12.0);
        ui.separator();
        ui.label(egui::RichText::new("AI control (MCP)").strong());
        wrapped(
            ui,
            egui::RichText::new(
                "An AI assistant that speaks MCP (Claude and others) can read and change the open project while you work: write notes, add effects, export. It is off until you switch it on, and only programs on this computer can reach it.",
            )
            .weak(),
        );
        ui.checkbox(&mut self.settings.mcp_enabled, "Let AI assistants control DECKARD (MCP server)");
        ui.horizontal(|ui| {
            ui.label("Port");
            ui.add(egui::DragValue::new(&mut self.settings.mcp_port).range(1024..=65535).speed(1.0));
        });
        let port = self.settings.mcp_port;
        let on = self.settings.mcp_enabled;
        let error = self.mcp.error().filter(|_| on).map(str::to_string);
        match &error {
            Some(e) => wrapped(ui, egui::RichText::new(e).color(egui::Color32::from_rgb(0xff, 0x80, 0x60))),
            None if on => ui.label(format!("On: listening on this computer, port {port}")),
            None => ui.label("Off"),
        };

        ui.add_space(8.0);
        ui.label(egui::RichText::new("How to use it").strong());
        ui.label("1. Switch it on above.");
        if on && error.is_none() {
            ui.label("2. Connect your assistant, once:");
            for (what, text, hint) in [
                ("Claude Code", claude_command(port), "Copy the command, and run it in a terminal"),
                ("Other assistants", url(port), "Copy the address, and add it as an MCP server (HTTP) in the assistant's settings"),
            ] {
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    ui.label(what);
                    ui.add(egui::Label::new(egui::RichText::new(&text).monospace()).wrap());
                    if ui.button("Copy").on_hover_text(hint).clicked() {
                        ui.ctx().copy_text(text.clone());
                    }
                });
            }
        } else {
            wrapped(ui, "2. Connect your assistant. The address and the command to copy show here once it is on.".into());
        }
        ui.label("3. With a project open, ask the assistant for what you want:");
        for ask in [
            "“Copy pattern 1 and add a fill at the end.”",
            "“Add a compressor and a delay to group A1, for a dub sound.”",
            "“Make the bass line in pattern 2 busier.”",
            "“Export every group as audio, to open in another program.”",
        ] {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.label(egui::RichText::new(ask).italics());
            });
        }
        wrapped(
            ui,
            egui::RichText::new(
                "What the assistant changes shows at once, and each change is one step of Undo. Switch this off when you aren't using it.",
            )
            .weak(),
        );
    }
}
