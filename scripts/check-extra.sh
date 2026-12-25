#!/bin/sh
# Static check for CodeYam Editor: runs only what no other static check or test
# partition covers (umbrella --all-features clippy/tests, workspace rustdoc, and
# the worked example). For the full human/CI suite, run scripts/check-all.sh.
set -e
# The umbrella with every engine on: its prelude, doc tests and examples.
cargo clippy -p simbiguity --all-features --all-targets -- -D warnings
cargo test -p simbiguity --all-features
# Docs for outside programs: no warnings (broken links, bad code blocks).
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features
# Every worked example builds and runs to completion.
cargo run -q -p simbiguity --all-features --example room_with_a_falling_book
sh scripts/check-examples.sh
# Photo-versus-render licence, metadata-free PNG, demo-isolation, and byte-budget audit.
cargo run -q -p xtask -- photo-pairs --check
