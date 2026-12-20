//! Settings ▸ NI ACCOUNT on the Maschine+'s controller: Native Instruments' plug-ins
//! activated for the drive. The Maschine+'s own activations are for its own system, so
//! started from the drive its plug-ins run as demos. NI's licensing service, which every
//! Maschine+ has, activates them as NI means it to: it runs as it is, from the Maschine+'s
//! own system (`deckard-ni-access.service`, root's job), only while this page needs it;
//! the owner signs in on NI's page with a code, and NI answers for what they own. DECKARD
//! never sees the password, and the licences go to the drive.

mod wire;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use deckard_surface::{NiAsk, NiProduct, NiView};
use wire::{Ask, ask, fields};

const SERVICE: &str = "deckard-ni-access.service";
/// Where NI's service listens (on the Maschine+ itself only).
const AT: ([u8; 4], u16) = ([127, 0, 0, 1], 5146);
/// In seconds: the service's start, a code's life, how long activating may take.
const STARTS: u32 = 60;
const CODE: u32 = 900;
const ACTIVATES: u32 = 90;
/// In the service's list, though no one owns or activates it.
const NOT_A_PRODUCT: &str = "Hardware Connection Service";

/// How it last went, kept for the next start.
#[derive(Debug, Clone, Default, PartialEq)]
struct Kept {
    /// Signed in as (empty: not signed in).
    account: String,
    /// Each installed product, and how it is ([`Product::tag`]).
    products: Vec<(String, String)>,
}

impl Kept {
    fn read(file: &Path) -> Kept {
        let v: serde_json::Value = std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_string();
        Kept {
            account: text(&v["account"]),
            products: v["products"].as_array().into_iter().flatten().map(|p| (text(&p[0]), text(&p[1]))).collect(),
        }
    }

    fn write(&self, file: &Path) -> std::io::Result<()> {
        std::fs::write(file, serde_json::json!({ "account": self.account, "products": self.products }).to_string())
    }
}

enum News {
    Says(String),
    Code { code: String, address: String, url: String },
    Done(Result<(Kept, String), String>),
}

#[derive(Clone)]
struct Tools {
    systemctl: PathBuf,
    at: SocketAddr,
    /// [`Kept`]'s file.
    file: PathBuf,
    /// A second (shorter in tests).
    second: Duration,
    /// A code's life ([`CODE`]; shorter in tests).
    code: u32,
}

#[derive(Default)]
pub(crate) struct NiAccess {
    /// None: no such service here.
    tools: Option<Tools>,
    kept: Kept,
    status: String,
    /// The code to approve, where, and the address with the code in it as a QR code.
    code: String,
    address: String,
    qr: Arc<Vec<String>>,
    job: Option<(Receiver<News>, Arc<AtomicBool>)>,
    /// Activated since DECKARD started: the plug-ins loaded before are still demos, and
    /// stay so until it starts again.
    restart: bool,
    /// RESTART was pressed.
    restarting: bool,
}

/// The worker's end: what it needs, and whether to go on.
struct Worker {
    tools: Tools,
    stop: Arc<AtomicBool>,
    tell: Sender<News>,
}

impl Worker {
    /// `seconds`, or an error once CANCEL is pressed.
    fn wait(&self, seconds: u32) -> Result<(), String> {
        for _ in 0..seconds * 4 {
            if self.stop.load(Ordering::Relaxed) {
                return Err("Cancelled".into());
            }
            std::thread::sleep(self.tools.second / 4);
        }
        Ok(())
    }

    fn says(&self, text: &str) {
        let _ = self.tell.send(News::Says(text.into()));
    }

    fn ask(&self, what: Ask, body: &[u8]) -> Result<Vec<u8>, String> {
        ask(self.tools.at, what, body, Duration::from_secs(120))
    }

    fn started(&self) -> Result<(), String> {
        self.says("Starting Native Instruments' service…");
        crate::ssh::systemctl(&self.tools.systemctl, &["start", SERVICE])?;
        for _ in 0..STARTS {
            if wire::answers(self.tools.at) {
                return Ok(());
            }
            self.wait(1)?;
        }
        Err("Native Instruments' service didn't start".into())
    }

