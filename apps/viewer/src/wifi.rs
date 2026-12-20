//! Wi-Fi on the Maschine+ (the controller's Settings ▸ WI-FI): the networks around, and
//! joining one, through NetworkManager's `nmcli`. Each call runs on a thread of its own,
//! as nmcli can take seconds (a search, a connection), and the controller sees how it
//! went in [`deckard_surface::WifiView`]. Only the windowless Maschine+ offers it
//! ([`Wifi::with`]); NetworkManager lets DECKARD's user do this by a polkit rule on the
//! image (`scripts/maschine-plus/rootfs/etc/polkit-1/rules.d`).

use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};

pub(crate) use deckard_surface::WifiNetwork as Network;

/// How long a connection may take before nmcli gives up.
const CONNECT_WAIT: &str = "30";
/// How long after the hotspot the network joined before may take to come back.
const REJOIN_WAIT: std::time::Duration = std::time::Duration::from_secs(10);
/// The hotspot's connection in NetworkManager (kept, with its password, for next time),
/// and the network it makes.
const HOTSPOT: &str = "DECKARD Hotspot";
pub(crate) const HOTSPOT_SSID: &str = "DECKARD Plus";

enum Done {
    /// The networks, the hotspot's password if it is on, and the address.
    Scanned(Result<(Vec<Network>, Option<String>, String), String>),
    /// The hotspot on (its password and address) or off (the networks then, and the address).
    Hotspot(Result<(String, String), String>),
    HotspotOff(Result<(Vec<Network>, String), String>),
    /// The network, and its address once connected (or why it didn't), then the list.
    Connected(String, Result<String, String>, Vec<Network>),
    /// The network it was on is left (or why not).
    Left(Result<(), String>),
}

#[derive(Default)]
pub(crate) struct Wifi {
    /// nmcli; none: no Wi-Fi to set here.
    nmcli: Option<PathBuf>,
    networks: Vec<Network>,
    status: String,
    job: Option<Receiver<Done>>,
    /// The hotspot's password while it is on.
    hotspot: Option<String>,
    /// Saved networks that refused the password kept: CONNECT asks for it again.
    refused: Vec<String>,
    /// The Maschine+'s address on the network it's on.
    address: String,
    /// Settings ▸ NI ACCOUNT, signed in to over the network.
    pub(crate) ni: crate::ni_access::NiAccess,
}

/// A hotspot password: ten letters and digits, none to mistake for another.
pub(crate) fn new_password() -> String {
    const CHARS: &[u8] = b"abcdefghjkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut bytes = [0u8; 10];
    let read = std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut bytes));
    if read.is_err() {
        // (No /dev/urandom: the clock's nanoseconds, stirred.)
        let mut n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64);
        for b in &mut bytes {
            n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *b = (n >> 33) as u8;
        }
    }
    bytes.iter().map(|b| CHARS[*b as usize % CHARS.len()] as char).collect()
}

