//! Lua, coloured for the script workshop's editor: comments, strings, numbers and
//! keywords, found by a scanner small enough to run on every keystroke.

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{Color32, FontId};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Plain,
    Comment,
    Text,
    Number,
    Keyword,
}

const KEYWORDS: &[&str] = &[
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in", "local", "nil", "not", "or", "repeat",
    "return", "then", "true", "until", "while",
];

/// Where a long bracket (`[[`, `[==[`) opening at `at` closes: past its `]]`, or the end.
fn long_bracket(b: &[u8], at: usize) -> Option<usize> {
    if b.get(at) != Some(&b'[') {
        return None;
    }
    let mut level = 0;
    while b.get(at + 1 + level) == Some(&b'=') {
        level += 1;
    }
    if b.get(at + 1 + level) != Some(&b'[') {
        return None;
    }
    let mut i = at + 2 + level;
    while i < b.len() {
        if b[i] == b']' && b[i + 1..].iter().take(level).all(|c| *c == b'=') && b.get(i + 1 + level) == Some(&b']') {
            return Some(i + 2 + level);
        }
        i += 1;
    }
    Some(b.len())
}

/// `text` as runs of one kind each, in order, covering all of it.
pub fn runs(text: &str) -> Vec<(Kind, Range<usize>)> {
    let b = text.as_bytes();
    let mut out: Vec<(Kind, Range<usize>)> = Vec::new();
    let mut push = |kind: Kind, range: Range<usize>| match out.last_mut() {
        Some((k, r)) if *k == kind && r.end == range.start => r.end = range.end,
        _ => out.push((kind, range)),
    };
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let end = if c == b'-' && b.get(i + 1) == Some(&b'-') {
            let end = long_bracket(b, i + 2).unwrap_or_else(|| b[i..].iter().position(|c| *c == b'\n').map_or(b.len(), |n| i + n));
            push(Kind::Comment, i..end);
            end
        } else if c == b'"' || c == b'\'' {
            let mut j = i + 1;
            while j < b.len() && b[j] != c && b[j] != b'\n' {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            let end = (j + 1).min(b.len());
            push(Kind::Text, i..end);
            end
        } else if let Some(end) = long_bracket(b, i) {
            push(Kind::Text, i..end);
            end
        } else if c.is_ascii_digit() {
            let end = b[i..].iter().position(|c| !(c.is_ascii_alphanumeric() || *c == b'.')).map_or(b.len(), |n| i + n);
            push(Kind::Number, i..end);
            end
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let end = b[i..].iter().position(|c| !(c.is_ascii_alphanumeric() || *c == b'_')).map_or(b.len(), |n| i + n);
            push(if KEYWORDS.contains(&&text[i..end]) { Kind::Keyword } else { Kind::Plain }, i..end);
            end
        } else {
            // (One whole character: the text is cut only where a character starts.)
            let end = (i + 1..=b.len()).find(|e| text.is_char_boundary(*e)).unwrap_or(b.len());
            push(Kind::Plain, i..end);
            end
        };
        i = end.max(i + 1);
    }
    out
}

fn colour(kind: Kind, plain: Color32) -> Color32 {
    match kind {
        Kind::Plain => plain,
        Kind::Comment => Color32::from_rgb(0x6c, 0x7a, 0x89),
        Kind::Text => Color32::from_rgb(0xc3, 0xe8, 0x8d),
        Kind::Number => Color32::from_rgb(0xf7, 0x8c, 0x6c),
        Kind::Keyword => Color32::from_rgb(0xc7, 0x92, 0xea),
    }
}

/// `text` laid out for the editor, each run in its colour.
pub fn job(text: &str, font: FontId, plain: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (kind, range) in runs(text) {
        job.append(&text[range], 0.0, TextFormat { font_id: font.clone(), color: colour(kind, plain), ..Default::default() });
    }
    job
}
