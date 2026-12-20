//! Shared repository path lookup for `xtask` subcommands and tests.

use std::path::{Path, PathBuf};

/// Returns the workspace root directory (one level above `xtask/`).
pub(crate) fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in the repo root")
        .to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::repo_root;

    /// `repo_root` resolves to the workspace root containing the workspace
    /// `Cargo.toml` and `xtask/Cargo.toml`.
    #[test]
    fn repo_root_points_to_workspace_root() {
        let root = repo_root();
        assert!(root.join("Cargo.toml").is_file());
        assert!(root.join("xtask/Cargo.toml").is_file());
        assert!(root.join("crates").is_dir());
    }
}
