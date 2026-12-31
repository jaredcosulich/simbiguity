use super::*;
use crate::test_descriptions::scan_source;

/// Brace depth accounting ignores braces inside string literals, char and byte
/// literals, lifetimes, line comments, and nested block comments.
#[test]
fn brace_delta_ignores_literals_and_comments() {
    assert_eq!(brace_delta("fn a() {"), 1);
    assert_eq!(brace_delta("}"), -1);
    assert_eq!(brace_delta("let s = \"{{\\\"\"; // }"), 0);
    assert_eq!(brace_delta("let c = '{'; let q = '\\''; f::<'a>() {"), 1);
    assert_eq!(
        brace_delta("let q = '\"'; let b = b'\"'; let u = '\\u{7B}'; {"),
        1
    );
    assert_eq!(brace_delta("let ch = '🦀'; /* { /* { */ } */ }"), -1);
}

/// `raw_string_open` recognizes `r"..."`, `r#"..."#`, `br#"..."#`, and
/// `cr#"..."#` while rejecting identifier suffixes and plain `r` bindings.
#[test]
fn raw_string_open_detects_prefixes_and_rejects_identifiers() {
    assert_eq!(raw_string_open(br#"r"hi""#, 0), Some((0, 2)));
    assert_eq!(raw_string_open(br##"r#"hi"#"##, 0), Some((1, 3)));
    assert_eq!(raw_string_open(br####"br###"hi"###"####, 1), Some((3, 6)));
    assert_eq!(raw_string_open(br##"cr#"hi"#"##, 1), Some((1, 4)));
    assert_eq!(raw_string_open(b"let r = 1;", 4), None);
    assert_eq!(raw_string_open(br##"foo_r#"hi"#"##, 4), None);
    assert_eq!(raw_string_open(br##"ab_br#"hi"#"##, 4), None);
    assert_eq!(raw_string_open(b"", 0), None);
}

/// `find_raw_close` requires the exact closing hash count and returns `None`
/// when a raw string continues onto a later line.
#[test]
fn find_raw_close_matches_exact_hash_count() {
    assert_eq!(find_raw_close(br#"abc"def"#, 0, 0), Some(4));
    assert_eq!(find_raw_close(br##"a"b"#c"##, 0, 1), Some(5));
    assert_eq!(find_raw_close(br###"a"#b"##c"###, 0, 2), Some(7));
    assert_eq!(find_raw_close(br##"still open "# "##, 0, 2), None);
}

/// `char_literal_end` consumes single-char, escaped, unicode-escape, and
/// multi-byte UTF-8 char literals while returning `None` for Rust lifetimes
/// and loop labels.
#[test]
fn char_literal_end_distinguishes_chars_from_lifetimes() {
    assert_eq!(char_literal_end("'\"' + x", 0), Some(3));
    assert_eq!(char_literal_end("b'\"'", 1), Some(4));
    assert_eq!(char_literal_end("'\\''", 0), Some(4));
    assert_eq!(char_literal_end("'\\\\'", 0), Some(4));
    assert_eq!(char_literal_end("'\\x7b'", 0), Some(6));
    assert_eq!(char_literal_end("'\\u{7B}'", 0), Some(8));
    assert_eq!(char_literal_end("'🦀'", 0), Some(6));
    assert_eq!(char_literal_end("''", 0), None);
    assert_eq!(char_literal_end("fn f<'a, 'static>() {}", 5), None);
    assert_eq!(char_literal_end("'outer: loop {}", 0), None);
}

/// `scan_line` tracks multi-line regular strings across both trailing-backslash
/// continuations and raw newlines, handles `\"` vs `\\"` escapes, and still
/// accounts for braces on the closing line.
#[test]
fn scan_line_tracks_multiline_strings_escapes_and_closing_braces() {
    let mut state = LexState::Code;
    assert_eq!(scan_line(r#"mod outer { let s = "\"#, &mut state), 1);
    assert_eq!(state, LexState::String);
    assert_eq!(
        scan_line(r#"    mod fake { let x = \"hi\";"#, &mut state),
        0
    );
    assert_eq!(state, LexState::String);
    assert_eq!(
        scan_line(r#"    trailing \" still in string"#, &mut state),
        0
    );
    assert_eq!(state, LexState::String);
    assert_eq!(
        scan_line(r#"    closed after escaped slash \\"; }"#, &mut state),
        -1
    );
    assert_eq!(state, LexState::Code);

    // Byte and C-string multi-line literals with raw newlines also suspend
    // brace counting until their closing quote.
    assert_eq!(scan_line(r#"let b = b""#, &mut state), 0);
    assert_eq!(state, LexState::String);
    assert_eq!(scan_line("{{{", &mut state), 0);
    assert_eq!(scan_line(r#""; let c = c"{";"#, &mut state), 0);
    assert_eq!(state, LexState::Code);
}

/// `scan_line` tracks nested Rust block comments across lines while ignoring
/// `/*` inside line comments or string literals.
#[test]
fn scan_line_tracks_nested_block_comments() {
    let mut state = LexState::Code;
    assert_eq!(scan_line("let s = \"/*\"; // /*", &mut state), 0);
    assert_eq!(state, LexState::Code);

    assert_eq!(scan_line("/* outer { /* inner {", &mut state), 0);
    assert_eq!(state, LexState::BlockComment(2));
    assert_eq!(scan_line("still nested */ still outer }", &mut state), 0);
    assert_eq!(state, LexState::BlockComment(1));
    assert_eq!(scan_line("done */ }", &mut state), -1);
    assert_eq!(state, LexState::Code);
}

/// `scan_source` ignores `#[test]` attributes embedded inside multiline raw
/// string literals (`r"..."`, `r#"..."#`, `br#"..."#`, `cr#"..."#`) and still
/// closes enclosing inline modules when `}` follows the closing delimiter.
#[test]
fn scan_source_ignores_tests_inside_raw_string_literals() {
    let src = concat!(
        "mod inner {\n",
        "    /// Real test with embedded raw string fixtures.\n",
        "    #[test]\n",
        "    fn real_parser_test() {\n",
        "        let a = r#\"\n",
        "#[test]\n",
        "fn fake_r_hash() {}\n",
        "\"#;\n",
        "        let b = r\"\n",
        "#[test]\n",
        "fn fake_r_plain() {}\n",
        "\";\n",
        "        let c = br#\"\n",
        "#[test]\n",
        "fn fake_br() {}\n",
        "\"#;\n",
        "        let d = cr#\"\n",
        "#[test]\n",
        "fn fake_cr() {}\n",
        "\"#; }}\n",
        "/// Real test after the inline module closed on the raw-string close line.\n",
        "#[test]\n",
        "fn after_inner() {}\n",
    );
    let (found, children) = scan_source(src, &[], "src/lib.rs");
    let paths: Vec<&str> = found.iter().map(|t| t.path.as_str()).collect();
    assert!(children.is_empty(), "{children:?}");
    assert_eq!(paths, vec!["inner::real_parser_test", "after_inner"]);
}

/// `scan_source` skips `mod tests {`, `#[test]`, and `mod child;` inside both
/// backslash-continued and raw-newline regular strings, including escaped
/// quotes, and still closes enclosing modules on the literal's closing line.
#[test]
fn scan_source_ignores_tests_and_mods_inside_multiline_regular_strings() {
    let src = concat!(
        "mod suite {\n",
        "    /// First real test with backslash-continued fixture.\n",
        "    #[test]\n",
        "    fn first() {\n",
        "        let a = \"\\\n",
        "mod phantom {\n",
        "    #[test]\n",
        "    fn phantom_backslash() {}\n",
        "    mod phantom_child;\n",
        "    let escaped = \\\"still inside\\\";\n",
        "}\n",
        "\";\n",
        "        let b = \"\n",
        "#[test]\n",
        "fn phantom_newline() {}\n",
        "mod another_child;\n",
        "escaped_slash \\\\\"; }}\n",
        "/// Real test after `suite` closed on the string closing line.\n",
        "#[test]\n",
        "fn second() {}\n",
    );
    let (found, children) = scan_source(src, &[], "src/lib.rs");
    let paths: Vec<&str> = found.iter().map(|t| t.path.as_str()).collect();
    assert!(children.is_empty(), "{children:?}");
    assert_eq!(paths, vec!["suite::first", "second"]);
}

/// `scan_source` skips `#[test]` and `mod` declarations inside multi-line
/// nested block comments without losing track of real tests afterward.
#[test]
fn scan_source_ignores_tests_inside_multiline_block_comments() {
    let src = concat!(
        "/* outer\n",
        "mod commented_mod {\n",
        "/* inner\n",
        "#[test]\n",
        "fn commented_test() {}\n",
        "*/\n",
        "mod commented_child;\n",
        "*/\n",
        "/// Real test after nested block comment.\n",
        "#[test]\n",
        "fn real_after_comment() {}\n",
    );
    let (found, children) = scan_source(src, &[], "src/lib.rs");
    let paths: Vec<&str> = found.iter().map(|t| t.path.as_str()).collect();
    assert!(children.is_empty(), "{children:?}");
    assert_eq!(paths, vec!["real_after_comment"]);
}

/// Self-scanning `test_descriptions_tests.rs` finds only its real tests at
/// their exact module paths, with zero phantom tests or phantom child modules
/// leaked from its embedded multi-line string fixtures.
#[test]
fn scan_source_on_test_descriptions_tests_has_no_phantoms() {
    let src = include_str!("test_descriptions_tests.rs");
    let module = vec!["test_descriptions".to_string(), "tests".to_string()];
    let (tests, children) = scan_source(src, &module, "src/test_descriptions_tests.rs");

    assert!(
        children.is_empty(),
        "fixture strings must not leak child modules: {children:?}"
    );

    let paths: Vec<&str> = tests.iter().map(|t| t.path.as_str()).collect();
    assert_eq!(
        paths,
        vec![
            "test_descriptions::tests::plain_comment_is_not_a_test_description",
            "test_descriptions::tests::finds_a_commented_test_in_an_inline_module",
            "test_descriptions::tests::comment_above_skips_other_attributes",
            "test_descriptions::tests::uncommented_test_has_no_description",
            "test_descriptions::tests::inline_module_closes_at_its_brace",
            "test_descriptions::tests::reports_child_modules_with_path_attributes",
            "test_descriptions::tests::path_attribute_does_not_leak_past_its_item",
            "test_descriptions::tests::parses_module_and_fn_declarations",
            "test_descriptions::tests::scan_walks_the_module_tree_on_disk",
            "test_descriptions::tests::scan_of_a_missing_root_is_empty",
            "test_descriptions::tests::description_problem_flags_missing_and_placeholder_text",
            "test_descriptions::tests::every_test_in_the_repo_has_a_real_description",
            "test_descriptions::tests::tests_without_doc_comment",
        ]
    );
    for test in &tests {
        assert!(
            test.description.is_some(),
            "real test `{}` must keep its description",
            test.path
        );
    }
}

/// Self-scanning `test_descriptions_lex.rs` (which itself contains `b'"'` and
/// `'"'` char/byte literals) reports only its `tests` child module and zero
/// phantom tests.
#[test]
fn scan_source_on_test_descriptions_lex_handles_quote_char_literals() {
    let src = include_str!("test_descriptions_lex.rs");
    let module = vec!["test_descriptions_lex".to_string()];
    let (tests, children) = scan_source(src, &module, "src/test_descriptions_lex.rs");

    assert!(tests.is_empty(), "expected no inline tests: {tests:?}");
    assert_eq!(children.len(), 1, "{children:?}");
    assert_eq!(children[0].name, "tests");
    assert_eq!(
        children[0].path_attr.as_deref(),
        Some("test_descriptions_lex_tests.rs")
    );
}
