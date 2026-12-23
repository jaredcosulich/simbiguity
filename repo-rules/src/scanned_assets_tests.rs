//! Tests for shipped CC0 scanned material license manifest integrity,
//! FIPS 180-4 SHA-256 verification, and per-asset download budget ratchets.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::scanned_assets::{
    audit_asset_budgets, audit_scanned_assets, is_scanned_container_name, is_valid_sha256_hex,
    parse_manifest, sha256_bytes, sha256_hex, ASSETS_REL_DIR, ASSET_BUDGETS_REL_DIR,
    MANIFEST_REL_PATH,
};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("repo-rules sits directly inside the repo root")
        .to_path_buf()
}

fn temp_root(tag: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "simbiguity-scanned-assets-{tag}-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join(ASSETS_REL_DIR)).expect("create assets dir");
    fs::create_dir_all(dir.join(ASSET_BUDGETS_REL_DIR)).expect("create budget dir");
    dir
}

/// Every shipped `.sbtex` container under `site/assets/materials/` has a
/// CC0-1.0 license, valid HTTPS source URL, matching SHA-256 checksum, exact
/// byte length, and passes its ratcheted byte budget under
/// `site/pkg-budget/assets/`.
#[test]
fn repo_scanned_assets_manifest_and_budgets_pass() {
    let root = repo_root();
    let audit = audit_scanned_assets(&root).expect("audit scanned assets");
    assert_eq!(
        audit.missing_metadata_or_checksum, 0,
        "assets missing license/source/checksum: {:?}",
        audit.errors
    );
    assert!(
        audit.errors.is_empty(),
        "scanned asset manifest errors: {:?}",
        audit.errors
    );
    assert_eq!(
        audit.disk_files, 34,
        "expected 24 base .sbtex + 10 hi .hi.sbtex = 34 containers"
    );
    assert_eq!(audit.manifest_files, 34);
    assert!(is_scanned_container_name("wood-floor.bc3.sbtex"));
    assert!(is_scanned_container_name("wood-floor.bc3.hi.sbtex"));
    assert!(!is_scanned_container_name("manifest.json"));

    let budget_errs = audit_asset_budgets(&root).expect("audit asset budgets");
    assert!(
        budget_errs.is_empty(),
        "scanned asset budget errors: {budget_errs:?}"
    );
}

/// FIPS 180-4 SHA-256 implementation matches published NIST test vectors and
/// `is_valid_sha256_hex` enforces 64-character lowercase hex digests.
#[test]
fn sha256_matches_fips_180_4_test_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    let raw = sha256_bytes(b"abc");
    assert_eq!(raw[0], 0xba);
    assert_eq!(raw[31], 0xad);

    assert!(is_valid_sha256_hex(
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    ));
    assert!(!is_valid_sha256_hex("BA7816BF"));
    assert!(!is_valid_sha256_hex(
        "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
    ));
    assert!(!is_valid_sha256_hex(
        "zz7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    ));
}

/// `parse_manifest`, `audit_scanned_assets`, and `audit_asset_budgets` reject
/// tampered checksums, unlisted `.sbtex` files, non-CC0 licenses, invalid URLs,
/// missing `# reason:` comments, and over-budget assets.
#[test]
fn audit_rejects_tampered_unlisted_non_cc0_and_over_budget_assets() {
    let dir = temp_root("reject");
    let asset_bytes = b"SBTX-fixture-payload";
    let digest = sha256_hex(asset_bytes);
    fs::write(dir.join(ASSETS_REL_DIR).join("demo.bc3.sbtex"), asset_bytes).expect("write demo");
    fs::write(
        dir.join(ASSETS_REL_DIR).join("unlisted.bc3.hi.sbtex"),
        b"rogue-hi",
    )
    .expect("write rogue hi");

    let bad_manifest = format!(
        r#"{{
  "version": 1,
  "materials": [
    {{
      "id": "demo",
      "sourceId": "demo_src",
      "sourceUrl": "http://insecure.example/a/demo",
      "license": "MIT",
      "licenseUrl": "https://example.com/license",
      "tileMetres": 1.0,
      "files": [
        {{
          "path": "demo.bc3.sbtex",
          "format": "bc3",
          "width": 64,
          "height": 64,
          "mips": 5,
          "bytes": 999,
          "sha256": "{}"
        }}
      ]
    }}
  ]
}}"#,
        "0".repeat(64)
    );
    fs::write(dir.join(MANIFEST_REL_PATH), &bad_manifest).expect("write manifest");

    let parsed = parse_manifest(&bad_manifest).expect("valid JSON syntax");
    assert_eq!(parsed.materials.len(), 1);
    assert!(parse_manifest("{}").is_err());

    let audit = audit_scanned_assets(&dir).expect("audit runs");
    assert!(audit.missing_metadata_or_checksum >= 3);
    assert!(audit.errors.iter().any(|e| e.contains("non-CC0")));
    assert!(audit.errors.iter().any(|e| e.contains("sourceUrl")));
    assert!(audit.errors.iter().any(|e| e.contains("SHA-256 mismatch")));
    assert!(audit.errors.iter().any(|e| e.contains("unlisted")));

    // Budget missing `# reason:` and too small fails `audit_asset_budgets`.
    fs::write(
        dir.join(ASSET_BUDGETS_REL_DIR).join("test.txt"),
        "demo.bc3.sbtex 5\n",
    )
    .expect("write bad budget");
    let budget_errs = audit_asset_budgets(&dir).expect("budget audit runs");
    assert!(budget_errs.iter().any(|e| e.contains("# reason:")));
    assert!(budget_errs.iter().any(|e| e.contains("demo.bc3.sbtex")));

    // Fix manifest and budget -> both audits go cleanly green.
    let good_manifest = format!(
        r#"{{
  "version": 1,
  "materials": [
    {{
      "id": "demo",
      "sourceId": "demo_src",
      "sourceUrl": "https://polyhaven.com/a/demo_src",
      "license": "CC0-1.0",
      "licenseUrl": "https://creativecommons.org/publicdomain/zero/1.0/",
      "tileMetres": 1.0,
      "files": [
        {{
          "path": "demo.bc3.sbtex",
          "format": "bc3",
          "width": 64,
          "height": 64,
          "mips": 5,
          "bytes": {},
          "sha256": "{digest}"
        }}
      ]
    }}
  ]
}}"#,
        asset_bytes.len()
    );
    fs::remove_file(dir.join(ASSETS_REL_DIR).join("unlisted.bc3.hi.sbtex")).expect("rm rogue hi");
    fs::write(dir.join(MANIFEST_REL_PATH), good_manifest).expect("write good manifest");
    fs::write(
        dir.join(ASSET_BUDGETS_REL_DIR).join("test.txt"),
        format!("# reason: fixture\ndemo.bc3.sbtex {}\n", asset_bytes.len()),
    )
    .expect("write good budget");

    let clean = audit_scanned_assets(&dir).expect("clean audit");
    assert_eq!(clean.missing_metadata_or_checksum, 0);
    assert!(clean.errors.is_empty());
    assert!(audit_asset_budgets(&dir).expect("clean budget").is_empty());

    let _ = fs::remove_dir_all(&dir);
}