/// One line of nmcli's terse output (`-t`) split at its unescaped colons.
fn fields(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut chars) = (Vec::new(), String::new(), line.chars());
    while let Some(c) = chars.next() {
        match c {
            '\\' => cur.extend(chars.next()),
            ':' => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// The networks in `nmcli -t -f IN-USE,SSID,SIGNAL,SECURITY device wifi list`: the one in
/// use first, then the strongest; one row a name (its strongest), none without a name.
pub(crate) fn parse_list(out: &str) -> Vec<Network> {
    let mut nets: Vec<Network> = Vec::new();
    for line in out.lines() {
        let f = fields(line);
        let [in_use, ssid, signal, security] = &f[..] else { continue };
        if ssid.is_empty() {
            continue;
        }
        let n = Network {
            ssid: ssid.clone(),
            signal: signal.trim().parse().unwrap_or(0),
            secure: !security.trim().is_empty() && security.trim() != "--",
            in_use: in_use.trim() == "*",
            saved: false,
        };
        match nets.iter_mut().find(|x| x.ssid == n.ssid) {
            Some(x) => {
                x.in_use |= n.in_use;
                x.signal = x.signal.max(n.signal);
            }
            None => nets.push(n),
        }
    }
    nets.sort_by(|a, b| b.in_use.cmp(&a.in_use).then(b.signal.cmp(&a.signal)));
    nets
}

/// nmcli's output, or what went wrong (its own error line, if it gave one).
fn run(nmcli: &PathBuf, args: &[&str]) -> Result<String, String> {
    let out = Command::new(nmcli).args(args).output().map_err(|e| format!("nmcli: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let line = err.lines().find(|l| !l.trim().is_empty()).unwrap_or("nmcli failed").trim();
    Err(line.strip_prefix("Error: ").unwrap_or(line).to_string())
}

/// The connections' names: all of them, or the `active` ones.
fn connections(nmcli: &PathBuf, active: bool) -> Vec<String> {
    let mut args = vec!["-t", "-f", "NAME,TYPE", "connection", "show"];
    if active {
        args.push("--active");
    }
    run(nmcli, &args)
        .unwrap_or_default()
        .lines()
        .map(fields)
        .filter(|f| f.get(1).is_some_and(|t| t == "802-11-wireless"))
        .map(|f| f[0].clone())
        .collect()
}

/// The hotspot's password (once it's on, or made).
fn hotspot_password(nmcli: &PathBuf) -> String {
    run(nmcli, &["-s", "-g", "802-11-wireless-security.psk", "connection", "show", HOTSPOT]).unwrap_or_default().trim().to_string()
}

/// Turn the hotspot off, and wait for the network joined before it, which NetworkManager
/// joins again by itself: the networks, and the address there (empty: none came back).
fn stop_hotspot(nmcli: &PathBuf) -> Result<(Vec<Network>, String), String> {
    run(nmcli, &["connection", "down", HOTSPOT])?;
    let until = std::time::Instant::now() + REJOIN_WAIT;
    let joined = || connections(nmcli, true).iter().any(|c| c != HOTSPOT) && address(nmcli).is_some();
    while !joined() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    Ok((list(nmcli, false).unwrap_or_default(), address(nmcli).unwrap_or_default()))
}

/// Turn the hotspot on (making it the first time, with a new password).
fn start_hotspot(nmcli: &PathBuf) -> Result<(String, String), String> {
    if connections(nmcli, false).iter().any(|c| c == HOTSPOT) {
        run(nmcli, &["-w", CONNECT_WAIT, "connection", "up", HOTSPOT])?;
    } else {
        let _ = run(nmcli, &["radio", "wifi", "on"]);
        let dev = wifi_device(nmcli).ok_or("no Wi-Fi device")?;
        let password = new_password();
        run(
            nmcli,
            &[
                "-w",
                CONNECT_WAIT,
                "device",
                "wifi",
                "hotspot",
                "ifname",
                &dev,
                "con-name",
                HOTSPOT,
                "ssid",
                HOTSPOT_SSID,
                "password",
                &password,
            ],
        )?;
        // (Not on by itself after a restart: the network joined before comes back.)
        let _ = run(nmcli, &["connection", "modify", HOTSPOT, "connection.autoconnect", "no"]);
    }
    Ok((hotspot_password(nmcli), address(nmcli).unwrap_or_default()))
}

/// The networks around (searching again with `rescan`), the saved ones marked.
fn list(nmcli: &PathBuf, rescan: bool) -> Result<Vec<Network>, String> {
    let _ = run(nmcli, &["radio", "wifi", "on"]);
    let out =
        run(nmcli, &["-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY", "device", "wifi", "list", "--rescan", if rescan { "yes" } else { "no" }])?;
    let mut nets = parse_list(&out);
    let saved = connections(nmcli, false);
    for n in &mut nets {
        n.saved = saved.contains(&n.ssid);
    }
    Ok(nets)
}

/// The Wi-Fi device (wlp1s0).
fn wifi_device(nmcli: &PathBuf) -> Option<String> {
    let devices = run(nmcli, &["-t", "-f", "DEVICE,TYPE", "device"]).ok()?;
    devices.lines().map(fields).find(|f| f.get(1).is_some_and(|t| t == "wifi"))?.first().cloned()
}

/// The Wi-Fi device's address.
fn address(nmcli: &PathBuf) -> Option<String> {
    let dev = wifi_device(nmcli)?;
    let out = run(nmcli, &["-g", "IP4.ADDRESS", "device", "show", &dev]).ok()?;
    let first = out.lines().next()?.split('|').next()?.trim();
    Some(first.split('/').next().unwrap_or(first).to_string()).filter(|a| !a.is_empty())
}

impl crate::App {
    /// Settings ▸ WI-FI's list again (`search`: SEARCH, else what was seen last), and
    /// whether SSH is on.
    pub(crate) fn wifi_refresh(&mut self, search: bool) {
        if search {
            self.wifi.scan()
        } else {
            self.wifi.look()
        }
        self.ssh.refresh();
    }

    /// Join the network the controller's WI-FI tab chose, with the password typed there.
    pub(crate) fn wifi_connect_typed(&mut self) {
        if let Some((ssid, password)) = self.surface.take_wifi() {
            self.wifi.connect(&ssid, password);
        }
    }
}

impl Wifi {
    /// Wi-Fi through `nmcli`.
    pub(crate) fn with(nmcli: PathBuf) -> Wifi {
        Wifi { nmcli: Some(nmcli), ..Default::default() }
    }

    /// Wi-Fi is set here (the Maschine+).
    pub(crate) fn available(&self) -> bool {
        self.nmcli.is_some()
    }

    /// The address on the network it's on (empty: none).
    pub(crate) fn address(&self) -> &str {
        &self.address
    }

    #[cfg(test)]
    pub(crate) fn set_address(&mut self, address: &str) {
        self.address = address.into();
    }

    /// Wi-Fi through the system's nmcli, if it has one.
    pub(crate) fn from_system() -> Wifi {
        ["/usr/bin/nmcli", "/bin/nmcli"].iter().map(PathBuf::from).find(|p| p.is_file()).map(Wifi::with).unwrap_or_default()
    }

    fn start(&mut self, work: impl FnOnce(&PathBuf) -> Done + Send + 'static) {
        let Some(nmcli) = self.nmcli.clone() else { return };
        if self.job.is_some() {
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(work(&nmcli));
        });
        self.job = Some(rx);
    }

    /// Search for the networks around.
    pub(crate) fn scan(&mut self) {
        self.list(true);
    }

    /// The networks NetworkManager saw last, without a search (unless it saw none).
    pub(crate) fn look(&mut self) {
        self.list(false);
    }

    fn list(&mut self, search: bool) {
        if self.nmcli.is_some() && self.job.is_none() && search {
            self.status = "Searching…".into();
        }
        self.start(move |nmcli| {
            // (A hotspot can't search: the networks it saw last.)
            let on = connections(nmcli, true).iter().any(|c| c == HOTSPOT);
            let nets = match list(nmcli, search && !on) {
                Ok(nets) if nets.is_empty() && !search && !on => list(nmcli, true),
                found => found,
            };
            Done::Scanned(nets.map(|nets| (nets, on.then(|| hotspot_password(nmcli)), address(nmcli).unwrap_or_default())))
        });
    }

    /// Leave the network it's on. NetworkManager joins none by itself then, until one is
    /// chosen or the Maschine+ starts again.
    pub(crate) fn disconnect(&mut self) {
        if self.nmcli.is_some() && self.job.is_none() {
            self.status = "Disconnecting…".into();
        }
        self.start(|nmcli| {
            let dev = wifi_device(nmcli).ok_or_else(|| "no Wi-Fi device".to_string());
            Done::Left(dev.and_then(|dev| run(nmcli, &["device", "disconnect", &dev])).map(|_| ()))
        });
    }

    /// On no network any more; the list stays.
    fn left(&mut self) {
        self.networks.iter_mut().for_each(|n| n.in_use = false);
    }

    /// Turn the hotspot on or off.
    pub(crate) fn hotspot(&mut self, on: bool) {
        if self.nmcli.is_some() && self.job.is_none() {
            self.status = if on { "Starting the hotspot…" } else { "Stopping the hotspot…" }.into();
        }
        self.start(move |nmcli| if on { Done::Hotspot(start_hotspot(nmcli)) } else { Done::HotspotOff(stop_hotspot(nmcli)) });
    }

    /// Join `ssid`, with `password` for a secured network not saved yet.
    pub(crate) fn connect(&mut self, ssid: &str, password: Option<String>) {
        if self.nmcli.is_some() && self.job.is_none() {
            self.status = format!("Connecting to {ssid}…");
        }
        let ssid = ssid.to_string();
        self.start(move |nmcli| {
            let is_saved = || connections(nmcli, false).contains(&ssid);
            let forget = || while is_saved() && run(nmcli, &["connection", "delete", "id", &ssid]).is_ok() {};
            let mut args = vec!["-w", CONNECT_WAIT, "device", "wifi", "connect", ssid.as_str()];
            if let Some(p) = password.as_deref() {
                // (In place of one saved that was refused.)
                forget();
                args.extend(["password", p]);
            }
            let res = run(nmcli, &args).map(|_| address(nmcli).unwrap_or_default());
            if res.is_err() && password.is_some() {
                // (nmcli keeps the network with the password that didn't work.)
                forget();
            }
            Done::Connected(ssid, res, list(nmcli, false).unwrap_or_default())
        });
    }

    /// Take what finished. Whether anything did.
    pub(crate) fn poll(&mut self) -> bool {
        let Some(done) = self.job.as_ref().and_then(|rx| rx.try_recv().ok()) else { return false };
        self.job = None;
        match done {
            Done::Scanned(Ok((nets, hotspot, address))) => {
                self.networks = nets;
                self.address = address;
                self.hotspot = hotspot;
                self.status = if self.hotspot.is_some() { "Hotspot on".into() } else { self.joined().unwrap_or("Not connected".into()) };
            }
            Done::Hotspot(Ok((password, address))) => {
                self.left();
                self.hotspot = Some(password);
                self.address = address.clone();
                self.status = if address.is_empty() { "Hotspot on".into() } else { format!("Hotspot on ({address})") };
            }
            Done::HotspotOff(Ok((nets, address))) => {
                self.hotspot = None;
                self.address = address;
                if !nets.is_empty() {
                    self.networks = nets;
                }
                self.status = self.joined().unwrap_or("Hotspot off".into());
            }
            Done::HotspotOff(Err(e)) => self.status = format!("Couldn't stop the hotspot: {e}"),
            Done::Left(Ok(())) => {
                self.left();
                self.address.clear();
                self.status = "Disconnected".into();
            }
            Done::Left(Err(e)) => self.status = format!("Couldn't disconnect: {e}"),
            Done::Hotspot(Err(e)) => self.status = format!("Couldn't start the hotspot: {e}"),
            Done::Scanned(Err(e)) => self.status = format!("Couldn't search: {e}"),
            Done::Connected(ssid, res, nets) => {
                if !nets.is_empty() {
                    self.networks = nets;
                }
                self.refused.retain(|r| *r != ssid);
                match &res {
                    Ok(a) => {
                        self.hotspot = None;
                        self.address = a.clone();
                    }
                    // (What NetworkManager says of a wrong password.)
                    Err(e) if e.contains("Secrets were required") => self.refused.push(ssid.clone()),
                    Err(_) => {}
                }
                self.status = match res {
                    Ok(a) if a.is_empty() => format!("Connected to {ssid}"),
                    Ok(a) => format!("Connected to {ssid} ({a})"),
                    Err(e) => format!("Couldn't connect to {ssid}: {e}"),
                };
            }
        }
        for n in self.networks.iter_mut().filter(|n| self.refused.contains(&n.ssid)) {
            n.saved = false;
        }
        true
    }

    /// "Connected to <the network it's on>".
    fn joined(&self) -> Option<String> {
        self.networks.iter().find(|n| n.in_use).map(|n| format!("Connected to {}", n.ssid))
    }

    pub(crate) fn view(&self) -> deckard_surface::WifiView {
        deckard_surface::WifiView {
            available: self.nmcli.is_some(),
            busy: self.job.is_some(),
            networks: self.networks.clone(),
            status: self.status.clone(),
            hotspot: self.hotspot.is_some(),
            hotspot_name: HOTSPOT_SSID.into(),
            hotspot_password: self.hotspot.clone().unwrap_or_default(),
            address: self.address.clone(),
            ..Default::default()
        }
    }
}
