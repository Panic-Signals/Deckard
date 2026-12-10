//! LED output report 0x80 for Maschine Mikro MK2 (78 8-bit values).

/// Button LED brightness levels (0-127).
pub const OFF: u8 = 0;
pub const DIM: u8 = 4;
pub const ON: u8 = 127;

pub const LED_F1: usize = 0;
pub const LED_F2: usize = 1;
pub const LED_F3: usize = 2;
pub const LED_CONTROL: usize = 3;
pub const LED_NAV: usize = 4;
pub const LED_LEFT: usize = 5;
pub const LED_RIGHT: usize = 6;
pub const LED_MAIN: usize = 7;
pub const LED_GROUP_R: usize = 8;
pub const LED_GROUP_G: usize = 9;
pub const LED_GROUP_B: usize = 10;
pub const LED_BROWSE: usize = 11;
pub const LED_SAMPLING: usize = 12;
pub const LED_NOTE_REPEAT: usize = 13;
pub const LED_RESTART: usize = 14;
pub const LED_TRANSPORT_LEFT: usize = 15;
pub const LED_TRANSPORT_RIGHT: usize = 16;
pub const LED_GRID: usize = 17;
pub const LED_PLAY: usize = 18;
pub const LED_REC: usize = 19;
pub const LED_ERASE: usize = 20;
pub const LED_SHIFT: usize = 21;
pub const LED_SCENE: usize = 22;
pub const LED_PATTERN: usize = 23;
pub const LED_PAD_MODE: usize = 24;
pub const LED_VIEW: usize = 25;
pub const LED_DUPLICATE: usize = 26;
pub const LED_SELECT: usize = 27;
pub const LED_SOLO: usize = 28;
pub const LED_MUTE: usize = 29;
pub const LED_PADS_RGB: usize = 30; // 16 * 3 bytes

pub fn button_led(name: &str) -> Option<usize> {
    Some(match name {
        "F1" | "BUTTON_F1" => LED_F1,
        "F2" | "BUTTON_F2" => LED_F2,
        "F3" | "BUTTON_F3" => LED_F3,
        "CONTROL" | "BUTTON_CONTROL" => LED_CONTROL,
        "NAV" | "BUTTON_NAV" => LED_NAV,
        "LEFT" | "BUTTON_LEFT" => LED_LEFT,
        "RIGHT" | "BUTTON_RIGHT" => LED_RIGHT,
        "MAIN" | "BUTTON_MAIN" => LED_MAIN,
        "BROWSE" | "BUTTON_BROWSE" => LED_BROWSE,
        "SAMPLING" | "BUTTON_SAMPLING" => LED_SAMPLING,
        "NOTE_REPEAT" | "BUTTON_NOTE_REPEAT" => LED_NOTE_REPEAT,
        "RESTART" | "BUTTON_RESTART" => LED_RESTART,
        "TRANSPORT_LEFT" | "BUTTON_TRANSPORT_LEFT" => LED_TRANSPORT_LEFT,
        "TRANSPORT_RIGHT" | "BUTTON_TRANSPORT_RIGHT" => LED_TRANSPORT_RIGHT,
        "GRID" | "BUTTON_GRID" => LED_GRID,
        "PLAY" | "BUTTON_PLAY" => LED_PLAY,
        "REC" | "BUTTON_REC" => LED_REC,
        "ERASE" | "BUTTON_ERASE" => LED_ERASE,
        "SHIFT" | "BUTTON_SHIFT" => LED_SHIFT,
        "SCENE" | "BUTTON_SCENE" => LED_SCENE,
        "PATTERN" | "BUTTON_PATTERN" => LED_PATTERN,
        "PAD_MODE" | "BUTTON_PAD_MODE" => LED_PAD_MODE,
        "VIEW" | "NAVIGATE" | "BUTTON_NAVIGATE" => LED_VIEW,
        "DUPLICATE" | "BUTTON_DUPLICATE" => LED_DUPLICATE,
        "SELECT" | "BUTTON_SELECT" => LED_SELECT,
        "SOLO" | "BUTTON_SOLO" => LED_SOLO,
        "MUTE" | "BUTTON_MUTE" => LED_MUTE,
        _ => return None,
    })
}

/// 78-byte LED payload (report 0x80 without report id).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Leds {
    pub bytes: [u8; 78],
}

impl Default for Leds {
    fn default() -> Self {
        Self { bytes: [0; 78] }
    }
}

impl Leds {
    pub fn blank() -> Self {
        Self::default()
    }

    pub fn set_button(&mut self, name: &str, brightness: u8) {
        if let Some(i) = button_led(name) {
            self.bytes[i] = brightness.min(127);
        }
    }

    pub fn set_group_rgb(&mut self, r: u8, g: u8, b: u8) {
        self.bytes[LED_GROUP_R] = r.min(127);
        self.bytes[LED_GROUP_G] = g.min(127);
        self.bytes[LED_GROUP_B] = b.min(127);
    }

    /// Set pad RGB by hardware pad index (0=top-left, 12=bottom-left).
    pub fn set_pad_rgb_index(&mut self, pad_index: usize, r: u8, g: u8, b: u8) {
        if pad_index >= 16 {
            return;
        }
        let base = LED_PADS_RGB + pad_index * 3;
        self.bytes[base] = r.min(127);
        self.bytes[base + 1] = g.min(127);
        self.bytes[base + 2] = b.min(127);
    }

    /// Set pad RGB by printed pad number (1=bottom-left).
    pub fn set_pad_rgb(&mut self, pad_number: usize, r: u8, g: u8, b: u8) {
        if pad_number == 0 || pad_number > 16 {
            return;
        }
        let n = pad_number - 1;
        let row_from_bottom = n / 4;
        let col = n % 4;
        let row_from_top = 3 - row_from_bottom;
        let idx = row_from_top * 4 + col;
        self.set_pad_rgb_index(idx, r, g, b);
    }

    pub fn scaled(&self, brightness: u8) -> Self {
        let mut out = *self;
        for b in &mut out.bytes {
            *b = ((*b as u16 * brightness as u16) / 127).min(127) as u8;
        }
        out
    }

    pub fn as_bytes(&self) -> &[u8; 78] {
        &self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leds_clamp_values_and_reject_invalid_pads() {
        let mut leds = Leds::blank();
        leds.set_button("BUTTON_PLAY", 255);
        leds.set_button("not a button", 127);
        leds.set_group_rgb(255, 128, 1);
        leds.set_pad_rgb_index(16, 1, 2, 3);
        leds.set_pad_rgb_index(0, 255, 128, 1);
        leds.set_pad_rgb(0, 1, 2, 3);
        leds.set_pad_rgb(17, 1, 2, 3);
        assert_eq!(leds.bytes[LED_PLAY], 127);
        assert_eq!(&leds.bytes[LED_GROUP_R..LED_GROUP_R + 3], &[127, 127, 1]);
        assert_eq!(&leds.bytes[LED_PADS_RGB..LED_PADS_RGB + 3], &[127, 127, 1]);
        assert_eq!(leds.scaled(255).bytes[LED_PLAY], 127);
        assert_eq!(leds.scaled(0).bytes[LED_PLAY], 0);
    }
}
