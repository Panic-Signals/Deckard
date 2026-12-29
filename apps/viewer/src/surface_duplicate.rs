use crate::App;

impl App {
    pub(crate) fn duplicate_sound_from_controller(&mut self, group: usize, from: usize, to: usize) {
        let Some(doc) = self.doc.clone() else { return };
        match doc.borrow_mut().duplicate_sound(group, from, to) {
            Ok(true) => {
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
