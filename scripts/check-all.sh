#!/bin/sh
# Full human/CI check; the editor runs scripts/check-extra.sh plus its own checks and test partitions instead.
set -e
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
# Build WASM bridges into site/pkg/ before workspace tests (native-vs-WASM and budget tests read them).
sh scripts/build-site.sh
cargo test --workspace
# Serial real-time frame/step budgets (run after parallel tests so nothing competes for CPU).
sh scripts/check-realtime-budgets.sh
# Serial reference convergence (run after parallel tests so nothing competes for CPU).
sh scripts/check-reference-convergence.sh
# The umbrella with every engine on: its prelude, doc tests and examples.
cargo clippy -p simbiguity --all-features --all-targets -- -D warnings
cargo test -p simbiguity --all-features
# Docs for outside programs: no warnings (broken links, bad code blocks).
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features
# Every worked example builds and runs to completion.
cargo run -q -p simbiguity --all-features --example room_with_a_falling_book
node --test "site/**/*.test.js"
if [ "${SIMBIGUITY_E2E_SCAFFOLD:-0}" = "1" ]; then
  cargo test -p xtask new_engine_end_to_end_builds_and_tests -- --ignored
fi
