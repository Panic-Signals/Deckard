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
                let length = 4 * d.project().bar_length().max(1);
                d.add_empty_section(length).map(|i| self.section = Some(i))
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
            SongAct::ClearScene(s) => {
                if self.scene == s {
                    self.settle_active_grow();
                }
                doc.borrow_mut().transaction("Clear Scene", |d| {
                    let patterns = d.project().scenes.get(s).ok_or("no such scene")?.patterns.clone();
                    for (g, _) in patterns {
                        d.assign_pattern(s, g, None)?;
                    }
                    Ok(())
                })
            }
            SongAct::ClearSection(i) => doc.borrow_mut().clear_section(i),
            SongAct::UniqueScene(s) => {
                self.settle_active_grow();
                let result = doc.borrow_mut().make_scene_unique(s);
                result.map(|_| {
                    // Select as a tab click would. While another scene plays, the
                    // queued launch keeps Follow from taking the editor back to it.
                    self.launch_scene(s);
                    if self.scene_pattern(self.group).is_none() {
                        let first = doc.borrow().project().scenes[s].patterns.first().copied();
                        if let Some((g, _)) = first {
                            self.focus_group(g);
                        }
                    }
                })
            }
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

    /// Recording in the Song view with a clip of the focused group selected: what is
    /// played goes into the clips, so REC makes no pattern for the scene (which would
    /// take the editor away from the clip).
    pub(crate) fn records_into_clips(&self) -> bool {
        self.song_view && self.clip.is_some_and(|(g, _)| g == self.group)
    }

    /// A note was recorded into pattern `pi` of group `g`: when that is a clip's, of
    /// the focused group, the clip is selected, so the editor shows what is played as
    /// it is played.
    pub(crate) fn show_recorded_clip(&mut self, g: usize, pi: usize) {
        if g != self.group || pi < deckard_doc::CLIP {
            return;
        }
        let Some(doc) = &self.doc else { return };
        let c = doc.borrow().project().groups.get(g).and_then(|x| x.clips.iter().position(|c| c.pattern == pi - deckard_doc::CLIP));
        if let Some(c) = c {
            self.clip = Some((g, c));
        }
    }
}
