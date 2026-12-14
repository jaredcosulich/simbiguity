//! Prints the Cargo package flags (`-p <crate> ...`) for every workspace crate
//! that contains at least one `#[ignore = "realtime_budget"]` test, discovered
//! dynamically via [`repo_rules::timing_budget::scan_workspace_timing_tests`].
//!
//! Pass `--names` to print one package name per line instead of `-p` flags.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use repo_rules::realtime_budget_gate::{format_crate_output, realtime_budget_crates};

fn workspace_root() -> PathBuf {
    let manifest_parent = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf);
    if let Some(root) = manifest_parent {
        if root.join("Cargo.toml").is_file() && root.join("crates").is_dir() {
            return root;
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn parse_cli_args(args: &[String]) -> Result<bool, &'static str> {
    match args {
        [] => Ok(false),
        [flag] if flag == "--names" => Ok(true),
        _ => Err("usage: realtime-budget-crates [--names]"),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let names_only = match parse_cli_args(&args) {
        Ok(flag) => flag,
        Err(usage) => {
            eprintln!("{usage}");
            return ExitCode::FAILURE;
        }
    };

    let root = workspace_root();
    match realtime_budget_crates(&root) {
        Ok(crates) => {
            let output = format_crate_output(&crates, names_only);
            if !output.is_empty() {
                println!("{output}");
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("realtime-budget-crates: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `parse_cli_args` accepts no args (flag mode) or `--names` (plain lines),
    /// and rejects unknown or extra arguments with a usage error.
    #[test]
    fn parse_cli_args_handles_default_names_and_errors() {
        assert_eq!(parse_cli_args(&[]), Ok(false));
        assert_eq!(parse_cli_args(&["--names".to_string()]), Ok(true));
        assert!(parse_cli_args(&["--bogus".to_string()]).is_err());
        assert!(parse_cli_args(&["--names".to_string(), "extra".to_string()]).is_err());
    }

    /// `workspace_root` resolves to the repository root holding both
    /// `Cargo.toml` and `crates/`.
    #[test]
    fn workspace_root_finds_repository_root() {
        let root = workspace_root();
        assert!(root.join("Cargo.toml").is_file());
        assert!(root.join("crates").is_dir());
    }
}
