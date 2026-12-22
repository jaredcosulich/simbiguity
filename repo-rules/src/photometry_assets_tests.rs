//! Repository rule tests enforcing licence and SHA-256 manifest coverage for
//! every `.ies` photometry file in the workspace.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::photometry_assets::{
    audit_photometry_assets, is_valid_spdx_license, parse_photometry_manifest,
    PHOTOMETRY_MANIFEST_REL_PATH, PHOTOMETRY_REL_DIR,
};
use crate::sha256::sha256_hex;

fn temp_root(tag: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "simbiguity-photometry-assets-{tag}-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join(PHOTOMETRY_REL_DIR)).expect("create photometry dir");
    dir
}

/// Acceptance test (`required`, 0 files): every `*.ies` file anywhere in the
/// repository is listed in `crates/simbiguity-render/photometry/manifest.json`
/// with a valid SPDX licence, origin metadata, and matching SHA-256 digest.
#[test]
fn every_ies_file_has_a_licence_entry() {
    let root = crate::repo_root();
    let audit = audit_photometry_assets(&root).expect("audit photometry assets");
    assert_eq!(
        audit.unlisted_or_unlicensed, 0,
        "unlisted or unlicensed .ies files: {:?}",
        audit.errors
    );
    assert!(
        audit.errors.is_empty(),
        "photometry manifest errors: {:?}",
        audit.errors
    );
    assert_eq!(
        audit.disk_files, 4,
        "expected 4 committed CC0 .ies sample profiles"
    );
    assert_eq!(audit.manifest_files, 4);
}

/// `is_valid_spdx_license`, `parse_photometry_manifest`, and
/// `audit_photometry_assets` reject unlisted `.ies` files, invalid or
/// placeholder SPDX licences, missing generator metadata on derived files,
/// tampered SHA-256 digests, and duplicate entries, while passing a clean
/// manifest.
#[test]
fn photometry_audit_rejects_unlisted_unlicensed_and_tampered_files() {
    assert!(is_valid_spdx_license("CC0-1.0"));
    assert!(is_valid_spdx_license("MIT OR Apache-2.0"));
    assert!(!is_valid_spdx_license(""));
    assert!(!is_valid_spdx_license("UNKNOWN"));
    assert!(!is_valid_spdx_license("UNLICENSED"));
    assert!(!is_valid_spdx_license("bad/license"));

    assert!(parse_photometry_manifest("{}").is_err());
    assert!(parse_photometry_manifest(r#"{"version": 0, "files": []}"#).is_err());

    let dir = temp_root("reject");
    let ies_bytes = b"IESNA:LM-63-2002\n[_LICENSE] CC0-1.0\nTILT=NONE\n";
    let digest = sha256_hex(ies_bytes);
    fs::write(dir.join(PHOTOMETRY_REL_DIR).join("sample.ies"), ies_bytes).expect("write sample");
    fs::write(dir.join("rogue.ies"), b"unlisted").expect("write rogue");

    let bad_manifest = format!(
        r#"{{
  "version": 1,
  "files": [
    {{
      "path": "sample.ies",
      "license": "UNKNOWN",
      "origin": "derived",
      "generator": "",
      "sha256": "{}"
    }},
    {{
      "path": "sample.ies",
      "license": "CC0-1.0",
      "origin": "derived",
      "generator": "crates/simbiguity-render/src/luminaire.rs",
      "sha256": "{digest}"
    }}
  ]
}}"#,
        "0".repeat(64)
    );
    fs::write(dir.join(PHOTOMETRY_MANIFEST_REL_PATH), &bad_manifest).expect("write bad manifest");

    let bad = audit_photometry_assets(&dir).expect("audit bad");
    assert!(bad.unlisted_or_unlicensed >= 2);
    assert!(bad.errors.iter().any(|e| e.contains("invalid SPDX")));
    assert!(bad.errors.iter().any(|e| e.contains("generator")));
    assert!(bad.errors.iter().any(|e| e.contains("SHA-256 mismatch")));
    assert!(bad.errors.iter().any(|e| e.contains("duplicate")));
    assert!(bad.errors.iter().any(|e| e.contains("unlisted")));

    fs::remove_file(dir.join("rogue.ies")).expect("remove rogue");
    let good_manifest = format!(
        r#"{{
  "version": 1,
  "files": [
    {{
      "path": "sample.ies",
      "license": "CC0-1.0",
      "origin": "derived",
      "generator": "crates/simbiguity-render/src/luminaire.rs",
      "sha256": "{digest}"
    }}
  ]
}}"#
    );
    fs::write(dir.join(PHOTOMETRY_MANIFEST_REL_PATH), good_manifest).expect("write good manifest");

    let good = audit_photometry_assets(&dir).expect("audit good");
    assert_eq!(good.unlisted_or_unlicensed, 0);
    assert!(good.errors.is_empty());
    assert_eq!(good.disk_files, 1);
    assert_eq!(good.manifest_files, 1);

    let _ = fs::remove_dir_all(&dir);
}
