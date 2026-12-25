//! `cargo xtask new-engine <name> [--title "<Title>"] [--blurb "<one line>"] [--dry-run]`
//!
//! Creates a complete new simbiguity engine crate, its `-wasm` browser bridge,
//! JS wrapper/tests, starter demo page, per-entry registry files, sorted
//! central-list edits, and regenerated derived artifacts in one command.

use std::fs;
use std::path::Path;

use repo_rules::{
    bridge_exports, bridge_headers, demo_preloads, public_api, publish as publish_rules,
};

pub use crate::new_engine_plan::{apply, format_dry_run, plan, PlannedEdit};
use crate::{new_engine_edits, release};

const RESERVED_NAMES: &[&str] = &["core", "math", "render", "view", "wasm", "anim", "plot"];
const DEFAULT_BLURB: &str =
    "seeded 1D drift-plus-jitter particle starter model ready to replace with domain physics";

/// Parsed specification for `cargo xtask new-engine`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineSpec {
    /// Short lowercase engine identifier (`^[a-z][a-z0-9]{1,23}$`).
    pub name: String,
    /// Human-readable title shown in docs, README and demo page.
    pub title: String,
    /// One-line description used in manifests, umbrella docs and demo metadata.
    pub blurb: String,
    /// When `true`, print the full plan without modifying any files on disk.
    pub dry_run: bool,
}

/// Parses CLI arguments for `new-engine <name> [--title "<Title>"] [--blurb "<one line>"] [--dry-run]`.
pub fn parse_args(args: &[String]) -> Result<EngineSpec, String> {
    let mut name: Option<String> = None;
    let mut title: Option<String> = None;
    let mut blurb: Option<String> = None;
    let mut dry_run = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--title" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "--title requires a value".to_string())?;
                if val.trim().is_empty() {
                    return Err("--title must not be empty".to_string());
                }
                title = Some(val.clone());
            }
            "--blurb" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "--blurb requires a value".to_string())?;
                if val.trim().is_empty() {
                    return Err("--blurb must not be empty".to_string());
                }
                blurb = Some(val.clone());
            }
            "--dry-run" => dry_run = true,
            flag if flag.starts_with("--") => {
                return Err(format!(
                    "unknown argument `{flag}` (usage: new-engine <name> [--title \"<Title>\"] [--blurb \"<one line>\"] [--dry-run])"
                ));
            }
            pos => {
                if name.is_some() {
                    return Err(format!("unexpected extra positional argument `{pos}`"));
                }
                name = Some(pos.to_string());
            }
        }
        i += 1;
    }

    let name = name.ok_or_else(|| {
        "usage: new-engine <name> [--title \"<Title>\"] [--blurb \"<one line>\"] [--dry-run]"
            .to_string()
    })?;
    let title = title.unwrap_or_else(|| new_engine_edits::pascal_case(&name));
    let blurb = blurb.unwrap_or_else(|| DEFAULT_BLURB.to_string());

    Ok(EngineSpec {
        name,
        title,
        blurb,
        dry_run,
    })
}

