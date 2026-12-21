//! Which plug-in knobs show their value from the centre: the ones whose parameter says it
//! rests at the middle and goes both ways (a pan, a signed depth).

use super::*;

/// Whether `edit` turns a plug-in parameter that says it is centred.
pub(super) fn plugin(app: &App, edit: &Option<Edit>) -> bool {
    let (key, id) = match edit {
        Some(Edit::Plugin(slot, id, _)) => ((app.chain(), *slot), *id),
        Some(Edit::PluginIn(chain, slot, id, _)) => ((*chain, *slot), *id),
        _ => return false,
    };
    let Some(view) = app.plugin_views.get(&key) else { return false };
    view.pages.iter().flat_map(|pg| pg.knobs.iter().flatten()).any(|(info, ..)| info.id == id && info.centred)
}
