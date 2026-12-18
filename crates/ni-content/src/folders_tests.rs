use super::*;
use crate::Availability;

/// A card's libraries are installations, with the card's pictures; Maschine's folders,
/// the pictures folder and plug-ins aren't.
#[test]
fn a_cards_library_folders_are_installations() {
    let dir = tempfile::tempdir().unwrap();
    let ni = dir.path().join("Native Instruments");
    for d in ["Deep Matter", "Maschine 2 Factory Library", "Maschine 3", "NI Resources/image", "VST", ".Trashes"] {
        std::fs::create_dir_all(ni.join(d)).unwrap();
    }
    let report = discover(std::slice::from_ref(&ni));
    let names: Vec<&str> = report.installations.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["Deep Matter", "Maschine 2 Factory Library"]);
    let i = &report.installations[0];
    assert_eq!(i.availability, Availability::Available);
    assert_eq!(i.root.as_deref(), Some(ni.join("Deep Matter").as_path()));
    assert!(i.image_roots.contains(&ni.join("NI Resources/image")), "{:?}", i.image_roots);
    assert!(i.image_roots.contains(&ni.join("Deep Matter/PAResources/image")), "its own pictures too");
    assert_eq!(report.complete_sources, [SOURCE]);
}

/// The pictures sent to one folder (the stick's) show for the other's libraries (the
/// card's) too.
#[test]
fn pictures_show_for_every_folders_libraries() {
    let dir = tempfile::tempdir().unwrap();
    let (stick, card) = (dir.path().join("stick"), dir.path().join("card"));
    std::fs::create_dir_all(stick.join("NI Resources/image")).unwrap();
    std::fs::create_dir_all(card.join("Molten Veil")).unwrap();
    let report = discover(&[stick.clone(), card]);
    assert!(report.installations[0].image_roots.contains(&stick.join("NI Resources/image")));
}
