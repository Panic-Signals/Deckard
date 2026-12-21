use super::*;

#[test]
fn only_the_noted_instance_is_played() {
    let class = deckard_plugins::native::CLASSES[1];
    let id = deckard_plugins::state::PluginId::parse(&class.plugin_id(), class.name).unwrap();
    let make = || deckard_plugins::Plugin::native(class, id.clone(), class.name, 48_000.0).shared();
    let (a, b) = (make(), make());
    let slot = Slot::Sound { group: 0, sound: 0 };
    let mut played = Played::default();
    assert!(!played.is(slot, &a));
    played.note(slot, &a);
    assert!(played.is(slot, &a));
    assert!(!played.is(slot, &b));
    assert!(!played.is(Slot::Sound { group: 1, sound: 0 }, &a));
}
