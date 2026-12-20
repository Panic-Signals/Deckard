//! Signing in to Native Instruments with a stand-in for its service, which speaks as the
//! real one does (its messages were read from the one on a Maschine+).

use super::*;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Mutex;
use std::time::Instant;

#[derive(Default)]
struct Stand {
    signed_in: bool,
    /// How often it has been asked whether the code is approved; it is at the third.
    checked: u32,
    /// The code is never approved.
    never: bool,
    /// The account owns only the player.
    wrong_account: bool,
    activated: bool,
    asked: Vec<u32>,
}

fn product(title: &str, installed: bool, owned: bool, activated: bool) -> Vec<u8> {
    let mut p = Vec::new();
    wire::put_bytes(&mut p, 1, b"an-id");
    wire::put_bytes(&mut p, 3, title.as_bytes());
    wire::put_int(&mut p, 7, installed.into());
    if !activated {
        wire::put_int(&mut p, 11, 1);
    }
    wire::put_int(&mut p, 12, owned.into());
    p
}

fn answer(s: &mut Stand, what: u32) -> (u32, Vec<u8>) {
    s.asked.push(what);
    let mut b = Vec::new();
    match what {
        9 => {
            wire::put_int(&mut b, 1, s.signed_in.into());
            (10, b)
        }
        58 => {
            wire::put_bytes(&mut b, 1, b"ABCD-EFGH");
            wire::put_bytes(&mut b, 2, b"https://ni.example/auth");
            wire::put_bytes(&mut b, 3, b"https://auth.ni.example/activate?user_code=ABCD-EFGH");
            wire::put_int(&mut b, 4, 5);
            (59, b)
        }
        60 => {
            s.checked += 1;
            s.signed_in = s.checked >= 3 && !s.never;
            wire::put_int(&mut b, 1, if s.signed_in { 200 } else { 403 });
            (61, b)
        }
        64 => {
            wire::put_bytes(&mut b, 6, b"owner@example.com");
            (65, b)
        }
        26 => {
            s.activated = true;
            (3, b)
        }
        69 => {
            for (title, player) in [("Raum", false), ("Kontakt 6 Player", true)] {
                let owned = player || !s.wrong_account;
                wire::put_bytes(&mut b, 1, &product(title, true, owned, owned && s.activated));
            }
            wire::put_bytes(&mut b, 1, &product("Hardware Connection Service", true, false, false));
            wire::put_bytes(&mut b, 1, &product("Battery 4", false, true, false));
            (70, b)
        }
        57 => {
            s.signed_in = false;
            (3, b)
        }
        _ => {
            wire::put_bytes(&mut b, 2, b"not supported");
            (2, b)
        }
    }
}

/// The stand-in service, and a Settings page that talks to it (with a stand-in systemctl).
fn stand(dir: &Path, s: Stand) -> (NiAccess, Arc<Mutex<Stand>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    let s = Arc::new(Mutex::new(s));
    let state = s.clone();
    std::thread::spawn(move || {
        for c in listener.incoming() {
            let mut c = c.unwrap();
            let mut hello = [0u8; 64];
            // (Only to see if it's there: closed again.)
            if c.read_exact(&mut hello).is_err() {
                continue;
            }
            assert_eq!(hello, wire::greeting());
            c.write_all(&[&wire::greeting()[..], &wire::ready("REP")].concat()).unwrap();
            let request = wire::receive(&mut c).unwrap();
            let what = fields(&request).iter().map(|(n, _)| *n).find(|n| *n != 1).unwrap();
            let (n, body) = answer(&mut state.lock().unwrap(), what);
            wire::send(&mut c, &wire::message(n, &body)).unwrap();
        }
    });
    let systemctl = crate::ssh_tests::fake(dir);
    let tools = Tools { systemctl, at, file: dir.join("access.json"), second: Duration::from_millis(4), code: CODE };
    (NiAccess::with(tools), s)
}

