//! The Song view's menus in the app (`layout::song_menus`): sections made, inserted,
//! cleared and made unique; clips made on a lane, from a pattern or from a scene; the
//! timeline's loop items. The document's side is `deckard_doc`'s arrange and clips.

use crate::App;
use crate::layout::song_menus::{SongAct, selection_span};
use deckard_doc::Target;

impl App {
    /// What the Song view's menus ask for.
    pub fn song_act(&mut self, a: SongAct) {
        let Some(doc) = self.doc.clone() else { return };
        let r: Result<(), String> = match a {
            SongAct::AppendSection => {
                let mut d = doc.borrow_mut();
                let scenes = d.project().scenes.len();
                let mut made = 0;
                let r = if scenes == 0 {
                    d.transaction("Add Section", |d| {
                        let s = d.add_scene()?;
                        made = d.add_section(s)?;
                        Ok(())
                    })
                } else {
                    d.add_section(self.scene.min(scenes - 1)).map(|i| made = i)
                };
                r.map(|_| self.section = Some(made))
            }
            SongAct::CreateSection(i) => {
                let mut scene = 0;
                let r = doc.borrow_mut().transaction("Create Section", |d| {
                    scene = d.add_scene()?;
                    let n = d.add_section(scene)?;
                    d.move_section(n, (i + 1).min(n))
                });
                r.map(|_| {
                    self.focus_scene(scene);
                    self.section = Some(i + 1);
                })
            }
            SongAct::InsertSection(i, s) => {
                let r = doc.borrow_mut().transaction("Insert Section", |d| {
                    let n = d.add_section(s)?;
                    d.move_section(n, i.min(n))
                });
                r.map(|_| self.section = Some(i))
            }
            SongAct::InsertAsClips(i, s) => {
                let mut d = doc.borrow_mut();
                let span = d.project().sections.get(i).map(|sec| (d.project().section_start(i), sec.length));
                match span {
                    Some((start, length)) => d.insert_scene_as_clips(s, start, length),
                    None => Err("no such section".into()),
                }
            }
            SongAct::ClearSection(i) => doc.borrow_mut().clear_section(i),
            SongAct::UniqueSection(i) => {
                let r = doc.borrow_mut().make_section_unique(i);
                r.map(|s| {
                    self.focus_scene(s);
                    self.section = Some(i);
                })
            }
            SongAct::RenameSection(i) => {
                let scene = doc.borrow().project().sections.get(i).and_then(|s| s.scene);
                if let Some(s) = scene {
                    self.section = Some(i);
                    self.renaming = Some(Target::Scene(s));
                }
                Ok(())
            }
            SongAct::InsertClip(g, pi, tick) => {
                let r = doc.borrow_mut().insert_as_clip(g, pi, tick);
                r.map(|c| self.pick_clip(g, c))
            }
            SongAct::PatternToClip(g, pi, i) => {
                let span = {
                    let d = doc.borrow();
                    d.project().sections.get(i).map(|sec| (d.project().section_start(i), sec.length))
                };
                match span {
                    Some((start, length)) => {
                        let r = doc.borrow_mut().convert_to_clip(g, pi, start, length);
                        r.map(|c| self.pick_clip(g, c))
                    }
                    None => Err("no such section".into()),
                }
            }
            SongAct::ClearClip(g, c) => doc.borrow_mut().clear_clip(g, c),
            SongAct::AutoLoop => {
                let span = selection_span(self, doc.borrow().project());
                if let Some((start, end)) = span {
                    self.loop_song(start, end);
                }
                Ok(())
            }
            SongAct::LoopAll => {
                let end = doc.borrow().project().arrangement_length().max(0);
                self.loop_song(0, end);
                Ok(())
            }
        };
        if let Err(e) = r {
            self.status = format!("can't edit the song: {e}");
        }
    }

    /// Select clip `c` of group `g`, and focus its group.
    fn pick_clip(&mut self, g: usize, c: usize) {
        self.clip = Some((g, c));
        if g != self.group {
            self.focus_group(g);
        }
    }

    /// Loop the song from `start` to `end`, turning the loop on.
    fn loop_song(&mut self, start: i64, end: i64) {
        if !self.looping {
            self.set_looping(true);
        }
        self.set_song_loop(start, end);
    }
}
