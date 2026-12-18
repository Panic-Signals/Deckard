//! SSH on the Maschine+ (the controller's Settings ▸ WI-FI ▸ SSH), as Maschine+ offers
//! it: on with root's password (one made up, or typed), off again. DECKARD isn't root:
//! it writes the password to a file of its own and starts `deckard-ssh@on.service` (or
//! `@off`), root's jobs that set it and switch sshd on or off, which a polkit rule lets
//! DECKARD's user start (`scripts/maschine-plus/rootfs`). SSH and the password stay as
//! set across restarts; the password is kept to show on the display.

use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};

/// What a job found: SSH on (with its password) or off, or why it failed.
type Done = Result<Option<String>, String>;

#[derive(Default)]
pub(crate) struct Ssh {
    /// systemctl, and the password's file; none: no SSH to set here.
    tools: Option<(PathBuf, PathBuf)>,
    /// On, with its password.
    password: Option<String>,
    status: String,
    job: Option<Receiver<Done>>,
}

fn systemctl(path: &PathBuf, args: &[&str]) -> Result<String, String> {
    let out = Command::new(path).args(args).output().map_err(|e| format!("systemctl: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() {
        Ok(text)
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(err.lines().find(|l| !l.trim().is_empty()).unwrap_or("systemctl failed").trim().to_string())
    }
}

/// Whether SSH is on, and its password if DECKARD set it.
fn read(systemctl_path: &PathBuf, file: &PathBuf) -> Done {
    let on = systemctl(systemctl_path, &["is-enabled", "sshd.socket"]).is_ok_and(|s| s == "enabled");
    Ok(on.then(|| std::fs::read_to_string(file).unwrap_or_default().trim().to_string()))
}

fn write_private(file: &PathBuf, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let _ = std::fs::remove_file(file);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(file)?;
    f.write_all(text.as_bytes())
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
            paired: self.settings.paired_desktops.iter().map(|p| p.name.clone()).collect(),
            ..self.wifi.view()
        }
    }

    /// SSH on with the password the controller typed, or off.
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
        match (home, ["/bin/systemctl", "/usr/bin/systemctl"].iter().map(PathBuf::from).find(|p| p.is_file())) {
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
        self.password.is_some()
    }

    /// The password, while it's on.
    pub(crate) fn password(&self) -> &str {
        self.password.as_deref().unwrap_or("")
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

    /// Turn SSH on with `password` (8 characters at least), or off.
    pub(crate) fn set(&mut self, on: bool, password: String) {
        if on && password.chars().count() < 8 {
            self.status = "The password needs 8 characters at least".into();
            return;
        }
        self.start(move |ctl, file| {
            if on {
                write_private(file, &password).map_err(|e| format!("the password: {e}"))?;
                systemctl(ctl, &["start", "deckard-ssh@on.service"])?;
            } else {
                systemctl(ctl, &["start", "deckard-ssh@off.service"])?;
                let _ = std::fs::remove_file(file);
            }
            read(ctl, file)
        });
    }

    /// Take what finished. Whether anything did.
    pub(crate) fn poll(&mut self) -> bool {
        let Some(done) = self.job.as_ref().and_then(|rx| rx.try_recv().ok()) else { return false };
        self.job = None;
        match done {
            Ok(p) => {
                self.status = if p.is_some() { "SSH on" } else { "SSH off" }.into();
                self.password = p;
            }
            Err(e) => self.status = format!("SSH: {e}"),
        }
        true
    }
}