    /// Signed in, with a code approved on NI's page if it wasn't.
    fn signed_in(&self) -> Result<(), String> {
        if fields(&self.ask(Ask::LoggedIn, &[])?).iter().any(|(n, v)| *n == 1 && v.int() != 0) {
            return Ok(());
        }
        let mut body = Vec::new();
        wire::put_bytes(&mut body, 1, b"Maschine+ (DECKARD)");
        let answer = self.ask(Ask::DeviceCode, &body)?;
        let (mut code, mut address, mut url, mut every) = (String::new(), String::new(), String::new(), 5);
        for (n, v) in fields(&answer) {
            match n {
                1 => code = v.text(),
                2 => address = v.text(),
                3 => url = v.text(),
                4 => every = v.int().clamp(1, 60) as u32,
                _ => {}
            }
        }
        if code.is_empty() {
            return Err("No code from Native Instruments: is the Maschine+ online?".into());
        }
        let _ = self.tell.send(News::Code { code, address, url });
        for _ in 0..self.tools.code / every {
            self.wait(every)?;
            // (Refused, 403, until it's approved.)
            let ok = fields(&self.ask(Ask::CheckForAccess, &[])?).iter().any(|(n, v)| *n == 1 && v.int() == 200);
            if ok {
                return Ok(());
            }
        }
        Err("The code has expired: SIGN IN again".into())
    }

    fn activated(&self) -> Result<(Kept, String), String> {
        self.says("Activating…");
        let account = fields(&self.ask(Ask::UserInfo, &[])?).iter().find(|(n, _)| *n == 6).map(|(_, v)| v.text()).unwrap_or_default();
        self.ask(Ask::Activate, &[])?;
        // (It answers at once, and activates one by one.)
        let mut products = products(&self.ask(Ask::KnownProducts, &[])?);
        for _ in 0..ACTIVATES / 5 {
            if products.iter().all(|p| p.tag() != DEMO) {
                break;
            }
            self.wait(5)?;
            products = self::products(&self.ask(Ask::KnownProducts, &[])?);
        }
        let says = outcome(&products);
        let products = products.iter().map(|p| (p.title.clone(), p.tag().to_string())).collect();
        Ok((Kept { account, products }, says))
    }
}

const ACTIVATED: &str = "Activated";
const DEMO: &str = "Demo";
const NOT_OWNED: &str = "Another account's";

/// An installed product, as the service tells it.
#[derive(Debug, PartialEq)]
struct Product {
    title: String,
    activated: bool,
    owned: bool,
}

impl Product {
    fn tag(&self) -> &'static str {
        match (self.activated, self.owned) {
            (true, _) => ACTIVATED,
            (false, true) => DEMO,
            (false, false) => NOT_OWNED,
        }
    }
}

/// The installed products in the service's list, by name.
fn products(list: &[u8]) -> Vec<Product> {
    let mut out: Vec<Product> = Vec::new();
    for (n, v) in fields(list) {
        let (1, wire::Value::Bytes(b)) = (n, v) else { continue };
        // (A field left out is 0: state 0 is activated.)
        let (mut p, mut installed) = (Product { title: String::new(), activated: true, owned: false }, false);
        for (n, v) in fields(b) {
            match n {
                3 => p.title = v.text(),
                7 => installed = v.int() != 0,
                11 => p.activated = v.int() == 0,
                12 => p.owned = v.int() != 0,
                _ => {}
            }
        }
        if !installed || p.title == NOT_A_PRODUCT {
            continue;
        }
        // (Two of one name are one row, activated when both are.)
        match out.iter_mut().find(|x| x.title == p.title) {
            Some(x) => (x.activated, x.owned) = (x.activated && p.activated, x.owned && p.owned),
            None => out.push(p),
        }
    }
    out.sort_by_key(|p| p.title.to_lowercase());
    out
}

/// What to say once it's done.
fn outcome(products: &[Product]) -> String {
    let of = |tag| products.iter().filter(|p| p.tag() == tag).count();
    match (of(ACTIVATED), of(DEMO), of(NOT_OWNED)) {
        (_, _, n) if n > 0 => "Some belong to another NI account".into(),
        (_, n, _) if n > 0 => format!("{n} couldn't be activated: try again"),
        (0, ..) => "No products found".into(),
        _ => "All activated: press RESTART".into(),
    }
}

impl NiAccess {
    fn with(tools: Tools) -> NiAccess {
        let kept = Kept::read(&tools.file);
        NiAccess { tools: Some(tools), kept, ..Default::default() }
    }

