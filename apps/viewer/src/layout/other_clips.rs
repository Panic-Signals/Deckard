//! The pattern editor in the Song view shows the whole of the group's lane: the
//! selected clip's notes are edited, and the notes of the group's other clips are
//! drawn around them where they play.

use super::*;

/// The notes of the focused group's clips other than the selected one, at positions
/// in the selected clip's own time (so that what places its notes places these).
/// Nothing unless a clip of the focused group is selected.
pub fn notes(p: &Project, app: &App) -> Vec<Note> {
    let Some((g, picked)) = app.clip.filter(|(g, _)| *g == app.group) else { return Vec::new() };
    let Some(grp) = p.groups.get(g) else { return Vec::new() };
    let Some(sel) = grp.clips.get(picked) else { return Vec::new() };
    let Some(sel_start) = grp.clip_patterns.get(sel.pattern).map(|pt| pt.start) else { return Vec::new() };
    let mut out = Vec::new();
    for (c, clip) in grp.clips.iter().enumerate() {
        let Some(pt) = grp.clip_patterns.get(clip.pattern).filter(|_| c != picked) else { continue };
        for n in &pt.notes {
            let local = n.position - pt.start;
            if (0..clip.length).contains(&local) {
                out.push(Note { position: clip.position + local - sel.position + sel_start, ..*n });
            }
        }
    }
    out
}
