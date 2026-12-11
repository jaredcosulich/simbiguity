//! Emits `cfg(optimized_waves)` whenever `simbiguity-waves` is compiled with
//! compiler optimisations enabled (`opt-level` 2, 3, s, or z), including
//! default `cargo test` runs via `[profile.dev.package.simbiguity-waves]`.

/// Returns whether Cargo's `OPT_LEVEL` string represents an optimised build.
fn is_optimized_opt_level(opt_level: &str) -> bool {
    matches!(opt_level, "2" | "3" | "s" | "z")
}

fn main() {
    println!("cargo:rustc-check-cfg=cfg(optimized_waves)");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=OPT_LEVEL");

    let opt_level = std::env::var("OPT_LEVEL").unwrap_or_default();
    if is_optimized_opt_level(&opt_level) {
        println!("cargo:rustc-cfg=optimized_waves");
    }
}
