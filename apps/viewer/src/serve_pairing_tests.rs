//! Tests for the tablet-view session secrets both panels share.
//! Plan Task 1: written first, watched fail, then implemented.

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
