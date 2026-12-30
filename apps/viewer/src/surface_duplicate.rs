use crate::App;

impl App {
    pub(crate) fn duplicate_clip_from_controller(&mut self) {
        if let Some((group, clip)) = self.clip.filter(|_| self.song_view) {
            self.clip_act(group, clip, crate::layout::ClipAct::Duplicate);
        }
    }

    pub(crate) fn duplicate_group_from_controller(&mut self, from: usize, to: usize, with_events: bool) {
        let Some(doc) = self.doc.clone() else { return };
        let result = doc.borrow_mut().duplicate_group(from, to, with_events);
        match result {
            Ok(true) => {
                self.saved.remove(&deckard_doc::FileItem::Group(to));
                self.focus_group(to);
            }
            Ok(false) => {}
            Err(error) => self.status = format!("can't duplicate the group: {error}"),
        }
    }

    pub(crate) fn duplicate_sound_from_controller(&mut self, source: (usize, usize), destination: (usize, usize), with_events: bool) {
        let Some(doc) = self.doc.clone() else { return };
        match doc.borrow_mut().duplicate_sound(source, destination, with_events) {
            Ok(true) => {
                let (group, to) = destination;
                self.saved.remove(&deckard_doc::FileItem::Sound(group, to));
                if self.group == group {
                    self.focus_sound(to);
                }
            }
            Ok(false) => {}
            Err(error) => self.status = format!("can't duplicate the sound: {error}"),
        }
    }
}
