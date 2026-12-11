use super::{PresetTags, read};
use rusqlite::Connection;
use std::path::Path;

fn fixture(path: &Path) -> Connection {
    let db = Connection::open(path).unwrap();
    db.execute_batch(
        "CREATE TABLE NIPresetMgrTable (DocPath TEXT, KP_Type TEXT, KP_SubType TEXT, KP_Mode TEXT);
         CREATE TABLE KP_Type (EnumName TEXT);
         CREATE TABLE KP_SubType (EnumName TEXT);
         CREATE TABLE KP_Mode (EnumName TEXT);
         INSERT INTO KP_Type VALUES ('Keys'), ('Percussion'), ('Plucks');
         INSERT INTO KP_SubType VALUES ('Piano'), ('Hand Drum'), ('Plucked');
         INSERT INTO KP_Mode VALUES ('Warm'), ('Acoustic'), ('Brillánt');",
    )
    .unwrap();
    db
}

#[test]
fn keeps_paths_and_legacy_labels_and_reconstructs_known_subtypes() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("database");
    let db = fixture(&path);
    db.execute_batch(
        "INSERT INTO NIPresetMgrTable VALUES
            ('C:\\Factory\\Pianos\\Example.nmsv','{+Keys}','{)Piano}','{7Warm}{0Brillánt}{7Warm}'),
            ('/Factory/Drums/Example.nfm8','{0Percussion}','{/Hand Drum}','{1Acoustic}'),
            ('/Factory/Hybrid.nmsv','{1Keys}{2Percussion}{3Plucks}','{4Hand Drum}{3Piano}{:Plucked}','{1Acoustic}');",
    )
    .unwrap();
    drop(db);
    let before = std::fs::read(&path).unwrap();
    let tags = read(&path).unwrap();
    assert_eq!(tags.len(), 3);
    assert_eq!(
        tags[r"C:\Factory\Pianos\Example.nmsv"].as_ref().unwrap(),
        &PresetTags { types: vec![vec!["Keys".into(), "Piano".into()]], characters: vec!["Warm".into(), "Brillánt".into()] }
    );
    assert_eq!(
        tags["/Factory/Hybrid.nmsv"].as_ref().unwrap().types,
        vec![vec!["Keys", "Piano"], vec!["Percussion", "Hand Drum"], vec!["Plucks"]]
    );
    assert_eq!(std::fs::read(&path).unwrap(), before, "the product's database is unchanged");
}

#[test]
fn ambiguous_paths_and_bad_fields_cannot_supply_incorrect_tags() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("database");
    let db = fixture(&path);
    db.execute_batch(
        "INSERT INTO NIPresetMgrTable VALUES
            ('duplicate.nmsv','{1Keys}','{2Piano}','{0Warm}'),
            ('duplicate.nmsv','{1Percussion}','{2Hand Drum}',''),
            ('malformed.nmsv','{1Keys}trailing','{2Piano}','{1Acoustic}{2Unknown}'),
            ('keys.nmsv','{1Keys}','{2Piano}',''),
            ('conflict.nmsv','{2Percussion}','{2Piano}',''),
            ('hybrid.nmsv','{1Keys}{2Percussion}','{2Piano}',''),
            ('','{1Keys}','{2Piano}','{1Acoustic}');",
    )
    .unwrap();
    drop(db);
    let tags = read(&path).unwrap();
    assert!(tags["duplicate.nmsv"].is_none());
    assert!(!tags.contains_key(""));
    assert!(tags["malformed.nmsv"].as_ref().unwrap().types.is_empty());
    assert_eq!(tags["malformed.nmsv"].as_ref().unwrap().characters, ["Acoustic"]);
    assert_eq!(tags["hybrid.nmsv"].as_ref().unwrap().types, vec![vec!["Keys"], vec!["Percussion"]]);
}

#[test]
fn wal_product_cache_is_read_without_sidecar_writes() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("tag #% database");
    let db = fixture(&path);
    db.pragma_update(None, "journal_mode", "WAL").unwrap();
    db.execute("INSERT INTO NIPresetMgrTable VALUES ('/Factory/Example.nmsv','{1Keys}','{2Piano}','')", []).unwrap();
    let sidecar = path.with_file_name("tag #% database-wal");
    assert!(sidecar.metadata().unwrap().len() > 0);
    assert!(read(&path).is_err(), "a live WAL may contain newer tags than the main file");
    drop(db);
    assert!(!sidecar.exists());
    assert_eq!(read(&path).unwrap()["/Factory/Example.nmsv"].as_ref().unwrap().types, [vec!["Keys", "Piano"]]);
    assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 1, "reading must not create product sidecars");
}