fn until(ni: &mut NiAccess, what: &str, ok: impl Fn(&NiView) -> bool) -> NiView {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        ni.poll();
        let v = ni.view();
        if ok(&v) {
            return v;
        }
        assert!(Instant::now() < end, "{what}: {v:?}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn calls(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("calls")).unwrap_or_default()
}

#[test]
fn a_code_is_approved_and_what_the_account_owns_is_activated() {
    let dir = tempfile::tempdir().unwrap();
    let (mut ni, _s) = stand(dir.path(), Stand { never: true, ..Default::default() });
    ni.sign_in();
    let v = until(&mut ni, "the code", |v| !v.code.is_empty());
    assert_eq!((v.code.as_str(), v.address.as_str()), ("ABCD-EFGH", "ni.example/auth"));
    assert!(v.busy && v.qr.len() > 20, "scanned, the page has the code in it");
    let mut st = _s.lock().unwrap();
    (st.never, st.checked) = (false, 2);
    drop(st);
    let v = until(&mut ni, "done", |v| !v.busy);
    assert_eq!(v.status, "All activated: press RESTART");
    assert!(v.restart && !ni.restarting(), "offered, not done by itself");
    assert_eq!(v.account, "owner@example.com");
    let got: Vec<_> = v.products.iter().map(|p| (p.title.as_str(), p.tag.as_str())).collect();
    assert_eq!(got, [("Kontakt 6 Player", "Activated"), ("Raum", "Activated")], "installed ones only");
    assert!(v.code.is_empty() && v.qr.is_empty());
    assert_eq!(calls(dir.path()), "start deckard-ni-access.service\nstop deckard-ni-access.service\n", "on only while needed");
    // After a restart it's still known.
    let again = NiAccess::with(ni.tools.clone().unwrap()).view();
    assert_eq!((again.account, again.products.len(), again.restart), ("owner@example.com".into(), 2, false));
    ni.act(NiAsk::Restart);
    assert!(ni.restarting());
}

#[test]
fn still_signed_in_it_asks_for_no_code() {
    let dir = tempfile::tempdir().unwrap();
    let (mut ni, s) = stand(dir.path(), Stand { signed_in: true, ..Default::default() });
    ni.sign_in();
    until(&mut ni, "done", |v| !v.busy);
    assert!(!s.lock().unwrap().asked.contains(&(Ask::DeviceCode as u32)));
}

#[test]
fn another_accounts_products_are_told_apart() {
    let dir = tempfile::tempdir().unwrap();
    let (mut ni, _s) = stand(dir.path(), Stand { signed_in: true, wrong_account: true, ..Default::default() });
    ni.sign_in();
    let v = until(&mut ni, "done", |v| !v.busy);
    assert_eq!(v.status, "Some belong to another NI account");
    assert_eq!(v.products[1], NiProduct { title: "Raum".into(), tag: "Another account's".into() });
}

#[test]
fn cancel_ends_the_wait_and_switches_the_service_off() {
    let dir = tempfile::tempdir().unwrap();
    let (mut ni, _s) = stand(dir.path(), Stand { never: true, ..Default::default() });
    ni.sign_in();
    until(&mut ni, "the code", |v| !v.code.is_empty());
    ni.cancel();
    let v = until(&mut ni, "stopped", |v| !v.busy);
    assert_eq!((v.status.as_str(), v.code.as_str()), ("Cancelled", ""));
    assert!(calls(dir.path()).ends_with("stop deckard-ni-access.service\n"));
}

#[test]
fn a_code_nobody_approves_expires() {
    let dir = tempfile::tempdir().unwrap();
    let (mut ni, s) = stand(dir.path(), Stand { never: true, ..Default::default() });
    // (A whole code's life in short sleeps is more than 20 s on CI's Mac.)
    ni.tools.as_mut().unwrap().code = 15;
    ni.sign_in();
    let v = until(&mut ni, "expired", |v| !v.busy);
    assert_eq!(v.status, "The code has expired: SIGN IN again");
    assert_eq!(s.lock().unwrap().checked, 3, "asked every 5 s of its 15");
}

#[test]
fn signing_out_keeps_what_was_activated() {
    let dir = tempfile::tempdir().unwrap();
    let (mut ni, s) = stand(dir.path(), Stand { signed_in: true, ..Default::default() });
    ni.sign_in();
    until(&mut ni, "done", |v| !v.busy);
    ni.sign_out();
    let v = until(&mut ni, "signed out", |v| !v.busy);
    assert_eq!((v.status.as_str(), v.account.as_str(), v.products.len()), ("Signed out", "", 2));
    assert!(v.restart, "what it activated still waits for it");
    assert!(!s.lock().unwrap().signed_in);
}

#[test]
fn elsewhere_there_is_nothing_to_sign_in_to() {
    let mut ni = NiAccess::default();
    ni.sign_in();
    assert!(!ni.view().available && !ni.view().busy);
}

#[test]
fn what_the_service_refuses_is_said() {
    let dir = tempfile::tempdir().unwrap();
    let (ni, _s) = stand(dir.path(), Stand::default());
    let at = ni.tools.unwrap().at;
    assert_eq!(ask(at, Ask::KnownProducts, &[], Duration::from_secs(5)).map(|b| b.is_empty()), Ok(false));
    // A cut answer is read as far as it goes, and never past its end.
    for n in 0..12 {
        fields(&wire::message(59, b"\x0a\x09ABCD-EFGH")[..n]);
    }
    assert!(fields(&[0x0a, 0xff, 0xff, 0xff, 0xff, 0x0f, 1]).is_empty());
}