/// Validates `<name>` syntax (`^[a-z][a-z0-9]{1,23}$`) and reserved layer words
/// without inspecting the filesystem.
pub(crate) fn validate_name_syntax(name: &str) -> Result<(), String> {
    if name.len() < 2 || name.len() > 24 {
        return Err(format!(
            "invalid engine name `{name}`: length must be 2..=24 characters matching ^[a-z][a-z0-9]{{1,23}}$"
        ));
    }
    let bytes = name.as_bytes();
    if !bytes[0].is_ascii_lowercase() {
        return Err(format!(
            "invalid engine name `{name}`: must start with a lowercase ASCII letter (^[a-z][a-z0-9]{{1,23}}$)"
        ));
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    {
        return Err(format!(
            "invalid engine name `{name}`: only lowercase ASCII letters and digits are allowed (no hyphens or underscores)"
        ));
    }
    if RESERVED_NAMES.contains(&name) {
        return Err(format!(
            "invalid engine name `{name}`: `{name}` is a reserved simbiguity layer name"
        ));
    }
    Ok(())
}

/// Validates `<name>` against `^[a-z][a-z0-9]{1,23}$`, reserved layer words,
/// and existing workspace crates under `root/crates/`.
pub fn validate_name(root: &Path, name: &str) -> Result<(), String> {
    validate_name_syntax(name)?;
    let engine_dir = root.join(format!("crates/simbiguity-{name}"));
    if engine_dir.exists() {
        return Err(format!(
            "already exists: crates/simbiguity-{name} (choose a new engine name)"
        ));
    }
    let bridge_dir = root.join(format!("crates/simbiguity-{name}-wasm"));
    if bridge_dir.exists() {
        return Err(format!(
            "already exists: crates/simbiguity-{name}-wasm (choose a new engine name)"
        ));
    }
    Ok(())
}

/// Checks every target path and central registry entry before touching disk,
/// returning every conflict found rather than stopping at the first.
pub fn preflight(root: &Path, name: &str) -> Result<(), String> {
    let root_manifest = fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|e| format!("reading Cargo.toml: {e}"))?;
    if !root_manifest.contains("\"crates/*\"") {
        return Err(
            "root Cargo.toml must keep `members = [\"crates/*\", ...]` glob for automatic workspace membership"
                .to_string(),
        );
    }

    let mut conflicts = Vec::new();
    let candidate_paths = [
        format!("crates/simbiguity-{name}"),
        format!("crates/simbiguity-{name}-wasm"),
        format!("site/demos/{name}"),
        format!("site/js/engines/{name}.js"),
        format!("site/js/engines/{name}.test.js"),
        format!("site/js/engines/{name}.exports.js"),
        format!("site/integration/{name}-wasm.test.js"),
        format!("site/pkg-budget/simbiguity_{name}_wasm.txt"),
        format!("changelog.d/{name}.md"),
        format!("api/simbiguity-{name}.txt"),
        format!("api/simbiguity-{name}-wasm.txt"),
    ];
    for rel in candidate_paths {
        if root.join(&rel).exists() {
            conflicts.push(rel);
        }
    }

    if let Ok(layers_src) = fs::read_to_string(root.join("repo-rules/src/layers.rs")) {
        if layers_src.contains(&format!("\"simbiguity-{name}\"")) {
            conflicts.push(format!("LAYER_TABLE entry simbiguity-{name}"));
        }
    }
    if let Ok(umbrella_toml) = fs::read_to_string(root.join("crates/simbiguity/Cargo.toml")) {
        let feat_prefix = format!("{name} = ");
        if umbrella_toml
            .lines()
            .any(|l| l.trim_start().starts_with(&feat_prefix))
            || umbrella_toml.contains(&format!("simbiguity-{name} = "))
        {
            conflicts.push(format!("crates/simbiguity/Cargo.toml feature `{name}`"));
        }
    }
    if let Ok(api_md) = fs::read_to_string(root.join("site/docs/browser-api.md")) {
        let heading = format!("### {name}:");
        if api_md.lines().any(|l| l.starts_with(&heading)) {
            conflicts.push(format!("site/docs/browser-api.md section `{heading}`"));
        }
    }

    if !conflicts.is_empty() {
        return Err(format!("already exists: {}", conflicts.join(", ")));
    }
    Ok(())
}

/// Executes `cargo xtask new-engine <name> ...` against `root`.
pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let spec = parse_args(args)?;
    let edits = plan(root, &spec)?;

    if spec.dry_run {
        print!("{}", format_dry_run(&edits));
        return Ok(());
    }

    apply(root, &edits)?;

    // Regenerate derived files in-process in dependency order.
    bridge_exports::write_all(root)?;
    bridge_headers::write_all(root)?;
    demo_preloads::write_all(root)?;
    public_api::write_all(root)?;
    publish_rules::write_crate_readmes(root).map_err(|e| e.to_string())?;
    release::readme(root)?;
    release::changelog(root)?;
    release::manifest(root)?;

    print_scaffold_summary(&spec.name, &edits);
    Ok(())
}

fn print_scaffold_summary(name: &str, edits: &[PlannedEdit]) {
    println!("Scaffolded simbiguity-{name}:");
    for edit in edits {
        let code = if edit.before.is_none() { "A" } else { "M" };
        println!(" {code} {}", edit.path.display());
    }
    for generated in [
        format!("site/js/engines/{name}.exports.js"),
        format!("crates/simbiguity-{name}-wasm/include/simbiguity_{name}.h"),
        format!("crates/simbiguity-{name}/README.md"),
        format!("api/simbiguity-{name}.txt"),
        format!("api/simbiguity-{name}-wasm.txt"),
        "api/simbiguity.txt".to_string(),
        "README.md".to_string(),
        "CHANGELOG.md".to_string(),
        "site/demos/manifest.json".to_string(),
    ] {
        println!(" G {generated}");
    }
    println!("\nNext steps:");
    println!(
        "  1. cargo check -p simbiguity-{name} -p simbiguity-{name}-wasm  # updates Cargo.lock"
    );
    println!("  2. sh scripts/build-site.sh");
    println!(
        "  3. Tighten starter budget in site/pkg-budget/simbiguity_{name}_wasm.txt after the first build"
    );
    println!("  4. Capture site/demos/{name}/thumb.png");
    println!(
        "  5. Replace the starter particle in crates/simbiguity-{name}/src/lib.rs with your domain physics"
    );
}