    /// On the Maschine+ drive, on a Maschine+ that has been set up (its licences' folder is
    /// where the drive's are mounted).
    pub(crate) fn from_system(home: Option<&Path>) -> NiAccess {
        let there = Path::new("/etc/systemd/system").join(SERVICE).is_file() && Path::new("/ni/shared/Native Access").is_dir();
        match (home, crate::ssh::system_systemctl()) {
            (Some(home), Some(systemctl)) if there => NiAccess::with(Tools {
                systemctl,
                at: AT.into(),
                file: home.join("ni/access.json"),
                second: Duration::from_secs(1),
                code: CODE,
            }),
            _ => NiAccess::default(),
        }
    }

    /// Run `work` with the service on, then switch it off.
    fn start(&mut self, work: impl FnOnce(&Worker) -> Result<(Kept, String), String> + Send + 'static) {
        let Some(tools) = self.tools.clone() else { return };
        if self.job.is_some() {
            return;
        }
        let (tell, rx) = channel();
        let w = Worker { tools, stop: Default::default(), tell };
        self.job = Some((rx, w.stop.clone()));
        std::thread::spawn(move || {
            let done = w.started().and_then(|()| work(&w)).and_then(|(kept, says)| {
                kept.write(&w.tools.file).map_err(|e| format!("Couldn't keep it: {e}"))?;
                Ok((kept, says))
            });
            let _ = crate::ssh::systemctl(&w.tools.systemctl, &["stop", SERVICE]);
            let _ = w.tell.send(News::Done(done));
        });
    }

    /// Sign in (with a code, unless it still is) and activate what's installed.
    pub(crate) fn sign_in(&mut self) {
        self.start(|w| {
            w.signed_in()?;
            w.activated()
        });
    }

    /// Sign the account out. Its licences stay.
    pub(crate) fn sign_out(&mut self) {
        let products = self.kept.products.clone();
        self.start(move |w| {
            w.ask(Ask::Logout, &[])?;
            Ok((Kept { account: String::new(), products }, "Signed out".into()))
        });
    }

    /// The page's buttons.
    pub(crate) fn act(&mut self, what: NiAsk) {
        match what {
            NiAsk::SignIn => self.sign_in(),
            NiAsk::SignOut => self.sign_out(),
            NiAsk::Cancel => self.cancel(),
            NiAsk::Restart => self.restarting = true,
        }
    }

    /// DECKARD is to start again (src/appliance.rs), for the plug-ins to find their licences.
    pub(crate) fn restarting(&self) -> bool {
        self.restarting
    }

    /// Activated, though not for the plug-ins already loaded.
    pub(crate) fn wants_restart(&self) -> bool {
        self.restart
    }

    pub(crate) fn cancel(&mut self) {
        if let Some((_, stop)) = &self.job {
            stop.store(true, Ordering::Relaxed);
        }
    }

    /// Take what the worker told.
    pub(crate) fn poll(&mut self) {
        while let Some(news) = self.job.as_ref().and_then(|(rx, _)| rx.try_recv().ok()) {
            self.code.clear();
            match news {
                News::Says(text) => self.status = text,
                News::Code { code, address, url } => {
                    (self.code, self.address) = (code, address.trim_start_matches("https://").to_string());
                    self.qr = Arc::new(crate::tablet_view::qr_rows(&url).unwrap_or_default());
                    self.status = "Waiting for you to approve the code".into();
                }
                News::Done(done) => {
                    self.job = None;
                    match done {
                        Ok((kept, says)) => {
                            let of = |tag| kept.products.iter().any(|(_, t)| t == tag);
                            // (While some couldn't be, ACTIVATE is there to try again.)
                            self.restart |= !kept.account.is_empty() && of(ACTIVATED) && !of(DEMO);
                            (self.kept, self.status) = (kept, says);
                        }
                        Err(e) => self.status = e,
                    }
                }
            }
        }
    }

    pub(crate) fn view(&self) -> NiView {
        let waiting = !self.code.is_empty();
        NiView {
            available: self.tools.is_some(),
            busy: self.job.is_some(),
            status: self.status.clone(),
            account: self.kept.account.clone(),
            code: self.code.clone(),
            address: self.address.clone(),
            qr: if waiting { self.qr.clone() } else { Default::default() },
            restart: self.restart,
            products: self.kept.products.iter().map(|(title, tag)| NiProduct { title: title.clone(), tag: tag.clone() }).collect(),
        }
    }
}

#[cfg(all(test, unix))]
#[path = "ni_access_tests.rs"]
mod tests;
