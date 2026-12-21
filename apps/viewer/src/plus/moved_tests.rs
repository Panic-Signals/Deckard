use super::find::Found;
use super::moved::{knows, to_ask};
use super::store::Unit;
use crate::file_server::FileServer;
use std::collections::HashSet;
use std::time::Instant;

fn unit(address: &str) -> Unit {
    Unit { name: "DECKARD Plus".into(), address: address.into(), token: format!("t{address}") }
}

fn found(address: &str) -> Found {
    Found { name: "DECKARD on deckard-plus".into(), address: address.into() }
}

#[test]
fn an_address_no_pairing_has_is_asked_about_once() {
    let units = [unit("192.168.1.82"), unit("192.168.1.90")];
    let seen = [found("192.168.8.131"), found("192.168.1.90")];
    let mut asked = HashSet::new();
    let ask = to_ask(&seen, &units, &asked);
    // (The one found where it was paired isn't asked about, nor is it a candidate.)
    assert_eq!(ask, [("192.168.8.131".to_string(), vec![unit("192.168.1.82")])]);
    asked.insert("192.168.8.131".to_string());
    assert!(to_ask(&seen, &units, &asked).is_empty());
    assert!(to_ask(&seen, &[], &HashSet::new()).is_empty(), "nothing paired: nothing to ask");
}

#[test]
fn a_maschine_knows_the_pairing_it_gave() {
    let root = tempfile::tempdir().unwrap();
    let mut f = FileServer::with(root.path().to_path_buf(), vec![0]);
    let token = {
        let mut s = f.sync().lock().unwrap();
        let code = s.ask_code(Instant::now()).unwrap();
        s.redeem(&code, "Studio Mac", Instant::now()).unwrap()
    };
    f.refresh();
    let address = format!("127.0.0.1:{}", f.port());
    assert!(knows(&address, &token));
    assert!(!knows(&address, "another"));
    assert!(!knows("127.0.0.1:9", &token), "nothing there");
}
