//! Unit and integration tests for `changelog` and `changelog_render`.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::changelog::{
    check_unreleased, fold_release, fragment_paths, load_fragments, parse_fragment,
    render_sections, render_unreleased, write_unreleased, Fragment, Section,
};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn scratch(label: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "repo-rules-changelog-{label}-{}-{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

/// `Section::parse` accepts all four Keep-a-Changelog section names
/// case-insensitively and maps them to their canonical headings, while
/// rejecting unknown section names.
#[test]
fn section_parse_and_heading_cover_all_variants() {
    assert_eq!(Section::parse("added"), Ok(Section::Added));
    assert_eq!(Section::parse("  Changed "), Ok(Section::Changed));
    assert_eq!(Section::parse("FIXED"), Ok(Section::Fixed));
    assert_eq!(Section::parse("Breaking"), Ok(Section::Breaking));
    assert_eq!(Section::Added.heading(), "Added");
    assert_eq!(Section::Changed.heading(), "Changed");
    assert_eq!(Section::Fixed.heading(), "Fixed");
    assert_eq!(Section::Breaking.heading(), "Breaking");

    let err = Section::parse("deprecated").unwrap_err();
    assert!(err.contains("unknown changelog section"), "{err}");
}

/// `parse_fragment` reads valid YAML front matter (ignoring blank lines and
/// `#` comments) and trims surrounding whitespace from multi-line bullet bodies.
#[test]
fn parse_fragment_parses_valid_front_matter_and_multiline_bullets() {
    let raw = "---\n# comment\n\nsection: fixed\n---\n\n- Fixed the tide phase.\n  Includes leap years.\n\n";
    let frag = parse_fragment("tide-phase", raw).expect("valid fragment");
    assert_eq!(frag.slug, "tide-phase");
    assert_eq!(frag.section, Section::Fixed);
    assert_eq!(frag.body, "- Fixed the tide phase.\n  Includes leap years.");
}

/// `parse_fragment` refuses empty files, missing or unterminated front matter,
/// unknown keys, missing `section:`, empty bodies, and non-bullet bodies.
#[test]
fn parse_fragment_rejects_malformed_fragments() {
    let cases = [
        ("", "file is empty"),
        ("section: added\n- bullet\n", "expected `---` front matter"),
        ("---\nsection: added\n", "unterminated `---`"),
        ("---\nnot a key value\n---\n- x\n", "expected `key: value`"),
        (
            "---\nsection: added\nauthor: alice\n---\n- x\n",
            "unknown front-matter key `author`",
        ),
        (
            "---\nsection: bogus\n---\n- x\n",
            "unknown changelog section",
        ),
        ("---\n---\n- x\n", "missing `section:`"),
        ("---\nsection: added\n---\n   \n", "fragment body is empty"),
        (
            "---\nsection: added\n---\nNot a bullet.\n",
            "must start with a Markdown bullet",
        ),
    ];
    for (input, expected) in cases {
        let err = parse_fragment("bad", input).unwrap_err();
        assert!(
            err.contains("changelog.d/bad.md") && err.contains(expected),
            "input `{input}` gave `{err}`, expected `{expected}`"
        );
    }
}

/// `fragment_paths` and `load_fragments` return empty when `changelog.d/` is
/// absent, ignore `README.md`, hidden files, non-`.md` files, and subdirs,
/// and sort loaded fragments by `(section, slug)`.
#[test]
fn fragment_paths_and_load_fragments_filter_and_sort() {
    let root = scratch("load");
    assert_eq!(fragment_paths(&root), Ok(Vec::new()));
    assert_eq!(load_fragments(&root), Ok(Vec::new()));

    let dir = root.join("changelog.d");
    fs::create_dir_all(dir.join("subdir")).unwrap();
    fs::write(dir.join("README.md"), "# docs\n").unwrap();
    fs::write(dir.join(".hidden.md"), "---\nsection: added\n---\n- nope\n").unwrap();
    fs::write(dir.join("notes.txt"), "ignored\n").unwrap();
    fs::write(
        dir.join("z-break.md"),
        "---\nsection: breaking\n---\n- Break Z.\n",
    )
    .unwrap();
    fs::write(dir.join("b-add.md"), "---\nsection: added\n---\n- Add B.\n").unwrap();
    fs::write(dir.join("a-add.md"), "---\nsection: added\n---\n- Add A.\n").unwrap();
    fs::write(dir.join("c-fix.md"), "---\nsection: fixed\n---\n- Fix C.\n").unwrap();

    let paths = fragment_paths(&root).expect("fragment_paths");
    assert_eq!(paths.len(), 4);

    let frags = load_fragments(&root).expect("load_fragments");
    let order: Vec<(&str, Section)> = frags.iter().map(|f| (f.slug.as_str(), f.section)).collect();
    assert_eq!(
        order,
        vec![
            ("a-add", Section::Added),
            ("b-add", Section::Added),
            ("c-fix", Section::Fixed),
            ("z-break", Section::Breaking),
        ]
    );
    let _ = fs::remove_dir_all(&root);
}

/// `render_sections` groups fragments in canonical Added → Changed → Fixed →
/// Breaking order and omits empty sections.
#[test]
fn render_sections_orders_headings_and_omits_empty() {
    let frags = vec![
        Fragment {
            slug: "fix".into(),
            section: Section::Fixed,
            body: "- Fixed bug.".into(),
        },
        Fragment {
            slug: "add-b".into(),
            section: Section::Added,
            body: "- Added B.".into(),
        },
        Fragment {
            slug: "add-a".into(),
            section: Section::Added,
            body: "- Added A.".into(),
        },
    ];
    assert_eq!(
        render_sections(&frags),
        "### Added\n- Added A.\n- Added B.\n\n### Fixed\n- Fixed bug.\n"
    );
    assert_eq!(render_sections(&[]), "");
}

/// `render_unreleased` rewrites only `## [Unreleased]`, preserving both the
/// header above and released `## [<version>]` sections below, and rejects a
/// changelog lacking `## [Unreleased]`.
#[test]
fn render_unreleased_preserves_releases_and_handles_empty() {
    let base = "# Changelog\n\n## [Unreleased]\n\n### Added\n- Old.\n\n## [0.1.0]\n\n- First.\n";
    let frags = vec![Fragment {
        slug: "new".into(),
        section: Section::Changed,
        body: "- Changed API.".into(),
    }];
    let updated = render_unreleased(base, &frags).expect("render_unreleased");
    assert_eq!(
        updated,
        "# Changelog\n\n## [Unreleased]\n\n### Changed\n- Changed API.\n\n## [0.1.0]\n\n- First.\n"
    );

    let emptied = render_unreleased(&updated, &[]).expect("empty unreleased");
    assert_eq!(
        emptied,
        "# Changelog\n\n## [Unreleased]\n\n## [0.1.0]\n\n- First.\n"
    );

    let err = render_unreleased("# Changelog\n\n## [0.1.0]\n- x\n", &frags).unwrap_err();
    assert!(err.contains("missing `## [Unreleased]`"), "{err}");
}

/// `fold_release` creates a new `## [<version>]` section directly beneath an
/// emptied `## [Unreleased]`, appends under an existing release intro without
/// discarding it, and is a no-op when `fragments` is empty.
#[test]
fn fold_release_handles_new_existing_and_empty_fragment_sets() {
    let frags = vec![Fragment {
        slug: "waves".into(),
        section: Section::Added,
        body: "- Added waves.".into(),
    }];

    // 1. New version section created below emptied Unreleased.
    let base =
        "# Changelog\n\n## [Unreleased]\n\n### Added\n- Added waves.\n\n## [0.1.0]\n\n- First.\n";
    let folded = fold_release(base, "0.2.0", &frags).expect("fold new release");
    assert_eq!(
        folded,
        "# Changelog\n\n## [Unreleased]\n\n## [0.2.0]\n\n### Added\n- Added waves.\n\n## [0.1.0]\n\n- First.\n"
    );

    // 2. Existing version section with a hand-written summary paragraph keeps
    //    the summary and appends the rendered fragment sections below it.
    let with_intro = "# Changelog\n\n## [Unreleased]\n\n### Added\n- Added waves.\n\n## [0.2.0]\n\nHeadline summary.\n\n## [0.1.0]\n\n- First.\n";
    let appended = fold_release(with_intro, "0.2.0", &frags).expect("append to existing");
    assert_eq!(
        appended,
        "# Changelog\n\n## [Unreleased]\n\n## [0.2.0]\n\nHeadline summary.\n\n### Added\n- Added waves.\n\n## [0.1.0]\n\n- First.\n"
    );

    // 3. Empty fragment slice leaves changelog verbatim.
    assert_eq!(fold_release(base, "0.2.0", &[]).unwrap(), base);
}

/// `write_unreleased` updates a stale `CHANGELOG.md` idempotently, and adding a
/// fragment without regenerating causes `check_unreleased` to fail naming
/// `cargo run -p xtask -- changelog`.
#[test]
fn write_unreleased_and_check_unreleased_detect_staleness() {
    let root = scratch("stale");
    fs::create_dir_all(root.join("changelog.d")).unwrap();
    fs::write(
        root.join("changelog.d/one.md"),
        "---\nsection: added\n---\n- First note.\n",
    )
    .unwrap();
    fs::write(
        root.join("CHANGELOG.md"),
        "# Changelog\n\n## [Unreleased]\n\n## [0.1.0]\n\n- Base.\n",
    )
    .unwrap();

    assert_eq!(write_unreleased(&root), Ok(true));
    assert_eq!(write_unreleased(&root), Ok(false));
    assert_eq!(check_unreleased(&root), Ok(()));

    fs::write(
        root.join("changelog.d/two.md"),
        "---\nsection: fixed\n---\n- Second note.\n",
    )
    .unwrap();
    let err = check_unreleased(&root).unwrap_err();
    assert!(
        err.contains("cargo run -p xtask -- changelog"),
        "expected regeneration hint, got: {err}"
    );
    let _ = fs::remove_dir_all(&root);
}
