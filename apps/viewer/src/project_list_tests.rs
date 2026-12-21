//! The browser's PROJECTS lists projects copied into the Projects folders while DECKARD
//! runs (over the network, or by a desktop's sync), without a restart.

use crate::browser::BrowseAct;
use deckard_library::Kind;

fn names(app: &mut crate::App) -> Vec<String> {
    app.browse(BrowseAct::Kind(Kind::Project));
    app.browser.wait();
    app.browser.results.items.iter().map(|i| i.name.clone()).collect()
}

#[test]
fn a_project_copied_in_is_listed_when_projects_opens() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut app = crate::App { user_dir_override: Some(dir.join("Maschine 3")), ..Default::default() };
    let ni = deckard_library::testing::fixture(dir);
    app.browser.start(Some(ni), dir.join("library.db3"), Vec::new());
    app.browse(BrowseAct::User(true));
    assert!(names(&mut app).is_empty(), "none yet");
    for file in ["Maschine 3/Projects/drones.mxprj", "Maschine 3/Projects/Live/set.mxprj", "Maschine 2/Projects/old.mxprj"] {
        let file = dir.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, b"").unwrap();
    }
    std::fs::write(dir.join("Maschine 3/Projects/._drones.mxprj"), b"").unwrap();
    app.browse(BrowseAct::Kind(Kind::Group));
    let mut listed = names(&mut app);
    listed.sort();
    assert_eq!(listed, ["drones", "old", "set"]);
}
