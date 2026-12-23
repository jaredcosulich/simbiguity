//! Deploy-time content-hash manifest generator (`cargo run -p xtask -- site-manifest`).
//!
//! Walks `site/`, skips non-shipped files (`status/`, `integration/`,
//! `isolated-components/`, `pkg-budget/`, `*.test.js`, budget text files, and
//! the manifest itself), hashes every shipped file with
//! `repo_rules::sha256::sha256_hex`, and writes deterministic, sorted JSON to
//! `site/sw-manifest.json` (or `--out <path>`).

use std::fs;
use std::path::{Path, PathBuf};

use repo_rules::sha256::sha256_hex;

/// Manifest schema version read by `site/sw.js` and `site/js/sw-core.js`.
pub const MANIFEST_SCHEMA: u32 = 1;

/// Top-level directories beneath `site/` that are never cached or listed in `sw-manifest.json`.
const EXCLUDED_DIRS: &[&str] = &["status", "integration", "isolated-components", "pkg-budget"];

/// Top-level files beneath `site/` that are never cached or listed in `sw-manifest.json`.
const EXCLUDED_ROOT_FILES: &[&str] = &[
    "bench-budget.txt",
    "realism-floor.txt",
    "pkg-baseline.txt",
    "sw-manifest.json",
];

/// One hashed file entry in `sw-manifest.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestEntry {
    /// Relative POSIX path under `site/` (e.g. `"demos/dunes/index.html"`).
    pub path: String,
    /// First 16 lowercase hex digits of the file's SHA-256 digest.
    pub hash16: String,
    /// Exact byte length of the file.
    pub bytes: u64,
}

/// Complete deploy-time service-worker content manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteManifest {
    /// Schema revision (`MANIFEST_SCHEMA`).
    pub schema: u32,
    /// First 16 lowercase hex digits of the SHA-256 over the sorted file table.
    pub version: String,
    /// Sorted list of all shipped files under `site/`.
    pub files: Vec<ManifestEntry>,
}

/// Returns `true` when `rel_path` (POSIX `/`-separated path relative to `site/`)
/// should be excluded from the service-worker manifest.
pub fn is_excluded_rel_path(rel_path: &str) -> bool {
    let trimmed = rel_path.trim_start_matches('/');
    if trimmed.is_empty() {
        return true;
    }
    let first_segment = trimmed.split('/').next().unwrap_or("");
    if EXCLUDED_DIRS.contains(&first_segment) {
        return true;
    }
    if EXCLUDED_ROOT_FILES.contains(&trimmed) {
        return true;
    }
    if trimmed.ends_with(".test.js") {
        return true;
    }
    // Skip hidden/OS metadata files (e.g. `.DS_Store`, `.gitkeep`).
    trimmed
        .split('/')
        .any(|seg| seg.is_empty() || seg.starts_with('.'))
}

fn collect_files(
    root: &Path,
    dir: &Path,
    excluded_abs: Option<&Path>,
    out: &mut Vec<ManifestEntry>,
) -> Result<(), String> {
    let entries =
        fs::read_dir(dir).map_err(|e| format!("reading directory {}: {e}", dir.display()))?;
    let mut children: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("reading entry in {}: {e}", dir.display()))?;
        children.push(entry.path());
    }
    children.sort();

    for path in children {
        if let Some(ex) = excluded_abs {
            if path == ex {
                continue;
            }
        }
        let rel = path
            .strip_prefix(root)
            .map_err(|e| format!("relativizing {}: {e}", path.display()))?;
        let rel_posix = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        if is_excluded_rel_path(&rel_posix) {
            continue;
        }
        let meta =
            fs::symlink_metadata(&path).map_err(|e| format!("stat {}: {e}", path.display()))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_files(root, &path, excluded_abs, out)?;
        } else if meta.is_file() {
            let bytes = fs::read(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
            let full_hex = sha256_hex(&bytes);
            out.push(ManifestEntry {
                path: rel_posix,
                hash16: full_hex[..16].to_string(),
                bytes: bytes.len() as u64,
            });
        }
    }
    Ok(())
}

