//! SSH on the Maschine+ (the controller's Settings ▸ WI-FI ▸ SSH), as Maschine+ offers
//! it: on with root's password (one made up, or typed), off again. DECKARD isn't root:
//! it writes the password to a file of its own and starts `deckard-ssh@on.service` (or
//! `@off`), root's jobs that set it and switch sshd on or off, which a polkit rule lets
//! DECKARD's user start (`scripts/maschine-plus/rootfs`). SSH and the password stay as
//! set across restarts; the password is kept (src/secret.rs) also while SSH is off, for the
//! next time, and to show on the display.

use crate::secret;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};

/// What a job found: whether SSH is on, and the password kept; or why it failed.
type Done = Result<(bool, String), String>;

#[derive(Default)]
pub(crate) struct Ssh {
    /// systemctl, and the password's file; none: no SSH to set here.
    tools: Option<(PathBuf, PathBuf)>,
    on: bool,
    /// The password kept (empty: none yet).
    password: String,
    status: String,
    job: Option<Receiver<Done>>,
    /// Asked for while a job ran: done after it.
    next: Option<(bool, String)>,
}

/// The system's systemctl, if it has one.
pub(crate) fn system_systemctl() -> Option<PathBuf> {
    ["/bin/systemctl", "/usr/bin/systemctl"].iter().map(PathBuf::from).find(|p| p.is_file())
}

pub(crate) fn systemctl(path: &PathBuf, args: &[&str]) -> Result<String, String> {
    let out = Command::new(path).args(args).output().map_err(|e| format!("systemctl: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() {
        Ok(text)
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(err.lines().find(|l| !l.trim().is_empty()).unwrap_or("systemctl failed").trim().to_string())
    }
}

/// Whether SSH is on, and the password kept.
fn read(systemctl_path: &PathBuf, file: &PathBuf) -> Done {
    let on = systemctl(systemctl_path, &["is-enabled", "sshd.socket"]).is_ok_and(|s| s == "enabled");
    Ok((on, secret::read(file)))
}

impl crate::App {
    /// Wi-Fi and SSH as the controller's WI-FI tab shows them.
    pub(crate) fn network_view(&self) -> deckard_surface::WifiView {
        deckard_surface::WifiView {
            ssh_available: self.ssh.available(),
            ssh: self.ssh.on(),
            ssh_password: self.ssh.password().to_string(),
            files_available: self.file_server.available(),
            files: self.file_server.on(),
            files_port: self.file_server.port(),
            files_password: self.file_server.password(),
            paired: self.settings.paired_desktops.iter().map(|p| p.name.clone()).collect(),
            ..self.wifi.view()
        }
    }

    /// SSH on with the password the controller typed (none: the one kept), or off.
    pub(crate) fn ssh_set(&mut self, on: bool) {
        let password = self.surface.take_ssh_password().unwrap_or_default();
        self.ssh.set(on, password);
    }
}

impl Ssh {
    pub(crate) fn with(systemctl: PathBuf, password_file: PathBuf) -> Ssh {
        Ssh { tools: Some((systemctl, password_file)), ..Default::default() }
    }

    /// SSH through the drive's root jobs, on the Maschine+ drive only.
    pub(crate) fn from_system(home: Option<PathBuf>) -> Ssh {
        let job = std::path::Path::new("/etc/systemd/system/deckard-ssh@.service");
        match (home, system_systemctl()) {
            (Some(home), Some(ctl)) if job.is_file() => Ssh::with(ctl, home.join("ssh-password")),
            _ => Ssh::default(),
        }
    }

    pub(crate) fn available(&self) -> bool {
        self.tools.is_some()
    }

    pub(crate) fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub(crate) fn on(&self) -> bool {
        self.on
    }

    /// The password kept, on or off.
    pub(crate) fn password(&self) -> &str {
        &self.password
    }

    pub(crate) fn status(&self) -> &str {
        &self.status
    }

    fn start(&mut self, work: impl FnOnce(&PathBuf, &PathBuf) -> Done + Send + 'static) {
        let Some((ctl, file)) = self.tools.clone() else { return };
        if self.job.is_some() {
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(work(&ctl, &file));
        });
        self.job = Some(rx);
    }

    /// Look again whether SSH is on.
    pub(crate) fn refresh(&mut self) {
        self.start(read);
    }

    /// Turn SSH on with `password` (empty: the one kept), or off, keeping `password` for
    /// the next time if there's one.
    pub(crate) fn set(&mut self, on: bool, password: String) {
        if self.job.is_some() {
            self.next = Some((on, password));
            return;
        }
        let typed = !password.is_empty();
        let password = if typed { password } else { self.password.clone() };
        if (on || typed) && !secret::good(&password) {
            self.status = secret::RULE.into();
            return;
        }
        self.start(move |ctl, file| {
            if on || typed {
                secret::write(file, &password).map_err(|e| format!("the password: {e}"))?;
            }
            if on {
                systemctl(ctl, &["start", "deckard-ssh@on.service"])?;
            } else {
                systemctl(ctl, &["start", "deckard-ssh@off.service"])?;
            }
            read(ctl, file)
        });
    }

    /// Take what finished. Whether anything did.
    pub(crate) fn poll(&mut self) -> bool {
        let Some(done) = self.job.as_ref().and_then(|rx| rx.try_recv().ok()) else { return false };
        self.job = None;
        match done {
            Ok((on, password)) => {
                self.status = if on { "SSH on" } else { "SSH off" }.into();
                (self.on, self.password) = (on, password);
            }
            Err(e) => self.status = format!("SSH: {e}"),
        }
        if let Some((on, password)) = self.next.take() {
            self.set(on, password);
        }
        true
    }
}
