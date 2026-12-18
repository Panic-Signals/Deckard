use super::desk::Library;
use super::plan::Stamp;
use super::*;
use crate::App;
use eframe::egui;
use egui_kittest::Harness;
use std::path::PathBuf;

/// The window with a card chosen and looked at: `DECKARD_RENDER_DIR=… cargo test … render_maschine_plus_window -- --ignored`.
#[test]
#[ignore]
fn render_maschine_plus_window() {
    let Some(dir) = std::env::var_os("DECKARD_RENDER_DIR").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = App { settings: crate::settings::Settings::default(), model: "M3".into(), ..Default::default() };
    app.new_project();
    let song = PathBuf::from("/Users/a/Maschine 3/Projects/Night Drive.mxprj");
    app.plus = Plus {
        open: true,
        store: Some(store::Store {
            units: vec![store::Unit { name: "DECKARD on deckard-plus".into(), address: "192.168.1.81".into(), token: "t".into() }],
            libraries: vec!["Maschine 2 Factory Library".into()],
            user_content: true,
            projects: vec![song.clone()],
            ..Default::default()
        }),
        target: Some(Target::Wifi(store::Unit {
            name: "DECKARD on deckard-plus".into(),
            address: "192.168.1.81".into(),
            token: "t".into(),
        })),
        look: Some(Look {
            libraries: vec![
                Library { name: "Deep Matter".into(), path: "/Users/Shared/Deep Matter".into(), size: 12_400_000_000 },
                Library { name: "Maschine 2 Factory Library".into(), path: "/Users/Shared/M2".into(), size: 7_900_000_000 },
            ],
            plugins: vec![PathBuf::from("/Users/a/Linux plug-ins/Surge XT.vst3")],
            projects: vec![
                (song.clone(), Stamp { size: 412_000, modified: 1 }),
                ("/Users/a/Beats/Sketch.mxprj".into(), Stamp { size: 90_000, modified: 1 }),
            ],
            survey: Ok(job::Survey {
                coming_back: vec!["Native Instruments/Maschine 3/Projects/Jam 12-18.mxprj".into()],
                needs: [(song, vec!["Deep Matter".to_string()])].into(),
                user_size: 1_300_000_000,
                space: (41_000_000_000, 63_800_000_000),
                on_card: vec!["Maschine 2 Factory Library".into()],
                open: Some("Native Instruments/Maschine 3/Projects/Jam 12-18.mxprj".into()),
            }),
        }),
        ..Default::default()
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1366.0, 900.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    crate::layout::style(&h.ctx);
    h.run_steps(4);
    h.render().unwrap().save(dir.join("maschine-plus.png")).unwrap();
}
