//! Syncing the desktop with a Maschine+ running DECKARD
//! (docs/superpowers/specs/2026-12-18-desktop-sync-design.md): finding it, pairing, and
//! copying libraries, Maschine content, projects and Linux plug-ins over Wi-Fi or to its
//! SD card in a card reader; projects changed on the Maschine+ come back.

pub(crate) mod card;
#[cfg(test)]
#[path = "plus/card_tests.rs"]
mod card_tests;
pub(crate) mod desk;
#[cfg(test)]
#[path = "plus/desk_tests.rs"]
mod desk_tests;
pub(crate) mod find;
pub(crate) mod job;
#[cfg(test)]
#[path = "plus/job_tests.rs"]
mod job_tests;
pub(crate) mod places;
pub(crate) mod plan;
#[cfg(test)]
#[path = "plus/plan_tests.rs"]
mod plan_tests;
pub(crate) mod store;
#[cfg(test)]
#[path = "plus/store_tests.rs"]
mod store_tests;
pub(crate) mod window;
#[cfg(test)]
#[path = "plus/window_tests.rs"]
mod window_tests;

use card::Card;
use desk::Library;
use plan::Stamp;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

/// Where a sync copies to.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Target {
    Wifi(store::Unit),
    Reader(PathBuf),
}

impl Target {
    pub(crate) fn card(&self) -> Box<dyn Card> {
        match self {
            Target::Wifi(u) => Box::new(card::Wifi::new(&u.address, &u.token)),
            Target::Reader(root) => Box::new(card::Reader { root: root.clone() }),
        }
    }
}

/// What a background request brought.
pub(crate) enum Answer {
    /// A Maschine+ answered at an address typed in.
    Hello(find::Found),
    /// It shows a pairing code.
    CodeShown,
    Paired(store::Unit),
    /// The desktop's side and the card's, looked at.
    Looked(Box<Look>),
    Synced(job::Outcome),
    Failed(String),
}

pub(crate) struct Look {
    pub libraries: Vec<Library>,
    pub plugins: Vec<PathBuf>,
    pub projects: Vec<(PathBuf, Stamp)>,
    pub survey: Result<job::Survey, String>,
}

/// The Maschine+ window's state (menu ▸ File ▸ Maschine+…).
#[derive(Default)]
pub(crate) struct Plus {
    pub open: bool,
    finder: Option<find::Finder>,
    store: Option<store::Store>,
    /// Units answering at addresses typed in.
    typed: Vec<find::Found>,
    address: String,
    /// Pairing with (address, name): the code as typed.
    pairing: Option<(String, String, String)>,
    target: Option<Target>,
    look: Option<Look>,
    pending: Vec<Receiver<Answer>>,
    running: Option<Arc<job::Progress>>,
    readers: Vec<PathBuf>,
    message: String,
    /// How the last sync went (whether well, and in words), until the next.
    result: Option<(bool, String)>,
}

impl Plus {
    fn store(&mut self) -> &mut store::Store {
        self.store.get_or_insert_with(|| crate::menu::settings_dir().map(|d| store::Store::load(&d)).unwrap_or_default())
    }

    fn save(&mut self) {
        if let (Some(dir), Some(s)) = (crate::menu::settings_dir(), &self.store)
            && let Err(e) = s.save(&dir)
        {
            self.message = format!("can't save the sync's settings: {e}");
        }
    }

    /// Run `f` off the UI thread; its answer comes to [`Plus::poll`].
    fn ask(&mut self, f: impl FnOnce() -> Answer + Send + 'static) {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("maschine-plus-sync".into())
            .spawn(move || {
                let _ = tx.send(f());
            })
            .ok();
        self.pending.push(rx);
    }

    fn busy(&self) -> bool {
        !self.pending.is_empty()
    }
}

impl crate::App {
    /// The libraries this computer has: those from Preferences and NI's installed ones.
    fn plus_library_folders(&self) -> Vec<PathBuf> {
        let mut out = self.settings.library_folders.clone();
        if let Some(s) = &self.ni_library.snapshot {
            out.extend(
                deckard_ni_content::select_installations(&s.report)
                    .into_iter()
                    .filter(|i| i.availability == deckard_ni_content::Availability::Available)
                    .filter_map(|i| i.root),
            );
        }
        out
    }

    /// Where Linux plug-ins are looked for: the folder chosen for them, and the usual
    /// plug-in folders.
    fn plus_plugin_folders(&mut self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = self.plus.store().plugins_folder.iter().cloned().collect();
        dirs.extend(deckard_plugins::module::search_paths());
        dirs
    }

    /// The person's choices, for a sync or a look.
    fn plus_choice(&mut self, look: &Look) -> job::Choice {
        let folders = desk::user_folders(&self.user_dir());
        let s = self.plus.store().clone();
        job::Choice {
            folders,
            kinds: s.kinds.iter().filter_map(|k| desk::Kind::from_key(k)).collect(),
            pictures: if s.pictures { crate::plugin_pictures::ni_image_root() } else { None },
            libraries: look.libraries.clone(),
            chosen_libraries: s.libraries.clone(),
            libraries_to_card: s.libraries_to_card,
            sample_folders: s.sample_folders.clone(),
            projects: desk::desks(&look.projects, &|p| s.projects.iter().any(|c| c == p)),
            plugins: s.plugins.iter().filter(|p| look.plugins.contains(p)).cloned().collect(),
            records: s.records.clone(),
            left: s.left.clone(),
        }
    }

