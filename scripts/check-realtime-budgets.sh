#!/bin/sh
# Run every #[ignore = "realtime_budget"] test serially so nothing competes for CPU.
# Crate list is discovered dynamically by repo-rules/src/timing_budget.rs.
set -eu
pkgs=$(cargo run -q -p repo-rules --bin realtime-budget-crates)
if [ -z "$pkgs" ]; then
  exit 0
fi
# shellcheck disable=SC2086
exec cargo test --no-fail-fast $pkgs -- --ignored --test-threads=1 "$@"
