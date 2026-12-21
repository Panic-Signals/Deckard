//! The pattern editor in the Song view shows the whole of the group's lane: the
//! selected clip's notes are edited, and the notes of the group's other clips are
//! drawn around them where they play. Pressing the mouse inside another clip's span
//! selects that clip, so the click or drag that follows edits it.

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

/// The clip of the focused group, other than the selected one, playing at song tick
/// `tick`. Nothing unless a clip of the focused group is selected.
pub fn at(p: &Project, app: &App, tick: i64) -> Option<usize> {
    let (g, picked) = app.clip.filter(|(g, _)| *g == app.group)?;
    let clips = &p.groups.get(g)?.clips;
    clips.iter().enumerate().position(|(c, clip)| c != picked && (clip.position..clip.position + clip.length).contains(&tick))
}

/// The button going down on the editor's grid (`resp`) inside another clip's span
/// selects that clip. The click or drag is recognised on a later frame, when the
/// editor is already in that clip's time.
pub fn pick(ui: &Ui, p: &Project, app: &App, resp: &Response, tick_at: &dyn Fn(f32) -> f64, acts: &mut Vec<Act>) {
    if ui.input(|i| i.pointer.primary_pressed())
        && resp.is_pointer_button_down_on()
        && let Some(pos) = ui.input(|i| i.pointer.press_origin())
        && let Some(c) = at(p, app, tick_at(pos.x).floor() as i64)
    {
        acts.push(Act::Clip(app.group, c, ClipAct::Select));
    }
}

/// Where the last clip of the focused group ends: the editor reaches that far.
pub fn end(p: &Project, app: &App) -> i64 {
    p.groups.get(app.group).into_iter().flat_map(|g| &g.clips).map(|c| c.position + c.length).max().unwrap_or(0)
}
