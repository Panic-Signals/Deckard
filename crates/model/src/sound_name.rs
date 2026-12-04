//! A sound's name: Maschine names an empty sound "Sound N", so the name alone doesn't
//! say that a sound has been set up.

use crate::Sound;

impl Sound {
    /// Whether the sound was given a name: not blank (as in older DECKARD projects) and
    /// not Maschine's "Sound N" for an empty sound.
    pub fn has_own_name(&self) -> bool {
        match self.name.strip_prefix("Sound ") {
            Some(n) => n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()),
            None => !self.name.is_empty(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::Sound;

    #[test]
    fn a_blank_or_sound_n_name_is_not_the_sounds_own() {
        let named = |name: &str| Sound { name: name.into(), ..Sound::default() }.has_own_name();
        assert!(!named("") && !named("Sound 1") && !named("Sound 16"));
        assert!(named("Kick") && named("Sound") && named("Sound 1b") && named("Sound FX") && named("Sound "));
    }
}
