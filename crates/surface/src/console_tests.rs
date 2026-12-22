use crate::Surface;

#[test]
fn an_expression_gives_its_value() {
    let s = Surface::new();
    assert_eq!(s.console("1 + 1").unwrap(), "2");
    assert_eq!(s.console("'a' .. 'b'").unwrap(), "ab");
    assert_eq!(s.console("nil").unwrap(), "nil");
    assert_eq!(s.console("1, true").unwrap(), "1\ttrue");
}

#[test]
fn a_table_shows_its_entries() {
    let s = Surface::new();
    assert_eq!(s.console("{ b = 2, a = 'x' }").unwrap(), "{ a = \"x\", b = 2 }");
    assert_eq!(s.console("{ 10, 20 }").unwrap(), "{ [1] = 10, [2] = 20 }");
    let big = s.console("(function() local t = {} for i = 1, 100 do t[i] = i end return t end)()").unwrap();
    assert!(big.ends_with(", … }"), "{big}");
}

#[test]
fn a_statement_runs_and_stays() {
    let s = Surface::new();
    assert_eq!(s.console("workshop_test_value = 41").unwrap(), "");
    assert_eq!(s.console("workshop_test_value + 1").unwrap(), "42");
}

#[test]
fn it_runs_in_the_scripts_own_state_and_sandbox() {
    let s = Surface::new();
    assert_eq!(s.console("type(deckard)").unwrap(), "table", "the scripts' API is there");
    assert_eq!(s.console("type(io)").unwrap(), "nil", "and nothing the scripts don't have");
    assert_eq!(s.console("type(os)").unwrap(), "nil");
}

#[test]
fn a_mistake_gives_luas_message() {
    let s = Surface::new();
    let e = s.console("nothing_here.field").unwrap_err();
    assert!(e.contains("nothing_here"), "{e}");
    let e = s.console("this is not lua").unwrap_err();
    assert!(e.contains("console"), "{e}");
}
