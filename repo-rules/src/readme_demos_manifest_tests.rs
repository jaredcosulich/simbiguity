//! Unit tests for `readme_demos_manifest` thumbnail resolution and existence checks.

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::readme_demos::{check_manifest_thumbnails, resolved_thumbnail, DemoMeta};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn scratch(label: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "repo-rules-manifest-thumbs-{label}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("site/demos")).expect("create scratch site/demos");
        dir
    }

    fn write_demo(root: &Path, slug: &str, toml: &str) {
        let dir = root.join("site/demos").join(slug);
        fs::create_dir_all(&dir).expect("create demo dir");
        fs::write(dir.join("demo.toml"), toml).expect("write demo.toml");
    }

    /// `resolved_thumbnail` falls back to `<slug>/thumb.png` when `thumbnail`
    /// is omitted and returns explicit `thumbnail` overrides verbatim.
    #[test]
    fn resolved_thumbnail_defaults_and_honors_override() {
        let default_demo = DemoMeta {
            slug: "hands".into(),
            ..Default::default()
        };
        assert_eq!(resolved_thumbnail(&default_demo), "hands/thumb.png");

        let custom_demo = DemoMeta {
            slug: "wildfire".into(),
            thumbnail: Some("wildfire/hero.webp".into()),
            ..Default::default()
        };
        assert_eq!(resolved_thumbnail(&custom_demo), "wildfire/hero.webp");

        let nested_demo = DemoMeta {
            slug: "ciphers".into(),
            thumbnail: Some("shared/ciphers-card.png".into()),
            ..Default::default()
        };
        assert_eq!(resolved_thumbnail(&nested_demo), "shared/ciphers-card.png");
    }

    /// `check_manifest_thumbnails` succeeds when every demo's default or custom
    /// thumbnail exists as a non-empty regular file under `site/demos/`.
    #[test]
    fn check_manifest_thumbnails_passes_for_default_and_custom_files() {
        let root = scratch("ok");
        write_demo(
            &root,
            "hands",
            "title = \"Hands\"\nblurb = \"Articulated fingers.\"\n",
        );
        fs::write(root.join("site/demos/hands/thumb.png"), b"\x89PNG\r\n").unwrap();

        write_demo(
            &root,
            "wildfire",
            "title = \"Wildfire\"\nblurb = \"Surface spread.\"\nthumbnail = \"wildfire/custom.png\"\n",
        );
        fs::write(root.join("site/demos/wildfire/custom.png"), b"\x89PNG\r\n").unwrap();

        assert_eq!(check_manifest_thumbnails(&root), Ok(()));
        let _ = fs::remove_dir_all(&root);
    }

    /// `check_manifest_thumbnails` fails with singular wording for one missing
    /// thumbnail and sorted plural wording naming every missing, 0-byte empty,
    /// or non-file thumbnail path, including explicit `thumbnail` overrides.
    #[test]
    fn check_manifest_thumbnails_reports_missing_empty_and_custom_paths_sorted() {
        let root = scratch("missing");
        write_demo(
            &root,
            "zeta",
            "title = \"Zeta\"\nblurb = \"Missing default.\"\n",
        );
        let one_err = check_manifest_thumbnails(&root).unwrap_err();
        assert_eq!(
            one_err,
            "manifest thumbnail missing on disk: zeta (expected site/demos/zeta/thumb.png)"
        );

        // Zero-byte file must count as missing so broken empty placeholders fail.
        write_demo(
            &root,
            "ciphers",
            "title = \"Ciphers\"\nblurb = \"Empty placeholder.\"\n",
        );
        fs::write(root.join("site/demos/ciphers/thumb.png"), b"").unwrap();

        // Explicit custom thumbnail override must be checked at its declared path.
        write_demo(
            &root,
            "alpha",
            "title = \"Alpha\"\nblurb = \"Custom override.\"\nthumbnail = \"alpha/preview.png\"\n",
        );

        // A directory at the thumbnail path is not a regular file.
        write_demo(
            &root,
            "dirthumb",
            "title = \"DirThumb\"\nblurb = \"Directory where file expected.\"\n",
        );
        fs::create_dir_all(root.join("site/demos/dirthumb/thumb.png")).unwrap();

        let multi_err = check_manifest_thumbnails(&root).unwrap_err();
        assert_eq!(
            multi_err,
            "manifest thumbnails missing on disk: \
             alpha (expected site/demos/alpha/preview.png), \
             ciphers (expected site/demos/ciphers/thumb.png), \
             dirthumb (expected site/demos/dirthumb/thumb.png), \
             zeta (expected site/demos/zeta/thumb.png)"
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// `check_manifest_thumbnails` propagates `load_demos` errors when the
    /// `site/demos` directory cannot be read.
    #[test]
    fn check_manifest_thumbnails_propagates_missing_demos_dir_error() {
        let err =
            check_manifest_thumbnails(Path::new("/nonexistent-manifest-thumbs-root")).unwrap_err();
        assert!(err.contains("reading"), "{err}");
    }
}
