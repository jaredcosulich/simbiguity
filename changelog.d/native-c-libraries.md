---
section: added
---
- **Native C libraries and generated headers (`scripts/build-native.sh`, `scripts/native-smoke.sh`, `scripts/package-native.sh`, `site/docs/native-api.md`):** every `crates/simbiguity-*-wasm` bridge now builds natively as both `cdylib` and `staticlib` under the speed-optimised `[profile.native]` profile, with checked-in C99/C11 headers (`crates/simbiguity-*-wasm/include/simbiguity_<engine>.h`) generated and staleness-checked by `cargo run -p xtask -- headers` (`repo-rules/src/bridge_headers.rs`), a C smoke test (`site/examples/native-c/wind_fingerprint.c`) verifying bit-identical fingerprints against WebAssembly, per-platform release zips in `.github/workflows/release.yml`, and Godot GDExtension / Unity P/Invoke integration docs.
