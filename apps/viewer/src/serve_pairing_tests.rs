//! Tests for the tablet-view session secrets both panels share.

#[test]
fn a_fresh_session_accepts_its_token_and_its_code() {
    let s = crate::serve_pairing::Session::start();
    assert!(s.accepts(&s.token));
    assert!(s.accepts(&s.code_string()));
}

#[test]
fn wrong_guesses_slow_a_peer_without_locking_the_code() {
    let mut s = crate::serve_pairing::Session::start();
    for _ in 0..3 {
        s.note_wrong("peer");
    }
    assert!(!s.may_try("peer"), "three strikes slows this peer");
    assert!(s.may_try("other"), "other peers are unaffected");
    assert!(s.accepts(&s.code_string()), "the right code still verifies");
}

#[test]
fn a_burned_session_accepts_nothing() {
    let mut s = crate::serve_pairing::Session::start();
    let (t, c) = (s.token.clone(), s.code_string());
    s.burn();
    assert!(!s.accepts(&t) && !s.accepts(&c), "stop means dead");
}

#[test]
fn a_linked_code_upgrades_alongside_the_sessions_own_code() {
    let mut s = crate::serve_pairing::Session::start();
    let own = s.code_string();
    s.set_linked([9, 8, 7, 6, 5, 4]);
    assert!(s.accepts("987 654"), "the linked code upgrades");
    assert!(s.accepts(&own), "its own code still upgrades");
    assert!(s.accepts(&s.token.clone()), "its own token still upgrades");
    assert_eq!(s.linked_code_string().as_deref(), Some("987 654"), "the laptop shows the linked code");
}

#[test]
fn one_session_ignores_another_sessions_linked_code() {
    let mut first = crate::serve_pairing::Session::start();
    let mut second = crate::serve_pairing::Session::start();
    first.set_linked([1, 1, 1, 2, 2, 2]);
    second.set_linked([3, 3, 3, 4, 4, 4]);
    assert!(!first.accepts("333 444"), "the other session's linked code is refused");
    assert!(!second.accepts("111 222"), "the other session's linked code is refused");
}

#[test]
fn clearing_the_link_leaves_the_session_on_its_own_code() {
    let mut s = crate::serve_pairing::Session::start();
    let own = s.code_string();
    s.set_linked([5, 5, 5, 6, 6, 6]);
    s.clear_linked();
    assert!(!s.accepts("555 666"), "the cleared link no longer upgrades");
    assert!(s.accepts(&own), "its own code still upgrades");
    assert!(s.linked_code_string().is_none(), "no linked code to show");
}

#[test]
fn an_unpaired_session_shows_no_linked_code() {
    // Loopback admits everything and shows nothing: no token, no code, no link.
    let mut s = crate::serve_pairing::Session::open();
    s.set_linked([1, 2, 3, 4, 5, 6]);
    assert!(s.linked_code_string().is_none(), "loopback shows no link");
}

#[test]
fn a_burned_session_refuses_its_linked_code_too() {
    let mut s = crate::serve_pairing::Session::start();
    s.set_linked([7, 7, 7, 8, 8, 8]);
    s.burn();
    assert!(!s.accepts("777 888"), "stop kills the link too");
}
