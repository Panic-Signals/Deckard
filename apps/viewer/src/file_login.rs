//! The file pages' password (src/file_server.rs): a page asks for it, and a browser that
//! gave it gets a cookie, good until the password changes or DECKARD restarts. Plain HTTP,
//! so it keeps the network's other people out, not someone listening to the network.

use std::collections::HashSet;
use std::io::{self, BufRead, Read, Write};
use std::net::{IpAddr, TcpStream};
use std::sync::Mutex;
use std::time::Duration;

use crate::file_server::{decode, reply};
use crate::secret::same;

const COOKIE: &str = "deckard";
/// The browsers let in at a time, the oldest let go of first.
const MOST: usize = 32;
/// What a wrong password costs, one at a time from each address, so there's no guessing it
/// (and someone guessing keeps nobody else out).
const WRONG: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Known {
    password: String,
    /// The cookies given out.
    sessions: Vec<String>,
}

/// What typing a password brought.
#[derive(Debug, PartialEq)]
pub(crate) enum Given {
    Cookie(String),
    Wrong,
    /// Not looked at: the address still waits out a wrong one.
    Wait,
}

#[derive(Default)]
pub(crate) struct Login {
    known: Mutex<Known>,
    /// The addresses waiting out a wrong password.
    trying: Mutex<HashSet<IpAddr>>,
}

/// `url`'s path, as a place on this server (`//host/` would be another's).
fn here(url: &str) -> String {
    format!("/{}", url.split(['?', '#']).next().unwrap_or("").trim_start_matches(['/', '\\']))
}

impl Login {
    /// The password from now on; everyone has to give it.
    pub(crate) fn set(&self, password: &str) {
        *self.known.lock().unwrap() = Known { password: password.into(), sessions: Vec::new() };
    }

    pub(crate) fn password(&self) -> String {
        self.known.lock().unwrap().password.clone()
    }

    /// Whether a request comes from a browser that gave the password.
    pub(crate) fn let_in(&self, headers: &[(String, String)]) -> bool {
        let known = self.known.lock().unwrap();
        headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case("cookie"))
            .flat_map(|(_, v)| v.split(';'))
            .filter_map(|c| c.trim().strip_prefix(COOKIE)?.strip_prefix('='))
            .any(|c| known.sessions.iter().any(|s| same(s, c)))
    }

    /// The page that asks for the password, or the password from it (`POST`), checked.
    pub(crate) fn ask(&self, method: &str, url: &str, length: u64, body: &mut impl BufRead, s: &mut TcpStream) -> io::Result<()> {
        if method == "PUT" {
            return reply(s, "401 Unauthorized", "text/plain", b"the password first");
        }
        let mut wrong = "";
        if method == "POST" {
            let mut typed = String::new();
            body.take(length.min(1024)).read_to_string(&mut typed)?;
            let typed = typed.strip_prefix("password=").and_then(|p| decode(&p.replace('+', " "))).unwrap_or_default();
            let given = self.give(&typed, s.peer_addr()?.ip());
            if let Given::Cookie(cookie) = given {
                return write!(
                    s,
                    "HTTP/1.1 303 See Other\r\nLocation: {}\r\nSet-Cookie: {COOKIE}={cookie}; Path=/; HttpOnly; SameSite=Strict\r\n\
                     Content-Length: 0\r\nConnection: close\r\n\r\n",
                    here(url)
                );
            }
            wrong = if given == Given::Wait { "Wait a moment, then type it again." } else { "That's not the password." };
        }
        reply(s, "401 Unauthorized", "text/html; charset=utf-8", page(wrong).as_bytes())
    }

    /// A cookie for the right password, typed at `from`.
    pub(crate) fn give(&self, typed: &str, from: IpAddr) -> Given {
        // (Looked at under the password's lock: two at once aren't both tried.)
        let mut known = self.known.lock().unwrap();
        if self.trying.lock().unwrap().contains(&from) {
            return Given::Wait;
        }
        if known.password.is_empty() || !same(&known.password, typed) {
            self.trying.lock().unwrap().insert(from);
            drop(known);
            std::thread::sleep(WRONG);
            self.trying.lock().unwrap().remove(&from);
            return Given::Wrong;
        }
        let cookie: String = crate::sync_server::random::<32>().iter().map(|b| format!("{b:02x}")).collect();
        if known.sessions.len() == MOST {
            known.sessions.remove(0);
        }
        known.sessions.push(cookie.clone());
        Given::Cookie(cookie)
    }
}

fn page(wrong: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>DECKARD Plus</title><style>
body{{font:15px system-ui,sans-serif;background:#151515;color:#eee;margin:0;padding:16px}}
h1{{font-size:18px;margin:0 0 12px}} p{{margin:0 0 12px}} .wrong{{color:#f88}} .wrong:empty{{display:none}}
form{{display:flex;gap:8px;flex-wrap:wrap;margin:0 0 12px}}
input,button{{font:inherit;font-size:16px;padding:8px 12px;border-radius:4px;border:1px solid #555;background:#222;color:#eee}}
button{{background:#333;cursor:pointer}}</style></head><body>
<h1>DECKARD Plus</h1><p><label for="p">Type the password shown on the Maschine+, in SETTINGS ▸ WI-FI.</label></p>
<form method="post"><input id="p" name="password" type="password" autocomplete="current-password" autofocus required>
<button>Open the files</button></form><p class="wrong" role="alert">{wrong}</p></body></html>"#
    )
}
