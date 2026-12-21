#!/bin/sh
# Build and run every worked example under crates/*/examples/*.rs.
set -eu

found_falling_book=0
for ex in crates/*/examples/*.rs; do
  [ -f "$ex" ] || continue
  if [ "$ex" = "crates/simbiguity/examples/room_with_a_falling_book.rs" ]; then
    found_falling_book=1
  fi
done
if [ "$found_falling_book" -ne 1 ]; then
  echo "check-examples.sh: expected crates/simbiguity/examples/room_with_a_falling_book.rs" >&2
  exit 1
fi

# Compile every workspace example in one parallel Cargo invocation first.
cargo build --workspace --examples

for ex in crates/*/examples/*.rs; do
  [ -f "$ex" ] || continue
  crate_dir=${ex%/examples/*}
  krate=${crate_dir#crates/}
  name=$(basename "$ex" .rs)
  cargo run -q -p "$krate" --example "$name" >/dev/null
done
