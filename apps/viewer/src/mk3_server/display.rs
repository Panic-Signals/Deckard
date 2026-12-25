use deckard_surface::{DrawOp, SCREEN_HEIGHT, SCREEN_WIDTH};
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct Display<'a> {
    text: [Vec<&'a str>; 2],
    buttons: [Option<Value>; 8],
    encoders: [Vec<&'a str>; 8],
    result: Option<&'a str>,
}

impl<'a> Display<'a> {
    pub(super) fn from_ops(ops: &'a [DrawOp]) -> Self {
        let mut display = Self::default();
        for op in ops {
            match op {
                DrawOp::Text { x, y, text, .. } => display.add_text(*x, *y, text),
                DrawOp::DisplayButton { index, title, disabled, selected } => {
                    display.buttons[*index] = Some(json!({ "title": title.trim(), "disabled": disabled, "selected": selected }));
                }
                DrawOp::FocusedResult(title) => display.result = Some(title),
                _ => {}
            }
        }
        display
    }

    pub(super) fn json(&self) -> Value {
        json!({ "text": self.text, "buttons": self.buttons, "encoders": self.encoders, "result": self.result })
    }

    fn add_text(&mut self, x: i32, y: i32, text: &'a str) {
        let (width, height) = (SCREEN_WIDTH as i32, SCREEN_HEIGHT as i32);
        let text = text.trim();
        if text.is_empty() || !(0..width).contains(&x) || !(0..=height).contains(&y) {
            return;
        }
        self.text[(x / (width / 2)) as usize].push(text);
        // Parameter labels and values run across the bottom of both screens.
        if y >= 225 {
            self.encoders[(x / (width / 8)) as usize].push(text);
        }
    }
}
