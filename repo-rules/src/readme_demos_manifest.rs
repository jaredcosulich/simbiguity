//! Deterministic `site/demos/manifest.json` generation and staleness checking
//! from `site/demos/<slug>/demo.toml`.

use std::fs;
use std::path::{Path, PathBuf};

use crate::readme_demos::{load_demos, DemoMeta};

/// Render all demos into the deterministic `site/demos/manifest.json` array.
///
/// Sorted by `(manifest_order.or(order).unwrap_or(u32::MAX), slug)`. Every
/// demo is included regardless of its `readme` flag; omitted gallery fields
/// fall back to `title`, `blurb`, `[]`, and `<slug>/thumb.png`.
pub fn render_manifest_json(demos: &[DemoMeta]) -> String {
    let ordered = sort_demos_for_manifest(demos);
    if ordered.is_empty() {
        return "[]\n".to_string();
    }

    let mut out = String::from("[\n");
    for (i, demo) in ordered.iter().enumerate() {
        push_manifest_entry(&mut out, demo);
        if i + 1 < ordered.len() {
            out.push_str(",\n");
        } else {
            out.push('\n');
        }
    }
    out.push_str("]\n");
    out
}

/// Regenerate `site/demos/manifest.json` from `site/demos/*/demo.toml`.
/// Returns `Ok(true)` if `manifest.json` was updated, `Ok(false)` if already current.
pub fn write_manifest(root: &Path) -> Result<bool, String> {
    let (path, want) = load_and_render_manifest(root)?;
    let have = fs::read_to_string(&path).ok();
    if have.as_deref() == Some(want.as_str()) {
        return Ok(false);
    }
    fs::write(&path, &want).map_err(|e| format!("writing {}: {e}", path.display()))?;
    Ok(true)
}

/// Return the thumbnail path relative to `site/demos/` for a demo, applying the
/// default `<slug>/thumb.png` when `thumbnail` is omitted from `demo.toml`.
pub fn resolved_thumbnail(demo: &DemoMeta) -> String {
    demo.thumbnail
        .clone()
        .unwrap_or_else(|| format!("{}/thumb.png", demo.slug))
}

/// Verify that every demo returned by [`load_demos`] has its resolved thumbnail
/// file present (and non-empty) on disk under `site/demos/`, naming each missing
/// slug and expected path deterministically.
pub fn check_manifest_thumbnails(root: &Path) -> Result<(), String> {
    let demos = load_demos(root)?;
    let demos_dir = root.join("site/demos");
    let mut missing: Vec<String> = demos
        .iter()
        .filter_map(|demo| {
            let rel = resolved_thumbnail(demo);
            let exists_non_empty = fs::metadata(demos_dir.join(&rel))
                .map(|m| m.is_file() && m.len() > 0)
                .unwrap_or(false);
            if exists_non_empty {
                None
            } else {
                Some(format!("{} (expected site/demos/{})", demo.slug, rel))
            }
        })
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    missing.sort();
    Err(format!(
        "manifest thumbnail{} missing on disk: {}",
        if missing.len() == 1 { "" } else { "s" },
        missing.join(", ")
    ))
}

/// Verify `site/demos/manifest.json` matches `site/demos/*/demo.toml`,
/// failing with the regeneration command if missing or stale.
pub fn check_manifest(root: &Path) -> Result<(), String> {
    let (path, want) = load_and_render_manifest(root)?;
    let have = fs::read_to_string(&path).map_err(|e| {
        format!("reading site/demos/manifest.json: {e}; run `cargo run -p xtask -- manifest`")
    })?;
    if have == want {
        return Ok(());
    }
    let diff = crate::public_api::first_difference(&want, &have);
    Err(format!(
        "site/demos/manifest.json is out of date ({diff}); run `cargo run -p xtask -- manifest`"
    ))
}

fn load_and_render_manifest(root: &Path) -> Result<(PathBuf, String), String> {
    let demos = load_demos(root)?;
    let path = root.join("site/demos/manifest.json");
    let want = render_manifest_json(&demos);
    Ok((path, want))
}

fn sort_demos_for_manifest(demos: &[DemoMeta]) -> Vec<&DemoMeta> {
    let mut ordered: Vec<&DemoMeta> = demos.iter().collect();
    ordered.sort_by(|a, b| {
        a.manifest_order
            .or(a.order)
            .unwrap_or(u32::MAX)
            .cmp(&b.manifest_order.or(b.order).unwrap_or(u32::MAX))
            .then_with(|| a.slug.cmp(&b.slug))
    });
    ordered
}

fn push_manifest_entry(out: &mut String, demo: &DemoMeta) {
    let title = demo.manifest_title.as_deref().unwrap_or(&demo.title);
    let description = demo.description.as_deref().unwrap_or(&demo.blurb);
    let thumbnail = resolved_thumbnail(demo);

    out.push_str("  {\n    \"slug\": ");
    push_json_string(out, &demo.slug);
    out.push_str(",\n    \"title\": ");
    push_json_string(out, title);
    out.push_str(",\n    \"description\": ");
    push_json_string(out, description);
    out.push_str(",\n    \"capabilities\": ");
    push_json_string_array(out, &demo.capabilities);
    out.push_str(",\n    \"thumbnail\": ");
    push_json_string(out, &thumbnail);
    if let Some(interaction) = demo.interaction.as_deref() {
        out.push_str(",\n    \"interaction\": ");
        push_json_string(out, interaction);
    }
    out.push_str("\n  }");
}

fn push_json_string_array(out: &mut String, items: &[String]) {
    if items.is_empty() {
        out.push_str("[]");
        return;
    }
    out.push_str("[\n");
    for (j, item) in items.iter().enumerate() {
        out.push_str("      ");
        push_json_string(out, item);
        if j + 1 < items.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("    ]");
}

fn push_json_string(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}
