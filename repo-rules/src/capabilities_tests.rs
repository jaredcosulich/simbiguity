use super::*;

/// A complete capabilities manifest yields one capability per `[[capability]]`
/// table with its name, description, demo link, and `proves` patterns parsed.
#[test]
fn parses_every_key_of_each_capability() {
    let text = r#"
# The circuit engine.
[[capability]]
name = "Ohm's law"
description = "Current through a resistor."
demo = "demos/hello-circuit/#closed"
proves = ["tests/analysis::ohms_law_single_resistor", "mna::tests"]

[[capability]]
name = "Short circuits"
description = "Detected, not solved."
proves = []
"#;
    let caps = parse(text).unwrap();
    assert_eq!(caps.len(), 2);
    assert_eq!(caps[0].name, "Ohm's law");
    assert_eq!(caps[0].demo.as_deref(), Some("demos/hello-circuit/#closed"));
    assert_eq!(
        caps[0].proves,
        vec!["tests/analysis::ohms_law_single_resistor", "mna::tests"]
    );
    assert_eq!(caps[1].demo, None);
    assert!(caps[1].proves.is_empty());
}

/// A `proves` array may span multiple lines with inline `#` comments and a
/// trailing comma without losing any entries.
#[test]
fn parses_a_multi_line_array() {
    let text = r#"
[[capability]]
name = "Bridges"
proves = [
  "a::tests", # the unit tests
  "tests/analysis::bridge",
]
"#;
    let caps = parse(text).unwrap();
    assert_eq!(caps[0].proves, vec!["a::tests", "tests/analysis::bridge"]);
}

/// A `#` character inside a quoted string (such as a URL fragment) is kept as
/// literal text rather than starting a comment.
#[test]
fn hash_inside_a_string_is_kept() {
    let caps = parse("[[capability]]\nname = \"x\"\ndemo = \"demos/a/#closed\" # note\n").unwrap();
    assert_eq!(caps[0].demo.as_deref(), Some("demos/a/#closed"));
}

/// Escaped quotes, backslashes, newlines, and tabs inside quoted capability
/// strings are decoded into their literal characters.
#[test]
fn decodes_string_escapes() {
    let caps = parse(
        r#"[[capability]]
name = "say \"hi\" \\ there\n\tok""#,
    )
    .unwrap();
    assert_eq!(caps[0].name, "say \"hi\" \\ there\n\tok");
}

/// A key-value pair placed before the first `[[capability]]` header is
/// rejected with the offending line number.
#[test]
fn key_before_first_table_is_an_error() {
    let e = parse("name = \"x\"\n").unwrap_err();
    assert_eq!(e.line, 1);
    assert!(e.message.contains("before the first"));
}

/// A misspelled capability key is reported as an error with its line number
/// rather than being silently ignored.
#[test]
fn unknown_key_is_an_error() {
    let e = parse("[[capability]]\nname = \"x\"\ndemos = \"y\"\n").unwrap_err();
    assert_eq!(e.line, 3);
    assert!(e.message.contains("unknown key `demos`"));
}

/// A non-comment line missing an `=` assignment is rejected with its line
/// number.
#[test]
fn line_without_equals_is_an_error() {
    let e = parse("[[capability]]\nname\n").unwrap_err();
    assert_eq!(e.line, 2);
}

/// Every `[[capability]]` table must declare a `name`; omitting it produces
/// an error identifying the unnamed entry.
#[test]
fn unnamed_capability_is_an_error() {
    let e = parse("[[capability]]\ndescription = \"x\"\n").unwrap_err();
    assert!(e.message.contains("#1 has no name"));
}

/// Unquoted values, unclosed strings, trailing tokens, bad escapes, and
/// non-array `proves` values are all rejected as parse errors.
#[test]
fn malformed_strings_are_errors() {
    assert!(parse("[[capability]]\nname = x\n").is_err());
    assert!(parse("[[capability]]\nname = \"open\n").is_err());
    assert!(parse("[[capability]]\nname = \"a\" b\n").is_err());
    assert!(parse("[[capability]]\nname = \"\\q\"\n").is_err());
    assert!(parse("[[capability]]\nname = \"x\"\nproves = \"a\"\n").is_err());
}

