use crate::App;

impl App {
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
