//! The listener: MCP's Streamable HTTP transport on this machine only, answering in
//! plain JSON (no event streams). Each tool call is handed to the app down a channel,
//! and the request's thread waits for the app's reply.

use crate::protocol::{Headers, Info, Reply, handle};
use serde_json::Value;
use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// The largest request body taken.
pub const MAX_BODY: usize = 4 * 1024 * 1024;

/// How often a waiting thread looks whether the server has stopped.
const LOOK: Duration = Duration::from_millis(50);

/// A tool call for the app to run, and where its result goes.
pub struct Request {
    pub tool: String,
    pub args: Value,
    pub reply: mpsc::Sender<Result<Value, String>>,
}

/// The running listener. Dropping it stops listening and frees the port.
pub struct Server {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

struct Shared {
    info: Info,
    requests: mpsc::Sender<Request>,
    wake: Arc<dyn Fn() + Send + Sync>,
    limit: fn(&str) -> Duration,
    stop: Arc<AtomicBool>,
}

impl Server {
    /// Listen on 127.0.0.1:`port` (0: any free port). `wake` is called after each tool
    /// call is queued, so the app looks at the channel. `limit`: how long a call of the
    /// named tool waits for the app's reply.
    pub fn start(
        port: u16,
        info: Info,
        wake: Arc<dyn Fn() + Send + Sync>,
        limit: fn(&str) -> Duration,
    ) -> std::io::Result<(Server, mpsc::Receiver<Request>)> {
        let http = tiny_http::Server::http((Ipv4Addr::LOCALHOST, port))
            .map_err(|e| e.downcast::<std::io::Error>().map_or_else(std::io::Error::other, |io| *io))?;
        let address = http.server_addr().to_ip().ok_or_else(|| std::io::Error::other("not an IP listener"))?;
        let (requests, receiver) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Shared { info, requests, wake, limit, stop: stop.clone() });
        let thread = std::thread::Builder::new().name("mcp".into()).spawn(move || {
            while !shared.stop.load(Ordering::SeqCst) {
                // A request gets a thread of its own: a long call (an export) doesn't
                // hold up the next request.
                if let Ok(Some(request)) = http.recv_timeout(LOOK) {
                    let shared = shared.clone();
                    let _ = std::thread::Builder::new().name("mcp-request".into()).spawn(move || serve(&shared, request));
                }
            }
        })?;
        Ok((Server { address, stop, thread: Some(thread) }, receiver))
    }

    pub fn port(&self) -> u16 {
        self.address.port()
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Whether a request from a page of `origin` is served: pages of this machine only, so
/// no web site can reach the server through the user's browser.
fn local_origin(origin: &str) -> bool {
    let Some((_, rest)) = origin.split_once("://") else { return false };
    let host = rest.split('/').next().unwrap_or("");
    let host =
        if let Some(v6) = host.strip_prefix('[') { v6.split(']').next().unwrap_or("") } else { host.split(':').next().unwrap_or("") };
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

fn header(request: &tiny_http::Request, name: &'static str) -> Option<String> {
    request.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str().to_string())
}

fn respond(request: tiny_http::Request, status: u16, body: Option<String>) {
    let json = tiny_http::Header::from_bytes("Content-Type", "application/json").expect("a header");
    let _ = match body {
        Some(b) => request.respond(tiny_http::Response::from_string(b).with_status_code(status).with_header(json)),
        None => request.respond(tiny_http::Response::empty(status)),
    };
}

fn serve(shared: &Shared, mut request: tiny_http::Request) {
    if request.url().split('?').next() != Some("/mcp") {
        return respond(request, 404, None);
    }
    if header(&request, "Origin").is_some_and(|o| !local_origin(&o)) {
        return respond(request, 403, None);
    }
    if *request.method() != tiny_http::Method::Post {
        return respond(request, 405, None);
    }
    if request.body_length().is_some_and(|n| n > MAX_BODY) {
        return respond(request, 413, None);
    }
    let mut bytes = Vec::new();
    let read = request.as_reader().take(MAX_BODY as u64 + 1).read_to_end(&mut bytes);
    if read.is_err() || bytes.len() > MAX_BODY {
        return respond(request, 413, None);
    }
    let headers = Headers {
        version: header(&request, "MCP-Protocol-Version"),
        method: header(&request, "Mcp-Method"),
        name: header(&request, "Mcp-Name"),
    };
    let body = String::from_utf8_lossy(&bytes);
    let Reply { status, body } = handle(&shared.info, &headers, &body, &mut |tool, args| ask(shared, tool, args));
    respond(request, status, body);
}

/// Have the app run a tool, and wait for what it says.
fn ask(shared: &Shared, tool: &str, args: Value) -> Result<Value, String> {
    let (reply, answer) = mpsc::channel();
    if shared.requests.send(Request { tool: tool.to_string(), args, reply }).is_err() {
        return Err("DECKARD is not listening".into());
    }
    (shared.wake)();
    let until = Instant::now() + (shared.limit)(tool);
    loop {
        match answer.recv_timeout(LOOK.min(until.saturating_duration_since(Instant::now()))) {
            Ok(r) => return r,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err("DECKARD dropped the request".into()),
            Err(mpsc::RecvTimeoutError::Timeout) if shared.stop.load(Ordering::SeqCst) => {
                return Err("the MCP server was switched off".into());
            }
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() >= until => return Err("DECKARD did not answer in time".into()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}