/// A manifest containing only comments and blank lines parses cleanly to an
/// empty capability list.
#[test]
fn empty_manifest_is_empty() {
    assert_eq!(parse("# nothing yet\n\n").unwrap(), vec![]);
}

/// A `proves` pattern naming a full module-and-function path matches only
/// that exact test.
#[test]
fn proves_matches_a_full_test_path() {
    assert!(proves(
        "tests/analysis::ohms_law",
        "tests/analysis",
        "ohms_law"
    ));
    assert!(!proves("tests/analysis::ohms_law", "tests/analysis", "kvl"));
}

/// A `proves` pattern naming a module matches every test inside that module
/// and its submodules without matching unrelated prefixes.
#[test]
fn proves_matches_a_module_and_its_submodules() {
    assert!(proves("mna::tests", "mna::tests", "x"));
    assert!(proves("mna", "mna::tests", "x"));
    assert!(!proves("mna", "mna_extra::tests", "x"));
}

/// A test declared directly at the test binary root matches a `proves`
/// pattern given by its bare function name.
#[test]
fn proves_matches_a_root_test_by_name() {
    assert!(proves("smoke", "", "smoke"));
    assert!(!proves("smoke", "", "other"));
}

/// Every crate's real `capabilities.toml` must parse. The engine status
/// page is built from these files on deploy, so one malformed manifest
/// takes the whole site down; checking them here makes `cargo test`
/// catch it long before a push to main does.
#[test]
fn every_crate_manifest_in_the_repo_parses() {
    let crates = crate::repo_root().join("crates");
    let mut checked = 0;
    for entry in std::fs::read_dir(&crates).expect("crates/ is readable") {
        let dir = entry.expect("crates/ entry").path();
        if !has_manifest(&dir) {
            continue;
        }
        if let Err(e) = load_crate(&dir) {
            panic!("{e}");
        }
        checked += 1;
    }
    assert!(
        checked > 0,
        "found no capability manifests under {}",
        crates.display()
    );
}

/// The two test pairs the `unmatched_proves` tests below match against: a
/// unit test inside an inner `mod tests`, and an integration test.
fn sample_tests() -> Vec<(String, String)> {
    vec![
        ("invariants_tests::tests".into(), "kcl_with_diodes".into()),
        ("tests/ac".into(), "series_rlc_at_2f0".into()),
    ]
}

/// A capability that only lists its name and `proves` entries.
fn proving(name: &str, proves: &[&str]) -> Capability {
    Capability {
        name: name.into(),
        proves: proves.iter().map(|p| p.to_string()).collect(),
        ..Capability::default()
    }
}

/// Entries naming a real test, a real module or a module prefix all match,
/// so a capability that names its tests correctly reports nothing.
#[test]
fn unmatched_proves_accepts_tests_modules_and_prefixes() {
    let caps = [proving(
        "Diodes",
        &[
            "invariants_tests::tests::kcl_with_diodes",
            "invariants_tests::tests",
            "invariants_tests",
            "tests/ac::series_rlc_at_2f0",
            "tests/ac",
        ],
    )];
    assert_eq!(unmatched_proves(&caps, &sample_tests()), vec![]);
}

/// The three real mistakes this guard was written for: a path that skips
/// an inner `mod tests`, a test name that never existed, and a JavaScript
/// file `cargo test` never runs. Each is reported with its capability, in
/// manifest order.
#[test]
fn unmatched_proves_reports_each_dangling_entry_with_its_capability() {
    let caps = [
        proving("Diodes", &["invariants_tests::kcl_with_diodes"]),
        proving(
            "Probes",
            &["tests/ac::series_rlc_at_2f0", "site/test/ac.test.js"],
        ),
        proving("Resonance", &["tests/ac::driven_at_resonance_typo"]),
    ];
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(
        unmatched_proves(&caps, &sample_tests()),
        vec![
            pair("Diodes", "invariants_tests::kcl_with_diodes"),
            pair("Probes", "site/test/ac.test.js"),
            pair("Resonance", "tests/ac::driven_at_resonance_typo"),
        ]
    );
}

