//! The Maschine+'s own settings, from a paired desktop: its files in a browser and SSH, each
//! on or off and with a new password (`/_deckard/settings`, src/sync_server.rs; the desktop's
//! side is src/plus/unit.rs). The passwords go there, and never back: the display shows them.

use serde_json::{Value, json};

/// How they are.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Now {
    pub files: bool,
    /// Whether there's a password kept.
    pub files_password: bool,
    pub ssh_available: bool,
    pub ssh: bool,
    pub ssh_password: bool,
    /// Something asked for is still being done.
    pub busy: bool,
}

/// What a desktop asks for: only what's there changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Ask {
    pub files: Option<bool>,
    pub files_password: Option<String>,
    pub ssh: Option<bool>,
    pub ssh_password: Option<String>,
}

impl Now {
    pub(crate) fn to_json(&self) -> Value {
        json!({
            "files": self.files, "files_password": self.files_password, "ssh_available": self.ssh_available,
            "ssh": self.ssh, "ssh_password": self.ssh_password, "busy": self.busy,
        })
    }

    pub(crate) fn from_json(v: &Value) -> Option<Now> {
        let is = |k: &str| v[k].as_bool();
        Some(Now {
            files: is("files")?,
            files_password: is("files_password")?,
            ssh_available: is("ssh_available")?,
            ssh: is("ssh")?,
            ssh_password: is("ssh_password")?,
            busy: is("busy")?,
        })
    }
}

impl Ask {
    pub(crate) fn to_json(&self) -> Value {
        json!({ "files": self.files, "files_password": self.files_password, "ssh": self.ssh, "ssh_password": self.ssh_password })
    }

    pub(crate) fn from_json(v: &Value) -> Ask {
        let text = |k: &str| v[k].as_str().map(str::to_string);
        Ask {
            files: v["files"].as_bool(),
            files_password: text("files_password"),
            ssh: v["ssh"].as_bool(),
            ssh_password: text("ssh_password"),
        }
    }

    /// Why it can't be done, if it can't.
    pub(crate) fn refused(&self, now: &Now) -> Option<&'static str> {
        if [&self.files_password, &self.ssh_password].into_iter().flatten().any(|p| !crate::secret::good(p)) {
            return Some(crate::secret::RULE);
        }
        if (self.ssh.is_some() || self.ssh_password.is_some()) && !now.ssh_available {
            return Some("SSH can't be set there");
        }
        (self.ssh == Some(true) && self.ssh_password.is_none() && !now.ssh_password).then_some("SSH needs a password first")
    }
}

impl crate::App {
    /// Do what desktops asked for, and say how things are now.
    pub(crate) fn unit_settings_tick(&mut self) {
        let asks = self.file_server.sync().lock().unwrap().take_asks();
        for a in asks {
            if a.files.is_some() || a.files_password.is_some() {
                self.files_change(a.files.unwrap_or(self.file_server.on()), a.files_password);
            }
            if a.ssh.is_some() || a.ssh_password.is_some() {
                self.ssh.set(a.ssh.unwrap_or(self.ssh.on()), a.ssh_password.unwrap_or_default());
            }
        }
        let now = Now {
            files: self.file_server.on(),
            files_password: !self.file_server.password().is_empty(),
            ssh_available: self.ssh.available(),
            ssh: self.ssh.on(),
            ssh_password: !self.ssh.password().is_empty(),
            busy: self.ssh.busy(),
        };
        self.file_server.sync().lock().unwrap().set_settings(now);
    }
}
