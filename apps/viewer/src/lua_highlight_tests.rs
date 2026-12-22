use crate::lua_highlight::{Kind, runs};

fn kinds(text: &str) -> Vec<(Kind, &str)> {
    runs(text).into_iter().map(|(k, r)| (k, &text[r])).collect()
}

#[test]
fn every_byte_is_in_one_run_in_order() {
    for text in ["", "local x = 1 -- one\nreturn \"é\" .. [[long\ntext]]", "--[==[ never closed", "'open string\nnext = 0x1F", "é😀 = 1"]
    {
        let mut at = 0;
        for (_, r) in runs(text) {
            assert_eq!(r.start, at, "{text:?}");
            assert!(text.is_char_boundary(r.end), "{text:?}");
            at = r.end;
        }
        assert_eq!(at, text.len(), "{text:?}");
    }
}

#[test]
fn keywords_numbers_strings_and_comments_are_told_apart() {
    assert_eq!(
        kinds("local n = 42 -- answer"),
        [(Kind::Keyword, "local"), (Kind::Plain, " n = "), (Kind::Number, "42"), (Kind::Plain, " "), (Kind::Comment, "-- answer")]
    );
    assert_eq!(
        kinds("x = 'it\\'s' .. \"b\""),
        [(Kind::Plain, "x = "), (Kind::Text, "'it\\'s'"), (Kind::Plain, " .. "), (Kind::Text, "\"b\"")]
    );
    assert_eq!(kinds("locality"), [(Kind::Plain, "locality")], "a keyword inside a name isn't one");
    assert_eq!(kinds("end_"), [(Kind::Plain, "end_")]);
}

#[test]
fn long_brackets_run_to_their_own_end() {
    assert_eq!(kinds("a [[x\ny]] b"), [(Kind::Plain, "a "), (Kind::Text, "[[x\ny]]"), (Kind::Plain, " b")]);
    assert_eq!(kinds("--[[ c\nd ]] e"), [(Kind::Comment, "--[[ c\nd ]]"), (Kind::Plain, " e")]);
    assert_eq!(kinds("[==[ a ]] b ]==] c"), [(Kind::Text, "[==[ a ]] b ]==]"), (Kind::Plain, " c")]);
    assert_eq!(kinds("t[1]"), [(Kind::Plain, "t["), (Kind::Number, "1"), (Kind::Plain, "]")], "an index isn't a long string");
}

#[test]
fn a_comment_ends_with_its_line() {
    assert_eq!(kinds("-- one\nx"), [(Kind::Comment, "-- one"), (Kind::Plain, "\nx")]);
}