/// With no tests at all, every entry is dangling; an empty `proves` list
/// has nothing to check.
#[test]
fn unmatched_proves_with_no_tests_flags_every_entry() {
    let caps = [proving("A", &["x"]), proving("B", &[])];
    assert_eq!(
        unmatched_proves(&caps, &[]),
        vec![("A".to_string(), "x".to_string())]
    );
}

/// `source_tests` reads a crate's tests straight from its source, without
/// compiling it. A throwaway crate with one unit test in `src/lib.rs` and
/// one integration test in `tests/ohm.rs` yields both, the integration test
/// filed under the module `tests/ohm` just as the status report files it.
#[test]
fn source_tests_finds_unit_and_integration_tests() {
    let dir = std::env::temp_dir().join(format!("xtask-source-tests-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).expect("make src/");
    std::fs::create_dir_all(dir.join("tests")).expect("make tests/");
    std::fs::write(
        dir.join("src/lib.rs"),
        "#[cfg(test)]\nmod tests {\n    #[test]\n    fn unit() {}\n}\n",
    )
    .expect("write lib.rs");
    std::fs::write(dir.join("tests/ohm.rs"), "#[test]\nfn v_equals_ir() {}\n")
        .expect("write ohm.rs");
    std::fs::write(dir.join("tests/notes.txt"), "not rust").expect("write notes");

    let found = source_tests(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        found,
        vec![
            ("tests".to_string(), "unit".to_string()),
            ("tests/ohm".to_string(), "v_equals_ir".to_string()),
        ]
    );
}

/// A crate with no `src/lib.rs` and no `tests/` directory has no tests to
/// find, and reading it must not fail.
#[test]
fn source_tests_of_an_empty_directory_is_empty() {
    let dir = std::env::temp_dir().join(format!("xtask-source-empty-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("make dir");
    let found = source_tests(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(found, Vec::<(String, String)>::new());
}

/// Every `proves` entry in every real `capabilities.toml` must name a test
/// that exists. The engine status page marks a capability "untested" when
/// its entries match nothing, so a renamed test or a typo would quietly
/// publish a tested capability as unproven. Tests are found by reading
/// source, so this runs in milliseconds under `cargo test`, long before a
/// deploy would notice.
#[test]
fn every_proves_entry_in_the_repo_matches_a_test() {
    let crates = crate::repo_root().join("crates");
    assert_eq!(
        dangling_proves(&crates),
        Ok(Vec::new()),
        "capability `proves` entries that match no test"
    );
}

/// The repo-wide check walks every crate and labels each dangling entry
/// with its crate and capability. A throwaway `crates/` with one crate
/// whose manifest names one real and one missing test reports only the
/// missing one; a crate without a manifest is skipped.
#[test]
fn dangling_proves_labels_entries_with_crate_and_capability() {
    let root = std::env::temp_dir().join(format!("xtask-dangling-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let krate = root.join("simbiguity-demo");
    std::fs::create_dir_all(krate.join("tests")).expect("make tests/");
    std::fs::create_dir_all(root.join("no-manifest")).expect("make no-manifest/");
    std::fs::write(krate.join("tests/ohm.rs"), "#[test]\nfn v_equals_ir() {}\n")
        .expect("write ohm.rs");
    std::fs::write(
        krate.join("capabilities.toml"),
        "[[capability]]\nname = \"Ohm\"\nproves = [\"tests/ohm::v_equals_ir\", \"tests/ohm::missing\"]\n",
    )
    .expect("write manifest");

    let found = dangling_proves(&root);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(
        found,
        Ok(vec![
            "simbiguity-demo › Ohm: `tests/ohm::missing`".to_string()
        ])
    );
}

/// A pendulum model card, used by the model-card tests below.
const PENDULUM_CARD: &str = r#"
[[capability]]
name = "Pendulum"
model = "Simple pendulum: a point mass on a massless, rigid rod."
assumptions = [
  "No air resistance or pivot friction.",
  "The rod never stretches.",
]
valid_range = "Any amplitude; time steps up to about 1/60 s."
references = [
  { title = "OpenStax University Physics, 15.4 Pendulums", url = "https://openstax.org/books/university-physics-volume-1/pages/15-4-pendulums" },
  { title = "Feynman Lectures I-21", url = "https://www.feynmanlectures.caltech.edu/I_21.html" },
]
"#;

/// A model card's four keys are read from the manifest: the one-line
/// model, each assumption, the valid range, and every reference as a
/// title plus a link a learner can follow.
#[test]
fn references_parse_as_title_and_url() {
    let caps = parse(PENDULUM_CARD).unwrap();
    let cap = &caps[0];
    assert_eq!(
        cap.model.as_deref(),
        Some("Simple pendulum: a point mass on a massless, rigid rod.")
    );
    assert_eq!(
        cap.assumptions,
        vec![
            Assumption::plain("No air resistance or pivot friction."),
            Assumption::plain("The rod never stretches."),
        ]
    );
    assert_eq!(
        cap.valid_range.as_deref(),
        Some("Any amplitude; time steps up to about 1/60 s.")
    );
    assert_eq!(
        cap.references,
        vec![
            Reference {
                title: "OpenStax University Physics, 15.4 Pendulums".into(),
                url: "https://openstax.org/books/university-physics-volume-1/pages/15-4-pendulums"
                    .into(),
            },
            Reference {
                title: "Feynman Lectures I-21".into(),
                url: "https://www.feynmanlectures.caltech.edu/I_21.html".into(),
            },
        ]
    );
    // One `{ title, url }` table on one line is exactly one reference.
    let one = parse(
        "[[capability]]\nname = \"x\"\nreferences = [{ title = \"NIST\", url = \"https://www.nist.gov\" }]\n",
    )
    .unwrap();
    assert_eq!(one[0].references.len(), 1);
}

/// Keys inside a reference may come in either order, and an empty list
/// is allowed by the parser (the model-card check is what demands one).
#[test]
fn references_accept_any_key_order_and_an_empty_list() {
    let text =
        "[[capability]]\nname = \"x\"\nreferences = [{ url = \"http://a.org\", title = \"A\" }]\n";
    let caps = parse(text).unwrap();
    assert_eq!(caps[0].references[0].title, "A");
    assert_eq!(caps[0].references[0].url, "http://a.org");
    let empty = parse("[[capability]]\nname = \"x\"\nreferences = []\n").unwrap();
    assert!(empty[0].references.is_empty());
}

/// A citation nobody can follow is worse than none, so the parser refuses
/// a reference with no title, no web link, a stray key, or a bare string
/// where an inline `{ title, url }` table belongs — each with the line.
#[test]
fn malformed_references_are_errors() {
    let bad = [
        r#"references = [{ url = "https://a.org" }]"#,
        r#"references = [{ title = "A" }]"#,
        r#"references = [{ title = "A", url = "ftp://a.org" }]"#,
        r#"references = [{ title = "A", url = "https://a.org", page = "3" }]"#,
        r#"references = ["https://a.org"]"#,
        r#"references = { title = "A", url = "https://a.org" }"#,
    ];
    for line in bad {
        let text = format!("[[capability]]\nname = \"x\"\n{line}\n");
        let e = parse(&text).expect_err(line);
        assert_eq!(e.line, 3, "{line}");
    }
}

/// Engines that compute how the world behaves need model cards; crates
/// that only present a simulation (rendering, animation, plotting, maths
/// helpers, puzzles, browser bridges) do not. A brand-new engine crate is
/// covered by default, so it cannot ship without one by accident.
#[test]
fn simulation_crates_need_model_cards_and_presentation_crates_do_not() {
    for engine in [
        "simbiguity-circuits",
        "simbiguity-physics",
        "simbiguity-core",
        "simbiguity-optics",
    ] {
        assert!(needs_model_card(engine), "{engine}");
    }
    for presenter in [
        "simbiguity",
        "simbiguity-render",
        "simbiguity-anim",
        "simbiguity-math",
        "simbiguity-circuits-wasm",
        "simbiguity-circuits-view",
        "simbiguity-circuits-puzzle",
        "repo-rules",
        "xtask",
    ] {
        assert!(!needs_model_card(presenter), "{presenter}");
    }
}

/// A complete card is missing nothing; a capability with no card is
/// missing all three required parts, named in the order a learner reads
/// them. `valid_range` is encouraged but not required.
#[test]
fn missing_card_fields_lists_what_is_absent() {
    let full = &parse(PENDULUM_CARD).unwrap()[0];
    assert!(missing_card_fields(full).is_empty());
    let bare = Capability {
        name: "Friction".into(),
        ..Capability::default()
    };
    assert_eq!(
        missing_card_fields(&bare),
        vec!["model", "assumptions", "references"]
    );
    let blank_model = Capability {
        model: Some("   ".into()),
        ..full.clone()
    };
    assert_eq!(missing_card_fields(&blank_model), vec!["model"]);
}

/// A capability with no card is reported by crate and name, so the
/// failure message tells the author exactly which manifest entry to fix.
/// Presentation crates report nothing even without cards.
#[test]
fn model_card_gaps_name_the_crate_and_capability() {
    let mut caps = parse(PENDULUM_CARD).unwrap();
    caps.push(Capability {
        name: "Friction".into(),
        assumptions: vec![Assumption::plain("Coulomb friction.")],
        ..Capability::default()
    });
    assert_eq!(
        model_card_gaps("simbiguity-physics", &caps),
        vec!["simbiguity-physics › Friction: missing model, references"]
    );
    assert!(model_card_gaps("simbiguity-render", &caps).is_empty());
}

/// Every capability of every simulation crate in the repo states its
/// model, its assumptions and at least one reference. This is the check
/// that keeps the status page honest: an engine cannot claim a capability
/// without saying which physics it trusts and where to read about it.
#[test]
fn every_simulation_capability_has_a_model_card() {
    let crates = crate::repo_root().join("crates");
    let mut gaps = Vec::new();
    let mut carded = 0;
    for entry in std::fs::read_dir(&crates).expect("crates/ is readable") {
        let dir = entry.expect("crates/ entry").path();
        if !has_manifest(&dir) {
            continue;
        }
        let name = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let caps = load_crate(&dir).expect("manifest parses");
        if needs_model_card(&name) {
            carded += caps.len();
        }
        gaps.extend(model_card_gaps(&name, &caps));
    }
    assert!(carded > 0, "no simulation capabilities found");
    assert_eq!(gaps, Vec::<String>::new(), "capabilities missing a card");
}

/// `slug_for_name` produces stable lowercase ASCII filenames, strips
/// apostrophes, truncates long titles at word boundaries, and falls back to
/// `"capability"` on non-alphanumeric input.
#[test]
fn slug_for_name_normalizes_and_truncates() {
    assert_eq!(slug_for_name("Ohm's law"), "ohms-law");
    assert_eq!(
        slug_for_name("Kirchhoff\u{2019}s current & voltage"),
        "kirchhoffs-current-voltage"
    );
    assert_eq!(slug_for_name("   ---   "), "capability");
    let long = "a very long capability title with many descriptive words exceeding sixty four characters total";
    let slug = slug_for_name(long);
    assert!(slug.len() <= 64, "slug too long: {slug}");
    assert!(!slug.ends_with('-'), "slug ends with dash: {slug}");
}

/// `split_manifest_blocks` splits multi-capability TOML into one block per
/// capability, keeps adjacent `#` comments attached, and disambiguates
/// duplicate slugs with numeric suffixes.
#[test]
fn split_manifest_blocks_preserves_comments_and_disambiguates_duplicates() {
    let manifest = "\
# First note
[[capability]]
name = \"Ohm's law\"
description = \"First.\"

# Second note
[[capability]]
name = \"Ohm's law\"
description = \"Second.\"
";
    let blocks = split_manifest_blocks(manifest).expect("split succeeds");
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].0, "ohms-law");
    assert!(blocks[0].1.starts_with("# First note\n[[capability]]\n"));
    assert_eq!(blocks[1].0, "ohms-law-2");
    assert!(blocks[1].1.starts_with("# Second note\n[[capability]]\n"));
    assert!(split_manifest_blocks("# empty\n").unwrap().is_empty());
}

/// `has_manifest`, `load_crate`, `migrate_crate`, and `migrate_all` read both
/// `capabilities/*.toml` and legacy `capabilities.toml`, split legacy manifests
/// into per-capability files while removing the old file, and leave the legacy
/// file intact on parse error.
#[test]
fn per_file_capabilities_load_and_migrate_cleanly() {
    let root = std::env::temp_dir().join(format!("repo-rules-cap-store-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let crate_a = root.join("crates/simbiguity-a");
    let crate_bad = root.join("crates/simbiguity-bad");
    std::fs::create_dir_all(&crate_a).unwrap();
    std::fs::create_dir_all(&crate_bad).unwrap();
    std::fs::write(
        crate_a.join("Cargo.toml"),
        "[package]\nname = \"simbiguity-a\"\n",
    )
    .unwrap();

    assert!(!has_manifest(&crate_a));

    let legacy_toml = "\
[[capability]]
name = \"Alpha\"
description = \"First capability.\"

[[capability]]
name = \"Beta\"
description = \"Second capability.\"
";
    std::fs::write(crate_a.join("capabilities.toml"), legacy_toml).unwrap();
    assert!(has_manifest(&crate_a));
    assert_eq!(load_crate(&crate_a).unwrap().len(), 2);

    // migrate_all splits crates/*/capabilities.toml and removes the legacy file.
    migrate_all(&root).expect("migrate_all succeeds");
    assert!(!crate_a.join("capabilities.toml").exists());
    assert!(crate_a.join("capabilities/alpha.toml").is_file());
    assert!(crate_a.join("capabilities/beta.toml").is_file());
    assert!(has_manifest(&crate_a));
    let loaded = load_crate(&crate_a).unwrap();
    let names: Vec<&str> = loaded.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, vec!["Alpha", "Beta"]);

    // Second migrate_crate is a no-op returning 0.
    assert_eq!(migrate_crate(&crate_a).unwrap(), 0);

    // Malformed legacy manifest errors without deleting capabilities.toml.
    std::fs::write(
        crate_bad.join("capabilities.toml"),
        "[[capability]]\nbad_key = \"x\"\n",
    )
    .unwrap();
    assert!(migrate_crate(&crate_bad).is_err());
    assert!(crate_bad.join("capabilities.toml").is_file());

    let _ = std::fs::remove_dir_all(&root);
}

/// Mixed plain strings and inline `{ text, breaks, watch }` tables parse into
/// `Assumption` entries in order, with optional `breaks` and `watch` fields.
#[test]
fn assumptions_parse_strings_and_inline_tables() {
    let text = r#"
[[capability]]
name = "Pendulum"
assumptions = [
  "No air resistance.",
  { text = "Small swings only.", breaks = "world_tests::pendulum_large_angle", watch = "demos/physics/#preset=pendulum&angle=90" },
  { text = "Rods never stretch.", breaks = "world_tests::rod_length_drifts_at_large_dt" },
  { watch = "demos/physics/#preset=chain", text = "Massless rods." },
]
"#;
    let caps = parse(text).unwrap();
    assert_eq!(
        caps[0].assumptions,
        vec![
            Assumption::plain("No air resistance."),
            Assumption {
                text: "Small swings only.".into(),
                breaks: Some("world_tests::pendulum_large_angle".into()),
                watch: Some("demos/physics/#preset=pendulum&angle=90".into()),
            },
            Assumption {
                text: "Rods never stretch.".into(),
                breaks: Some("world_tests::rod_length_drifts_at_large_dt".into()),
                watch: None,
            },
            Assumption {
                text: "Massless rods.".into(),
                breaks: None,
                watch: Some("demos/physics/#preset=chain".into()),
            },
        ]
    );
    assert_eq!(assumption_coverage_in_caps(&caps), (2, 4));
    assert_eq!(Assumption::from("plain"), Assumption::plain("plain"));
    assert_eq!(
        Assumption::from(String::from("owned")),
        Assumption::plain("owned")
    );
}

/// Malformed assumption inline tables (missing/blank `text`, empty `breaks` or
/// `watch`, unknown keys, unterminated table, or non-array) are rejected.
#[test]
fn malformed_assumptions_are_errors() {
    let bad = [
        r#"assumptions = [{ breaks = "world_tests::x" }]"#,
        r#"assumptions = [{ text = "   ", breaks = "world_tests::x" }]"#,
        r#"assumptions = [{ text = "ok", breaks = "" }]"#,
        r#"assumptions = [{ text = "ok", watch = "  " }]"#,
        r#"assumptions = [{ text = "ok", extra = "nope" }]"#,
        r#"assumptions = [{ text = "ok""#,
        r#"assumptions = "not an array""#,
    ];
    for line in bad {
        let text = format!("[[capability]]\nname = \"x\"\n{line}\n");
        let e = parse(&text).expect_err(line);
        assert_eq!(e.line, 3, "{line}");
    }
}

/// `unmatched_breaks`, `dangling_breaks`, `watch_page_exists`, and
/// `dangling_watches` catch missing `breaks` test paths and missing `watch`
/// demo pages while accepting valid ones.
#[test]
fn dangling_breaks_and_watches_flag_missing_targets() {
    let root = std::env::temp_dir().join(format!("repo-rules-breaks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let crates = root.join("crates");
    let krate = crates.join("simbiguity-demo");
    let site = root.join("site");
    std::fs::create_dir_all(krate.join("tests")).unwrap();
    std::fs::create_dir_all(site.join("demos/physics")).unwrap();
    std::fs::write(site.join("demos/physics/index.html"), "<!doctype html>").unwrap();
    std::fs::write(krate.join("tests/edge.rs"), "#[test]\nfn it_breaks() {}\n").unwrap();
    std::fs::write(
        krate.join("capabilities.toml"),
        r#"
[[capability]]
name = "Edge"
assumptions = [
  "Plain.",
  { text = "Valid edge.", breaks = "tests/edge::it_breaks", watch = "demos/physics/#preset=pendulum" },
  { text = "Missing test.", breaks = "tests/edge::missing_fn", watch = "demos/missing/#x" },
]
"#,
    )
    .unwrap();

    assert!(watch_page_exists(&site, "demos/physics/#preset=pendulum"));
    assert!(watch_page_exists(&site, "/demos/physics/?embed#x"));
    assert!(watch_page_exists(&site, "demos/physics/index.html"));
    assert!(!watch_page_exists(&site, "demos/missing/#x"));
    assert!(!watch_page_exists(&site, "../etc/passwd"));
    assert!(!watch_page_exists(&site, "#only-hash"));

    assert_eq!(
        dangling_breaks(&crates),
        Ok(vec![
            "simbiguity-demo › Edge: `tests/edge::missing_fn`".to_string()
        ])
    );
    assert_eq!(
        dangling_watches(&crates, &site),
        Ok(vec![
            "simbiguity-demo › Edge: `demos/missing/#x`".to_string()
        ])
    );

    let caps = load_crate(&krate).unwrap();
    assert_eq!(
        unmatched_breaks(&caps, &[("tests/edge".into(), "it_breaks".into())]),
        vec![("Edge".to_string(), "tests/edge::missing_fn".to_string())]
    );

    let _ = std::fs::remove_dir_all(&root);
}

/// Every assumption `breaks` entry across all crates resolves to a real Rust
/// test and every `watch` link points to an existing page under `site/`.
#[test]
fn every_assumption_breaks_entry_matches_a_test() {
    let root = crate::repo_root();
    let crates = root.join("crates");
    let site = root.join("site");
    let breaks = dangling_breaks(&crates).expect("crates/ capability manifests parse");
    assert_eq!(
        breaks.len(),
        0,
        "assumption `breaks` entries that match no test: {breaks:?}"
    );
    let watches = dangling_watches(&crates, &site).expect("crates/ capability manifests parse");
    assert_eq!(
        watches.len(),
        0,
        "assumption `watch` links whose page does not exist under site/: {watches:?}"
    );
}

/// The physics engine model cards carry at least 8 assumptions with verified
/// `breaks` tests after the physics slice lands.
#[test]
fn assumption_coverage_count() {
    let physics = crate::repo_root().join("crates/simbiguity-physics");
    let caps = load_crate(&physics).expect("simbiguity-physics capabilities parse");
    let (with_breaks, total) = assumption_coverage_in_caps(&caps);
    assert!(
        with_breaks >= 8,
        "expected at least 8 simbiguity-physics assumptions with breaks tests, got {with_breaks} of {total}"
    );
}
