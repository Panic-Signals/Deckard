//! Session secrets for the tablet view, shared by both panels.
//!
//! One fresh [`Session`] per view: a long pairing token (the QR's `?t=`)
//! and a six-digit code (the typed join). Either upgrades a socket.
//! Stopping the view burns both. Wrong guesses slow the guessing peer,
//! never the code itself.

use std::collections::HashMap;

/// One tablet view's secrets: the long token and the six-digit code,
/// both dead once burned.
pub struct Session {
    /// The long pairing token the QR encodes.
    pub token: String,
    code: [u8; 6],
    /// The linked code both panels accept, while set: the combined tablet's one
    /// credential. Set by the app once both views are live, cleared when either
    /// stops. Never shown by `code_string`; `linked_code_string` shows it.
    linked: Option<[u8; 6]>,
    burned: bool,
    /// Pairing off (the loopback path) accepts every upgrade: no token, no code.
    paired: bool,
    slow: HashMap<String, u8>,
}

impl Session {
    /// A fresh view: a new token and a new code, neither checkable except by [`Session::accepts`].
    pub fn start() -> Session {
        let mut session = Session::open();
        session.paired = true;
        session
    }

    /// Pairing off: the loopback path. Every upgrade is admitted, and there is
    /// no token or code to show.
    pub fn open() -> Session {
        let (token, stream) = fresh_secrets();
        // Six decimal digits dealt off the code hash, least significant first.
        let code = deal_code(stream);
        Session { token, code, linked: None, burned: false, paired: false, slow: HashMap::new() }
    }

    /// A session for a caller-supplied token (the explicit `start_on` path):
    /// fresh code, the given token.
    pub fn with_token(token: String) -> Session {
        let mut session = Session::start();
        session.token = token;
        session
    }

    /// The code as the laptop shows it: two groups of three, `"482 916"`.
    pub fn code_string(&self) -> String {
        show_code(&self.code)
    }

    /// Set the linked code both panels accept: the combined tablet's credential.
    pub fn set_linked(&mut self, code: [u8; 6]) {
        self.linked = Some(code);
    }

    /// Clear the linked code: the session falls back to its own secrets.
    pub fn clear_linked(&mut self) {
        self.linked = None;
    }

    /// The linked code as the laptop shows it, while set.
    pub fn linked_code_string(&self) -> Option<String> {
        self.paired.then(|| self.linked.as_ref().map(show_code)).flatten()
    }
    /// Either the long token or the six-digit code, while unburned.
    /// Spaces in the guess are ignored, so a typed `"482 916"` matches.
    pub fn accepts(&self, got: &str) -> bool {
        if !self.paired {
            return true;
        }
        if self.burned {
            return false;
        }
        if got == self.token {
            return true;
        }
        let digits: String = got.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() != 6 {
            return false;
        }
        let bytes = digits.as_bytes();
        bytes == code_digits(&self.code) || self.linked.is_some_and(|linked| bytes == code_digits(&linked))
    }

    /// Record a wrong guess from a peer (socket address text).
    pub fn note_wrong(&mut self, peer: &str) {
        // Saturating: a whole evening of wrong guesses must slow the peer, never panic the thread.
        let n = self.slow.get(peer).copied().unwrap_or(0).saturating_add(1);
        self.slow.insert(peer.to_string(), n);
    }

    /// The token, when pairing is on: what the QR encodes and the servers report.
    pub fn paired_token(&self) -> Option<&str> {
        self.paired.then(|| self.token.as_str())
    }

    /// The code, when pairing is on: what the laptop shows and the servers report.
    pub fn paired_code(&self) -> Option<String> {
        self.paired.then(|| self.code_string())
    }

    /// Whether this view pairs at all: an unpaired (loopback) session admits an upgrade
    /// with no query; a paired one refuses it.
    pub fn is_paired(&self) -> bool {
        self.paired
    }

    /// Three strikes slows this peer; every other peer is unaffected,
    /// and the right code still verifies (the slow is a delay, not a lock).
    pub fn may_try(&self, peer: &str) -> bool {
        self.slow.get(peer).copied().unwrap_or(0) < 3
    }

    /// Stop the view: both secrets die. The URL is dead afterwards.
    pub fn burn(&mut self) {
        self.burned = true;
    }

    /// Whether the view stopped: the run loop drops the sockets still open, releases and all.
    pub fn is_burned(&self) -> bool {
        self.burned
    }
}

/// The existing token algorithm, moved here unchanged apart from the domain
/// tag (shared now, so no longer `"jam-pairing"`): 128 bits from two
/// independently keyed hashes over the process, a counter and the clock.
/// Plus a third hash over the same salt, the six-digit code's stream.
fn fresh_secrets() -> (String, [u8; 8]) {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static CTR: AtomicU64 = AtomicU64::new(0);
    let salt = (
        std::process::id(),
        CTR.fetch_add(1, Ordering::Relaxed),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d| (d.as_secs(), d.subsec_nanos())),
    );
    let mut first = DefaultHasher::new();
    salt.hash(&mut first);
    let mut second = DefaultHasher::new();
    ("tablet-view-session", &salt).hash(&mut second);
    let mut third = DefaultHasher::new();
    ("tablet-view-code", &salt).hash(&mut third);
    (format!("{:016x}{:016x}", first.finish(), second.finish()), third.finish().to_ne_bytes())
}

/// The six code digits as ASCII bytes, for comparison against a typed guess.
fn code_digits(code: &[u8; 6]) -> Vec<u8> {
    code.iter().map(|d| b'0' + d).collect()
}

/// Six digits as the laptop shows them: two groups of three, `"482 916"`.
fn show_code(code: &[u8; 6]) -> String {
    format!("{}{}{} {}{}{}", code[0], code[1], code[2], code[3], code[4], code[5])
}

/// Six fresh digits for the app to link both panels under: dealt from the same
/// stream as session codes, the token discarded.
pub fn fresh_code() -> [u8; 6] {
    deal_code(fresh_secrets().1)
}

// Six decimal digits dealt off a code hash, least significant first.
fn deal_code(stream: [u8; 8]) -> [u8; 6] {
    let mut n = u64::from_ne_bytes(stream);
    let mut code = [0u8; 6];
    for d in code.iter_mut() {
        *d = (n % 10) as u8;
        n /= 10;
    }
    code
}
