//! Unit and integration tests for `readme_demos` and `readme_demos_parse`.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::readme_demos::{
    check_all_demos_have_toml, check_manifest, check_readme, load_3d_demos, load_demos,
    parse_demo_toml, render_demo_list, render_manifest_json, render_readme, write_manifest,
    write_readme, DemoMeta, RealismConfig, DEMOS_END, DEMOS_START,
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
            ..Default::default()
        },
        DemoMeta {
            slug: "hidden".into(),
            title: "Hidden".into(),
            blurb: "Should not appear.".into(),
            crates: vec![],
            order: Some(20),
            readme: false,
            ..Default::default()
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
        ..Default::default()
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

/// `load_demos` rejects any demo directory containing `index.html` that lacks
/// a `demo.toml` manifest instead of silently omitting it from generated lists.
#[test]
fn load_demos_rejects_demo_directory_missing_toml() {
    let root = scratch("missing-toml");
    let orphan = root.join("site/demos/wildfire");
    fs::create_dir_all(&orphan).unwrap();
    fs::write(orphan.join("index.html"), "<!doctype html>").unwrap();

    let err = load_demos(&root).expect_err("demo dir with index.html must require demo.toml");
    assert!(
        err.contains("wildfire") && err.contains("demo.toml"),
        "expected error naming missing wildfire/demo.toml, got: {err}"
    );
    let _ = fs::remove_dir_all(&root);
}

/// `check_all_demos_have_toml` ignores directories without `index.html`, passes
/// when every demo directory has `demo.toml`, and names every missing manifest
/// in sorted order with singular/plural phrasing.
#[test]
fn check_all_demos_have_toml_lists_every_missing_manifest_deterministically() {
    let root = scratch("check-all-toml");
    fs::create_dir_all(root.join("site/demos/assets-only")).unwrap();
    let ok_demo = root.join("site/demos/sun");
    fs::create_dir_all(&ok_demo).unwrap();
    fs::write(ok_demo.join("index.html"), "<!doctype html>").unwrap();
    fs::write(
        ok_demo.join("demo.toml"),
        "title = \"Sun\"\nblurb = \"Solar arc.\"\n",
    )
    .unwrap();
    assert_eq!(check_all_demos_have_toml(&root), Ok(()));

    let zeta = root.join("site/demos/zeta");
    fs::create_dir_all(&zeta).unwrap();
    fs::write(zeta.join("index.html"), "<!doctype html>").unwrap();
    let one_err = check_all_demos_have_toml(&root).unwrap_err();
    assert!(
        one_err.contains("demo directory containing index.html missing demo.toml: zeta/demo.toml"),
        "{one_err}"
    );

    let alpha = root.join("site/demos/alpha");
    fs::create_dir_all(&alpha).unwrap();
    fs::write(alpha.join("index.html"), "<!doctype html>").unwrap();
    let two_err = check_all_demos_have_toml(&root).unwrap_err();
    assert!(
        two_err.contains(
            "demo directories containing index.html missing demo.toml: alpha/demo.toml, zeta/demo.toml"
        ),
        "{two_err}"
    );
    let _ = fs::remove_dir_all(&root);
}

/// `parse_demo_toml` parses all gallery manifest fields (`capabilities`,
/// `description`, `manifest_title`, `thumbnail`, `manifest_order`), defaults
/// them cleanly when omitted, and rejects malformed values with file/line context.
#[test]
fn parse_demo_toml_handles_manifest_fields_and_invalid_values() {
    let full = r#"
title = "Wildfire"
blurb = "Wind-driven fire spread."
crates = ["simbiguity-wildfire"]
order = 145
capabilities = [
  "wildfire.rothermel.spread",
  "wildfire.mtt.elliptical",
]
description = """
Rothermel surface spread across live terrain.
"""
manifest_title = "Wildfire Spread"
thumbnail = "wildfire/custom.png"
manifest_order = 12
"#;
    let meta = parse_demo_toml("wildfire", full).expect("valid manifest fields");
    assert_eq!(
        meta.capabilities,
        vec!["wildfire.rothermel.spread", "wildfire.mtt.elliptical"]
    );
    assert_eq!(
        meta.description.as_deref(),
        Some("Rothermel surface spread across live terrain.")
    );
    assert_eq!(meta.manifest_title.as_deref(), Some("Wildfire Spread"));
    assert_eq!(meta.thumbnail.as_deref(), Some("wildfire/custom.png"));
    assert_eq!(meta.manifest_order, Some(12));

    let minimal = parse_demo_toml("min", "title = \"Min\"\nblurb = \"Short.\"\n").unwrap();
    assert!(minimal.capabilities.is_empty());
    assert_eq!(minimal.description, None);
    assert_eq!(minimal.manifest_title, None);
    assert_eq!(minimal.thumbnail, None);
    assert_eq!(minimal.manifest_order, None);

    let bad_cases = [
        (
            "title = \"ok\"\nblurb = \"ok\"\nmanifest_order = -1\n",
            "expected non-negative integer for `manifest_order`",
        ),
        (
            "title = \"ok\"\nblurb = \"ok\"\ncapabilities = \"not-an-array\"\n",
            "expected an [array]",
        ),
        (
            "title = \"ok\"\nblurb = \"ok\"\nmanifest_title = 42\n",
            "expected a \"string\"",
        ),
        (
            "title = \"ok\"\nblurb = \"ok\"\nthumbnail = 42\n",
            "expected a \"string\"",
        ),
    ];
    for (input, expected) in bad_cases {
        let err = parse_demo_toml("bad", input).unwrap_err();
        assert!(
            err.contains("bad/demo.toml") && err.contains(expected),
            "input `{input}` produced `{err}`, expected `{expected}`"
        );
    }
}

/// `render_manifest_json` sorts demos by `(manifest_order.or(order), slug)`,
/// includes demos with `readme = false`, applies fallback defaults for omitted
/// gallery fields, and preserves explicit overrides.
#[test]
fn render_manifest_json_orders_applies_defaults_and_includes_non_readme_demos() {
    let demos = vec![
        DemoMeta {
            slug: "fallback-order".into(),
            title: "Fallback Order".into(),
            blurb: "Uses README title and blurb.".into(),
            order: Some(20),
            readme: false,
            ..Default::default()
        },
        DemoMeta {
            slug: "override-first".into(),
            title: "README Title".into(),
            blurb: "README blurb.".into(),
            order: Some(90),
            readme: true,
            capabilities: vec!["cap.one".into(), "cap.two".into()],
            description: Some("Gallery description.".into()),
            manifest_title: Some("Gallery Title".into()),
            thumbnail: Some("custom/thumb.webp".into()),
            manifest_order: Some(10),
            ..Default::default()
        },
        DemoMeta {
            slug: "unnumbered".into(),
            title: "Unnumbered".into(),
            blurb: "Sorts last by slug.".into(),
            ..Default::default()
        },
    ];

    let rendered = render_manifest_json(&demos);
    let parsed = crate::json::parse(&rendered).expect("rendered manifest must be valid JSON");
    let items = parsed.items();
    assert_eq!(items.len(), 3);

    assert_eq!(
        items[0].get("slug").and_then(|v| v.as_str()),
        Some("override-first")
    );
    assert_eq!(
        items[0].get("title").and_then(|v| v.as_str()),
        Some("Gallery Title")
    );
    assert_eq!(
        items[0].get("description").and_then(|v| v.as_str()),
        Some("Gallery description.")
    );
    assert_eq!(
        items[0].get("thumbnail").and_then(|v| v.as_str()),
        Some("custom/thumb.webp")
    );
    let caps: Vec<&str> = items[0]
        .get("capabilities")
        .unwrap()
        .items()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(caps, vec!["cap.one", "cap.two"]);

    assert_eq!(
        items[1].get("slug").and_then(|v| v.as_str()),
        Some("fallback-order")
    );
    assert_eq!(
        items[1].get("title").and_then(|v| v.as_str()),
        Some("Fallback Order")
    );
    assert_eq!(
        items[1].get("description").and_then(|v| v.as_str()),
        Some("Uses README title and blurb.")
    );
    assert!(items[1].get("capabilities").unwrap().items().is_empty());
    assert_eq!(
        items[1].get("thumbnail").and_then(|v| v.as_str()),
        Some("fallback-order/thumb.png")
    );

    assert_eq!(
        items[2].get("slug").and_then(|v| v.as_str()),
        Some("unnumbered")
    );
    assert!(rendered.contains("\"capabilities\": []"), "{rendered}");
    assert!(rendered.ends_with("]\n"), "{rendered}");
}

/// `render_manifest_json` emits `[]\n` for an empty slice and escapes JSON
/// control characters, quotes, and backslashes while preserving UTF-8 text.
#[test]
fn render_manifest_json_handles_empty_list_and_json_escapes() {
    assert_eq!(render_manifest_json(&[]), "[]\n");

    let demos = vec![DemoMeta {
        slug: "escape".into(),
        title: "Waves — 360° \"Light\"".into(),
        blurb: "Line 1\nLine 2\r\t\\bell:\u{0007}".into(),
        ..Default::default()
    }];
    let rendered = render_manifest_json(&demos);
    assert!(
        rendered.contains("Waves — 360° \\\"Light\\\""),
        "{rendered}"
    );
    assert!(
        rendered.contains("Line 1\\nLine 2\\r\\t\\\\bell:\\u0007"),
        "{rendered}"
    );

    let parsed = crate::json::parse(&rendered).expect("escaped manifest must parse cleanly");
    let entry = &parsed.items()[0];
    assert_eq!(
        entry.get("title").and_then(|v| v.as_str()),
        Some("Waves — 360° \"Light\"")
    );
    assert_eq!(
        entry.get("description").and_then(|v| v.as_str()),
        Some("Line 1\nLine 2\r\t\\bell:\u{0007}")
    );
}

/// `write_manifest` creates and updates `site/demos/manifest.json` idempotently,
/// `check_manifest` reports missing or stale manifests naming `cargo run -p xtask -- manifest`,
/// and a missing `demo.toml` failure leaves an existing `manifest.json` untouched.
#[test]
fn write_manifest_is_idempotent_and_check_manifest_detects_missing_or_stale() {
    let root = scratch("manifest-stale");
    let demo_dir = root.join("site/demos/wildfire");
    fs::create_dir_all(&demo_dir).unwrap();
    fs::write(demo_dir.join("index.html"), "<!doctype html>").unwrap();
    fs::write(
        demo_dir.join("demo.toml"),
        "title = \"Wildfire\"\nblurb = \"Surface spread.\"\ncapabilities = [\"wildfire.rothermel.spread\"]\n",
    )
    .unwrap();

    let missing_err = check_manifest(&root).unwrap_err();
    assert!(
        missing_err.contains("cargo run -p xtask -- manifest"),
        "expected regeneration hint when missing, got: {missing_err}"
    );

    assert_eq!(write_manifest(&root), Ok(true));
    assert_eq!(write_manifest(&root), Ok(false));
    assert_eq!(check_manifest(&root), Ok(()));

    let before = fs::read_to_string(root.join("site/demos/manifest.json")).unwrap();
    // Introduce an orphan demo directory: write_manifest must fail and leave
    // the existing manifest.json intact on disk.
    let orphan = root.join("site/demos/orphan");
    fs::create_dir_all(&orphan).unwrap();
    fs::write(orphan.join("index.html"), "<!doctype html>").unwrap();
    let orphan_err = write_manifest(&root).unwrap_err();
    assert!(orphan_err.contains("orphan/demo.toml"), "{orphan_err}");
    assert_eq!(
        fs::read_to_string(root.join("site/demos/manifest.json")).unwrap(),
        before
    );
    fs::remove_dir_all(&orphan).unwrap();

    // Mutate demo.toml without regenerating: check_manifest must fail naming the command.
    fs::write(
        demo_dir.join("demo.toml"),
        "title = \"Wildfire\"\nblurb = \"Updated spread.\"\ncapabilities = [\"wildfire.rothermel.spread\"]\n",
    )
    .unwrap();
    let stale_err = check_manifest(&root).unwrap_err();
    assert!(
        stale_err.contains("cargo run -p xtask -- manifest"),
        "expected regeneration hint when stale, got: {stale_err}"
    );
    let _ = fs::remove_dir_all(&root);
}

/// `[interaction]` parsing, validation, and `manifest.json` serialization accept
/// `orbit`, `walk`, `slider:<id>`, and `click:<selector>`, reject malformed
/// values or unknown tables, and confirm every real repo demo declares one.
#[test]
fn parse_demo_toml_and_manifest_handle_interaction_kinds() {
    use crate::readme_demos_parse::validate_interaction_kind;

    for valid in ["orbit", "walk", "slider:speed", "click:#reset"] {
        assert_eq!(validate_interaction_kind(valid), Ok(()));
        let toml =
            format!("title = \"Demo\"\nblurb = \"Blurb.\"\n\n[interaction]\nkind = \"{valid}\"\n");
        let meta = parse_demo_toml("demo", &toml).expect("valid interaction");
        assert_eq!(meta.interaction.as_deref(), Some(valid));
        let rendered = render_manifest_json(&[meta]);
        assert!(
            rendered.contains(&format!("\"interaction\": \"{valid}\"")),
            "expected manifest interaction `{valid}`, got: {rendered}"
        );
    }

    for invalid in ["", "drag", "slider:", "slider:   ", "click:", "click:  "] {
        assert!(
            validate_interaction_kind(invalid).is_err(),
            "expected `{invalid}` to be rejected"
        );
    }

    let bad_table = "title = \"Demo\"\nblurb = \"Blurb.\"\n[other]\nkind = \"orbit\"\n";
    assert!(parse_demo_toml("demo", bad_table)
        .unwrap_err()
        .contains("unknown table `[other]`"));

    let bad_key = "title = \"Demo\"\nblurb = \"Blurb.\"\n[interaction]\nmode = \"orbit\"\n";
    assert!(parse_demo_toml("demo", bad_key)
        .unwrap_err()
        .contains("unknown key `mode` in `[interaction]`"));

    let real_demos = load_demos(&crate::repo_root()).expect("load real demos");
    let missing_interaction: Vec<&str> = real_demos
        .iter()
        .filter(|d| d.interaction.is_none())
        .map(|d| d.slug.as_str())
        .collect();
    assert!(
        missing_interaction.is_empty(),
        "every demo.toml must declare [interaction]: missing {missing_interaction:?}"
    );
}

/// `parse_demo_toml` parses `[realism]` capture configuration fields, applies
/// defaults for omitted capture fields, and rejects unknown tables or invalid
/// realism values with actionable file/line errors.
#[test]
fn parse_demo_toml_handles_realism_section_and_validation() {
    let full = r#"
title = "Open Sea"
blurb = "Spectral ocean waves."

[realism]
view_3d = true
pose = "buoy"
hash = "preset=buoy&t=4.5"
seed = 42
time = 4.5
settle_frames = 16
stability_frames = 6
"#;
    let meta = parse_demo_toml("sea", full).expect("valid [realism] section");
    assert_eq!(
        meta.realism,
        Some(RealismConfig {
            view_3d: true,
            pose: "buoy".into(),
            hash: "preset=buoy&t=4.5".into(),
            seed: 42,
            time: 4.5,
            settle_frames: 16,
            stability_frames: 6,
        })
    );

    let defaults = parse_demo_toml(
        "room",
        "title = \"Room\"\nblurb = \"Interior.\"\n\n[realism]\nview_3d = true\n",
    )
    .expect("minimal [realism] section");
    assert_eq!(
        defaults.realism,
        Some(RealismConfig {
            view_3d: true,
            ..RealismConfig::default()
        })
    );

    let bad_cases = [
        (
            "title = \"ok\"\nblurb = \"ok\"\n[unknown]\nfoo = 1\n",
            "unknown table `[unknown]`",
        ),
        (
            "title = \"ok\"\nblurb = \"ok\"\n[realism]\nview_3d = \"yes\"\n",
            "expected `true` or `false` for `view_3d`",
        ),
        (
            "title = \"ok\"\nblurb = \"ok\"\n[realism]\nseed = -1\n",
            "expected non-negative integer for `seed`",
        ),
        (
            "title = \"ok\"\nblurb = \"ok\"\n[realism]\ntime = -0.5\n",
            "expected non-negative finite number for `time`",
        ),
        (
            "title = \"ok\"\nblurb = \"ok\"\n[realism]\nextra = 1\n",
            "unknown [realism] key `extra`",
        ),
    ];
    for (input, expected) in bad_cases {
        let err = parse_demo_toml("bad", input).unwrap_err();
        assert!(
            err.contains("bad/demo.toml") && err.contains(expected),
            "input `{input}` produced `{err}`, expected `{expected}`"
        );
    }
}

/// `load_3d_demos` returns only demos with `[realism] view_3d = true` in
/// deterministic order, excluding plot-only demos and `view_3d = false` entries.
#[test]
fn load_3d_demos_filters_to_3d_manifests_only() {
    let root = scratch("load-3d");
    let write_demo = |slug: &str, content: &str| {
        let dir = root.join("site/demos").join(slug);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("demo.toml"), content).unwrap();
    };
    write_demo(
        "house",
        "title = \"House\"\nblurb = \"Room.\"\norder = 10\n[realism]\nview_3d = true\npose = \"noon\"\n",
    );
    write_demo(
        "tides",
        "title = \"Tides\"\nblurb = \"2D harmonic plot.\"\norder = 20\n",
    );
    write_demo(
        "plot2d",
        "title = \"Plot\"\nblurb = \"Explicitly 2D.\"\norder = 30\n[realism]\nview_3d = false\n",
    );
    write_demo(
        "sea",
        "title = \"Sea\"\nblurb = \"Ocean.\"\norder = 40\n[realism]\nview_3d = true\nseed = 7\n",
    );

    let demos = load_3d_demos(&root).expect("load_3d_demos");
    let slugs: Vec<&str> = demos.iter().map(|d| d.slug.as_str()).collect();
    assert_eq!(slugs, vec!["house", "sea"]);
    let _ = fs::remove_dir_all(&root);
}

/// Every gallery card's image is a real, non-empty file: a manifest thumbnail
/// with no PNG behind it renders as a broken image on the home page.
#[test]
fn every_manifest_thumbnail_exists() {
    let root = crate::repo_root();
    let missing: Vec<String> = load_demos(&root)
        .expect("demos load")
        .iter()
        .map(crate::readme_demos::resolved_thumbnail)
        .filter(|t| {
            !fs::metadata(root.join("site/demos").join(t))
                .map(|m| m.is_file() && m.len() > 0)
                .unwrap_or(false)
        })
        .collect();
    assert!(missing.is_empty(), "missing thumbnails: {missing:?}");
    crate::readme_demos::check_manifest_thumbnails(&root)
        .expect("every manifest thumbnail must exist on disk");
}