/// Computes the deterministic version id (first 16 hex digits of SHA-256 over the
/// sorted file list).
pub fn compute_manifest_version(entries: &[ManifestEntry]) -> String {
    let mut canonical = String::new();
    for e in entries {
        canonical.push_str(&e.path);
        canonical.push('\t');
        canonical.push_str(&e.hash16);
        canonical.push('\t');
        canonical.push_str(&e.bytes.to_string());
        canonical.push('\n');
    }
    sha256_hex(canonical.as_bytes())[..16].to_string()
}

/// Scans `site_dir` and produces a deterministic, sorted [`SiteManifest`].
pub fn build_site_manifest(
    site_dir: &Path,
    exclude_out: Option<&Path>,
) -> Result<SiteManifest, String> {
    if !site_dir.is_dir() {
        return Err(format!("site directory not found: {}", site_dir.display()));
    }
    let canon_root = fs::canonicalize(site_dir)
        .map_err(|e| format!("canonicalizing {}: {e}", site_dir.display()))?;
    let canon_out = exclude_out.and_then(|p| {
        p.parent()
            .and_then(|parent| fs::canonicalize(parent).ok())
            .and_then(|parent| p.file_name().map(|name| parent.join(name)))
    });

    let mut files = Vec::new();
    collect_files(&canon_root, &canon_root, canon_out.as_deref(), &mut files)?;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let version = compute_manifest_version(&files);
    Ok(SiteManifest {
        schema: MANIFEST_SCHEMA,
        version,
        files,
    })
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Renders `manifest` as deterministic, sorted JSON.
pub fn render_manifest_json(manifest: &SiteManifest) -> String {
    let mut out = String::with_capacity(manifest.files.len() * 64 + 128);
    out.push_str("{\n");
    out.push_str(&format!("  \"schema\": {},\n", manifest.schema));
    out.push_str(&format!(
        "  \"version\": {},\n",
        json_escape(&manifest.version)
    ));
    out.push_str("  \"files\": {\n");
    for (idx, entry) in manifest.files.iter().enumerate() {
        let comma = if idx + 1 < manifest.files.len() {
            ","
        } else {
            ""
        };
        out.push_str(&format!(
            "    {}: [{}, {}]{comma}\n",
            json_escape(&entry.path),
            json_escape(&entry.hash16),
            entry.bytes
        ));
    }
    out.push_str("  }\n");
    out.push_str("}\n");
    out
}

/// Builds the manifest for `site_dir` and writes it to `out_path`.
pub fn write_site_manifest(site_dir: &Path, out_path: &Path) -> Result<SiteManifest, String> {
    let manifest = build_site_manifest(site_dir, Some(out_path))?;
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("creating {}: {e}", parent.display()))?;
        }
    }
    let json = render_manifest_json(&manifest);
    fs::write(out_path, json).map_err(|e| format!("writing {}: {e}", out_path.display()))?;
    Ok(manifest)
}

/// CLI entry point for `cargo run -p xtask -- site-manifest [--site-dir <dir>] [--out <path>]`.
pub fn run(repo_root: &Path, args: &[String]) -> Result<(), String> {
    let mut site_dir = repo_root.join("site");
    let mut out_path: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--site-dir" => {
                let val = args.get(i + 1).ok_or("--site-dir requires a path")?;
                site_dir = PathBuf::from(val);
                i += 2;
            }
            "--out" => {
                let val = args.get(i + 1).ok_or("--out requires a path")?;
                out_path = Some(PathBuf::from(val));
                i += 2;
            }
            other => {
                return Err(format!(
                    "unknown argument `{other}` (usage: site-manifest [--site-dir <dir>] [--out <path>])"
                ));
            }
        }
    }

    let dest = out_path.unwrap_or_else(|| site_dir.join("sw-manifest.json"));
    let manifest = write_site_manifest(&site_dir, &dest)?;
    eprintln!(
        "site-manifest: {} file(s), version {} → {}",
        manifest.files.len(),
        manifest.version,
        dest.display()
    );
    Ok(())
}

#[cfg(test)]
#[path = "site_manifest_tests.rs"]
mod tests;
