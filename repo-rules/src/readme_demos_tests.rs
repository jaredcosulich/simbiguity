//! Unit and integration tests for `readme_demos` and `readme_demos_parse`.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::readme_demos::{
    check_readme, load_demos, parse_demo_toml, render_demo_list, render_readme, write_readme,
    DemoMeta, DEMOS_END, DEMOS_START,
};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn scratch(label: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "repo-rules-readme-{label}-{}-{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("site/demos")).expect("create scratch site/demos");
    dir
}

/// `parse_demo_toml` parses single-line strings, escapes, inline comments,
/// multi-line `"""` blurbs (including `#` URL fragments), multi-line crate
/// arrays, optional `order`, and `readme` booleans.
#[test]
fn parse_demo_toml_handles_valid_fields_and_escapes() {
    let text = r#"
# Top comment
title = "Waves & \"Light\"" # inline comment
blurb = """
Watch a [wave](site/demos/waves/#ripples) propagate.
Line two with \t tab and \\ slash.
"""
crates = [
  "simbiguity-waves", # comment inside array
  "simbiguity-optics",
]
order = 42
readme = false
"#;
    let meta = parse_demo_toml("waves", text).expect("valid demo.toml");
    assert_eq!(meta.slug, "waves");
    assert_eq!(meta.title, "Waves & \"Light\"");
    assert_eq!(
        meta.blurb,
        "Watch a [wave](site/demos/waves/#ripples) propagate.\nLine two with \t tab and \\ slash."
    );
    assert_eq!(meta.crates, vec!["simbiguity-waves", "simbiguity-optics"]);
    assert_eq!(meta.order, Some(42));
    assert!(!meta.readme);
}

/// `parse_demo_toml` defaults `readme` to `true`, `order` to `None`, and
/// `crates` to empty when only `title` and `blurb` are supplied, including
/// single-line `"""..."""` blurbs and `#` inside basic strings.
#[test]
fn parse_demo_toml_applies_defaults_and_single_line_triple_quotes() {
    let text =
        "title = \"Anchor #1\"\nblurb = \"\"\"One-line triple quoted blurb.\"\"\" # trailing\n";
    let meta = parse_demo_toml("anchor", text).expect("minimal demo.toml");
    assert_eq!(meta.title, "Anchor #1");
    assert_eq!(meta.blurb, "One-line triple quoted blurb.");
    assert!(meta.crates.is_empty());
    assert_eq!(meta.order, None);
    assert!(meta.readme);
}

/// `parse_demo_toml` rejects missing required fields, unknown keys, invalid
/// types, malformed arrays, unsupported escapes, trailing tokens, and
/// unterminated strings with actionable errors naming the slug and line.
#[test]
fn parse_demo_toml_rejects_malformed_inputs() {
    let cases = [
        ("title = \"Only Title\"\n", "missing non-empty `blurb`"),
        ("blurb = \"Only Blurb\"\n", "missing non-empty `title`"),
        (
            "title = \"   \"\nblurb = \"ok\"\n",
            "missing non-empty `title`",
        ),
        (
            "title = \"ok\"\nblurb = \"ok\"\nextra = \"nope\"\n",
            "unknown key `extra`",
        ),
        (
            "title = \"ok\"\nblurb = \"ok\"\norder = -5\n",
            "expected non-negative integer",
        ),
        (
            "title = \"ok\"\nblurb = \"ok\"\nreadme = \"yes\"\n",
            "expected `true` or `false`",
        ),
        ("not an assignment\n", "expected `key = value`"),
        (
            "title = \"unterminated\nblurb = \"ok\"\n",
            "unterminated string",
        ),
        (
            "title = \"bad \\x escape\"\nblurb = \"ok\"\n",
            "unsupported escape",
        ),
        (
            "title = \"ok\" extra\nblurb = \"ok\"\n",
            "unexpected text after string",
        ),
        (
            "title = \"ok\"\nblurb = \"\"\"line\n",
            "unterminated multi-line",
        ),
        (
            "title = \"ok\"\nblurb = \"\"\"x\"\"\" bogus\n",
            "unexpected text after",
        ),
        (
            "title = \"ok\"\nblurb = \"ok\"\ncrates = \"not-an-array\"\n",
            "expected an [array]",
        ),
    ];
    for (input, expected) in cases {
        let err = parse_demo_toml("bad", input).unwrap_err();
        assert!(
            err.contains("bad/demo.toml") && err.contains(expected),
            "input `{input}` produced `{err}`, expected `{expected}`"
        );
    }
}

