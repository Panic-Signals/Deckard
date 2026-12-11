//! Resolve optional product cache tags within the same installation provider.
use crate::preset_tags::{self, PresetTags};
use deckard_ni_content::PresetDatabase;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(crate) struct NativeTagSources {
    caches: HashMap<PresetDatabase, HashMap<PathBuf, Option<PresetTags>>>,
}

impl NativeTagSources {
    pub(crate) fn for_file(&mut self, sources: &[PresetDatabase], canonical: &Path, issues: &mut Vec<String>) -> Option<&PresetTags> {
        let ext = canonical.extension()?;
        let source = sources.iter().find(|s| ext.eq_ignore_ascii_case(s.extension))?;
        let cache = self.caches.entry(source.clone()).or_insert_with(|| {
            let mut resolved = HashMap::new();
            match preset_tags::read(&source.file) {
                Ok(presets) => {
                    for (raw, tags) in presets {
                        if let Some(path) = source.resolve_preset(&raw) {
                            resolved.entry(path).and_modify(|entry| *entry = None).or_insert(tags);
                        }
                    }
                }
                Err(error) => issues.push(format!("Optional preset tags ({}): {error}", source.file.display())),
            }
            resolved
        });
        cache.get(canonical)?.as_ref()
    }
}
