use super::*;

/// The six kinds of JSON value each parse to their own variant: this is the
/// whole grammar of JSON in one line, read by recursive descent.
#[test]
fn parses_every_kind_of_value() {
    let v = parse(r#"{"n": null, "t": true, "f": false, "x": -1.5e2, "s": "hi", "a": [1, 2]}"#)
        .unwrap();
    assert_eq!(v.get("n"), Some(&Json::Null));
    assert_eq!(v.get("t"), Some(&Json::Bool(true)));
    assert_eq!(v.get("f"), Some(&Json::Bool(false)));
    assert_eq!(v.get("x").and_then(Json::as_f64), Some(-150.0));
    assert_eq!(v.get("s").and_then(Json::as_str), Some("hi"));
    assert_eq!(v.get("a").map(|a| a.items().len()), Some(2));
}

/// Objects keep their keys in file order, which keeps import warnings in a
/// stable, readable order.
#[test]
fn keeps_object_keys_in_file_order() {
    let v = parse(r#"{"POSITION": 0, "NORMAL": 1, "JOINTS_0": 2}"#).unwrap();
    assert_eq!(v.keys(), vec!["POSITION", "NORMAL", "JOINTS_0"]);
}

/// Every escape decodes, including a `\uXXXX` surrogate pair: `🪑`
/// is the two halves of one emoji (U+1FA91, a chair), which UTF-16 needs
/// two code units to spell.
#[test]
fn decodes_escapes_and_surrogate_pairs() {
    let v = parse(r#""a\"b\\c\/d\n\té🪑""#).unwrap();
    assert_eq!(v.as_str(), Some("a\"b\\c/d\n\té\u{1FA91}"));
}

/// Whitespace around and between tokens is allowed; anything after the one
/// document is an error, so a truncated or concatenated file is caught.
#[test]
fn allows_whitespace_but_not_trailing_text() {
    assert_eq!(parse(" \n [ 1 , 2 ] \t").unwrap().items().len(), 2);
    let e = parse("[1] [2]").unwrap_err();
    assert_eq!(e.at, 4);
}

/// Malformed documents return an error naming the byte offset, never a
/// panic: an unclosed array, a missing colon, a bare word and an unclosed
/// string.
#[test]
fn malformed_json_is_an_error_with_a_position() {
    for bad in ["[1, 2", r#"{"a" 1}"#, "nope", r#""open"#, "", "{,}", "[1,]"] {
        assert!(parse(bad).is_err(), "{bad:?} should not parse");
    }
    let e = parse(r#"{"a" 1}"#).unwrap_err();
    assert_eq!(e.at, 5);
    assert!(e.to_string().starts_with("JSON error at byte 5"));
}

/// Nesting is capped, so a hostile file of ten thousand `[` cannot overflow
/// the stack of a recursive parser.
#[test]
fn refuses_nesting_deeper_than_the_cap() {
    let deep = "[".repeat(10_000);
    assert!(parse(&deep).is_err());
    let ok = format!("{}{}", "[".repeat(100), "]".repeat(100));
    assert!(parse(&ok).is_ok());
}

/// `as_usize` accepts only whole, non-negative numbers: glTF counts and
/// indices are numbers in JSON, and `1.5` or `-1` must not become an index.
#[test]
fn as_usize_only_accepts_whole_non_negative_numbers() {
    assert_eq!(Json::Num(7.0).as_usize(), Some(7));
    assert_eq!(Json::Num(0.0).as_usize(), Some(0));
    assert_eq!(Json::Num(1.5).as_usize(), None);
    assert_eq!(Json::Num(-1.0).as_usize(), None);
    assert_eq!(Json::Str("7".into()).as_usize(), None);
}

/// `floats::<N>` reads a fixed-length numeric array (a translation, a
/// quaternion, a 4×4 matrix) and refuses the wrong length or a non-number.
#[test]
fn floats_reads_exact_length_numeric_arrays() {
    let v = parse("[1, 2.5, -3]").unwrap();
    assert_eq!(v.floats::<3>(), Some([1.0, 2.5, -3.0]));
    assert_eq!(v.floats::<4>(), None);
    assert_eq!(parse(r#"[1, "2", 3]"#).unwrap().floats::<3>(), None);
}

/// Asking an object for a missing key, or a non-object for any key, gives
/// `None`; `items` and `keys` of the wrong kind are empty, so lookups chain
/// without panicking.
#[test]
fn lookups_on_the_wrong_kind_are_empty() {
    let v = parse("[1]").unwrap();
    assert_eq!(v.get("a"), None);
    assert!(v.keys().is_empty());
    assert!(Json::Null.items().is_empty());
    assert_eq!(parse("{}").unwrap().get("a"), None);
}