    /// Look at this computer's side and the card's (sizes take a while: off the UI thread).
    pub(crate) fn plus_look(&mut self) {
        let Some(target) = self.plus.target.clone() else { return };
        let library_folders = self.plus_library_folders();
        let plugin_dirs = self.plus_plugin_folders();
        let folders = desk::user_folders(&self.user_dir());
        let recent = self.recent.clone();
        let mut files = desk::Files { samples: self.samples.empty_with_libraries() };
        let mut choice =
            self.plus_choice(&Look { libraries: Vec::new(), plugins: Vec::new(), projects: Vec::new(), survey: Err(String::new()) });
        self.plus.message = "Looking…".into();
        self.plus.ask(move || {
            let libraries = desk::libraries(&library_folders);
            let plugins = desk::linux_plugins(&plugin_dirs);
            let projects = desk::projects(&folders, &recent);
            choice.libraries = libraries.clone();
            choice.projects = desk::desks(&projects, &|_| false);
            // (Every library a project uses that the card hasn't: the window leaves out
            // those chosen.)
            choice.chosen_libraries.clear();
            // (Sized whether chosen or not.)
            choice.pictures = crate::plugin_pictures::ni_image_root();
            let survey = job::survey(target.card().as_ref(), &choice, &mut files);
            Answer::Looked(Box::new(Look { libraries, plugins, projects, survey }))
        });
    }

    /// Everything ticked (every kind, project, library and Linux plug-in, the pictures),
    /// remembered, then synced.
    pub(crate) fn plus_sync_all(&mut self) {
        let Some(look) = self.plus.look.take() else { return };
        self.plus.store().tick_all(&look);
        self.plus.look = Some(look);
        self.plus.save();
        self.plus_sync();
    }

    pub(crate) fn plus_sync(&mut self) {
        let (Some(target), Some(look)) = (self.plus.target.clone(), self.plus.look.take()) else { return };
        let choice = self.plus_choice(&look);
        self.plus.look = Some(look);
        let mut files = desk::Files { samples: self.samples.empty_with_libraries() };
        let progress = Arc::new(job::Progress::default());
        self.plus.running = Some(progress.clone());
        self.plus.result = None;
        self.plus.ask(move || Answer::Synced(job::run(target.card().as_ref(), &choice, &mut files, &progress)));
    }

    /// Take what background requests brought.
    fn plus_poll(&mut self) {
        let mut answers = Vec::new();
        self.plus.pending.retain(|rx| match rx.try_recv() {
            Ok(a) => {
                answers.push(a);
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(_) => false,
        });
        for a in answers {
            match a {
                Answer::Hello(f) => {
                    self.plus.typed.retain(|t| t.address != f.address);
                    self.plus.message = format!("found {}", f.name);
                    self.plus.typed.push(f);
                }
                Answer::CodeShown => self.plus.message = "Type the code the Maschine+ shows.".into(),
                Answer::Paired(u) => {
                    let s = self.plus.store();
                    s.units.retain(|x| x.address != u.address);
                    s.units.push(u.clone());
                    self.plus.save();
                    self.plus.pairing = None;
                    self.plus.message = format!("paired with {}", u.name);
                    self.plus.target = Some(Target::Wifi(u));
                    self.plus_look();
                }
                Answer::Looked(l) => {
                    self.plus.message = match &l.survey {
                        Ok(_) => String::new(),
                        Err(e) => e.clone(),
                    };
                    self.plus.look = Some(*l);
                }
                Answer::Synced(o) => {
                    self.plus.running = None;
                    let s = self.plus.store();
                    s.records = o.records;
                    s.left = o.left;
                    self.plus.save();
                    let text = if o.cancelled {
                        format!("Cancelled: {} files copied (the next sync goes on from there)", o.copied)
                    } else if o.errors.is_empty() {
                        format!("Synced: {} files copied", o.copied)
                    } else if o.copied == 0 {
                        o.errors.join("; ")
                    } else {
                        format!("{} files copied; {}", o.copied, o.errors.join("; "))
                    };
                    // (Beside the messages, which the look that follows replaces.)
                    self.plus.result = Some((o.errors.is_empty(), text));
                    self.plus_look();
                }
                Answer::Failed(e) => self.plus.message = e,
            }
        }
    }

    /// Samples brought back from a Maschine+ are looked for under the user folder's
    /// `From Maschine+` (the project still names them on the Maschine+'s card).
    pub(crate) fn plus_mirror(&mut self) {
        let to = self.user_dir().join(plan::FROM_MASCHINE);
        let stick = deckard_engine::library::Mirror { prefix: plan::STICK_MOUNT.into(), to: to.join(card::STICK) };
        let card = deckard_engine::library::Mirror { prefix: plan::CARD_MOUNT.into(), to };
        for m in [card, stick] {
            if !self.samples.mirrors.contains(&m) {
                self.samples.mirrors.push(m);
            }
        }
    }
}
