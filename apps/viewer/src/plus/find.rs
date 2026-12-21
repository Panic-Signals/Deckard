//! Finding a Maschine+: on the network (it announces `_deckard._tcp`), or its SD card in
//! a card reader (a volume holding `Native Instruments` and `DECKARD`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// A Maschine+ answering on the network.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Found {
    pub name: String,
    pub address: String,
}

const SERVICE: &str = "_deckard._tcp.local.";

/// The Maschine+ a service is. Not every `_deckard._tcp` is one: the desktop's Tablet View
/// announces its panels so too, and only a Maschine+ names the sync's path.
pub(crate) fn unit(s: &mdns_sd::ResolvedService) -> Option<Found> {
    if s.get_property_val_str("path") != Some("/_deckard/") {
        return None;
    }
    let ip = s.addresses.iter().map(|a| a.to_ip_addr()).find(|a| a.is_ipv4())?;
    let address = if s.port == 80 { ip.to_string() } else { format!("{ip}:{}", s.port) };
    Some(Found { name: mdns_sd::instance_name_unescaped(&s.fullname), address })
}

/// Looks for Maschine+ units while it's kept.
pub(crate) struct Finder {
    daemon: Option<mdns_sd::ServiceDaemon>,
    found: Arc<Mutex<Vec<Found>>>,
}

impl Finder {
    pub(crate) fn start() -> Finder {
        let found: Arc<Mutex<Vec<Found>>> = Arc::default();
        let daemon = mdns_sd::ServiceDaemon::new().ok();
        if let Some(rx) = daemon.as_ref().and_then(|d| d.browse(SERVICE).ok()) {
            let found = found.clone();
            std::thread::Builder::new()
                .name("maschine-plus-finder".into())
                .spawn(move || {
                    while let Ok(event) = rx.recv() {
                        match event {
                            mdns_sd::ServiceEvent::ServiceResolved(s) => {
                                let Some(new) = unit(&s) else { continue };
                                let mut f = found.lock().unwrap();
                                f.retain(|x| x.name != new.name);
                                f.push(new);
                            }
                            mdns_sd::ServiceEvent::ServiceRemoved(_, full) => {
                                let name = mdns_sd::instance_name_unescaped(&full);
                                found.lock().unwrap().retain(|x| x.name != name);
                            }
                            _ => {}
                        }
                    }
                })
                .ok();
        }
        Finder { daemon, found }
    }

    pub(crate) fn found(&self) -> Vec<Found> {
        self.found.lock().unwrap().clone()
    }
}

impl Drop for Finder {
    fn drop(&mut self) {
        if let Some(d) = &self.daemon {
            let _ = d.shutdown();
        }
    }
}

/// Of `volumes`, those that are a Maschine+'s card.
pub(crate) fn cards(volumes: &[PathBuf]) -> Vec<PathBuf> {
    volumes.iter().filter(|v| is_card(v)).cloned().collect()
}

pub(crate) fn is_card(v: &Path) -> bool {
    v.join("Native Instruments").is_dir() && v.join("DECKARD").is_dir()
}

/// The volumes mounted on this computer.
pub(crate) fn volumes() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut under = |d: &Path| {
        if let Ok(rd) = std::fs::read_dir(d) {
            dirs.extend(rd.flatten().map(|e| e.path()));
        }
    };
    if cfg!(target_os = "macos") {
        under(Path::new("/Volumes"));
    } else if cfg!(windows) {
        dirs.extend((b'D'..=b'Z').map(|c| PathBuf::from(format!("{}:\\", c as char))));
    } else if let Some(user) = std::env::var_os("USER") {
        under(&Path::new("/media").join(&user));
        under(&Path::new("/run/media").join(&user));
    }
    dirs
}