/// `load_demos` reads every `site/demos/<slug>/demo.toml`, skips directories
/// without `demo.toml`, and sorts numbered demos first by `order` followed by
/// unnumbered demos sorted deterministically by `slug`.
#[test]
fn load_demos_sorts_by_order_then_slug() {
    let root = scratch("sort");
    let write_demo = |slug: &str, content: &str| {
        let dir = root.join("site/demos").join(slug);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("demo.toml"), content).unwrap();
    };
    write_demo(
        "zeta",
        "title = \"Zeta\"\nblurb = \"First by order.\"\norder = 10\n",
    );
    write_demo(
        "alpha",
        "title = \"Alpha\"\nblurb = \"Second by order.\"\norder = 20\n",
    );
    write_demo("beta", "title = \"Beta\"\nblurb = \"Unnumbered B.\"\n");
    write_demo(
        "aardvark",
        "title = \"Aardvark\"\nblurb = \"Unnumbered A.\"\n",
    );
    fs::create_dir_all(root.join("site/demos/no-manifest")).unwrap();

    let demos = load_demos(&root).expect("load_demos");
    let slugs: Vec<&str> = demos.iter().map(|d| d.slug.as_str()).collect();
    assert_eq!(slugs, vec!["zeta", "alpha", "aardvark", "beta"]);
    let _ = fs::remove_dir_all(&root);
}

/// `load_demos` returns an error when `site/demos` does not exist.
#[test]
fn load_demos_errors_when_directory_missing() {
    let err = load_demos(PathBuf::from("/nonexistent-readme-demos-root").as_path()).unwrap_err();
    assert!(err.contains("reading"), "{err}");
}

/// `render_demo_list` formats multi-line blurbs with two-space continuation
/// indentation and omits demos with `readme = false`.
#[test]
fn render_demo_list_skips_hidden_and_indents_continuations() {
    let demos = vec![
        DemoMeta {
            slug: "one".into(),
            title: "One".into(),
            blurb: "First line.\nSecond line.".into(),
            crates: vec![],
            order: Some(10),
            readme: true,
        },
        DemoMeta {
            slug: "hidden".into(),
            title: "Hidden".into(),
            blurb: "Should not appear.".into(),
            crates: vec![],
            order: Some(20),
            readme: false,
        },
    ];
    let rendered = render_demo_list(&demos);
    assert_eq!(
        rendered,
        "- [One](site/demos/one/) — First line.\n  Second line.\n"
    );
}

/// `render_readme` replaces only the region between `<!-- demos:start -->` and
/// `<!-- demos:end -->`, leaving surrounding hand-written sections untouched,
/// and errors when either marker is missing.
#[test]
fn render_readme_rewrites_only_marked_region_and_requires_markers() {
    let readme = format!(
        "# Title\n\nIntro paragraph.\n\n{DEMOS_START}\n- old entry\n{DEMOS_END}\n\n## Footer\n"
    );
    let demos = vec![DemoMeta {
        slug: "sun".into(),
        title: "Sun".into(),
        blurb: "Sunlight.".into(),
        crates: vec![],
        order: Some(10),
        readme: true,
    }];
    let out = render_readme(&readme, &demos).expect("render_readme");
    assert_eq!(
        out,
        format!(
            "# Title\n\nIntro paragraph.\n\n{DEMOS_START}\n- [Sun](site/demos/sun/) — Sunlight.\n{DEMOS_END}\n\n## Footer\n"
        )
    );

    let no_start = format!("# Title\n{DEMOS_END}\n");
    assert!(render_readme(&no_start, &demos)
        .unwrap_err()
        .contains(DEMOS_START));

    let no_end = format!("# Title\n{DEMOS_START}\n");
    assert!(render_readme(&no_end, &demos)
        .unwrap_err()
        .contains(DEMOS_END));
}

/// `write_readme` updates a stale `README.md` once and reports `false` on a
/// second run; editing a `demo.toml` without regenerating causes `check_readme`
/// to fail naming `cargo run -p xtask -- readme`.
#[test]
fn write_readme_is_idempotent_and_check_readme_detects_staleness() {
    let root = scratch("stale");
    fs::create_dir_all(root.join("site/demos/waves")).unwrap();
    fs::write(
        root.join("site/demos/waves/demo.toml"),
        "title = \"Waves\"\nblurb = \"Surface ripples.\"\n",
    )
    .unwrap();
    fs::write(
        root.join("README.md"),
        format!("# Simbiguity\n\n{DEMOS_START}\n{DEMOS_END}\n"),
    )
    .unwrap();

    assert_eq!(write_readme(&root), Ok(true));
    assert_eq!(write_readme(&root), Ok(false));
    assert_eq!(check_readme(&root), Ok(()));

    // Mutate demo.toml without running `write_readme`: check must fail and name
    // the regeneration command.
    fs::write(
        root.join("site/demos/waves/demo.toml"),
        "title = \"Waves\"\nblurb = \"Updated surface ripples.\"\n",
    )
    .unwrap();
    let err = check_readme(&root).unwrap_err();
    assert!(
        err.contains("cargo run -p xtask -- readme"),
        "expected regeneration hint, got: {err}"
    );
    let _ = fs::remove_dir_all(&root);
}
