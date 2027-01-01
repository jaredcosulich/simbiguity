#!/bin/sh
# Run every #[ignore = "realtime_budget"] and #[ignore = "same_run_ratio"] test
# serially so nothing competes for CPU.
# Crate list is discovered dynamically by repo-rules/src/timing_budget.rs.
set -eu
pkgs=$(cargo run -q -p repo-rules --bin realtime-budget-crates)
if [ -z "$pkgs" ]; then
  exit 0
fi
# Skip non-timing ignored tests that live in discovered crates (known-failing
# oscillator tolerance check, manual CC0 .ies generator, slow 128x128 cavity
# validation check tagged `validation_slow`, and slow 576x384 Kármán cylinder
# wake validation checks tagged `validation`).
# shellcheck disable=SC2086
exec cargo test --no-fail-fast $pkgs -- --ignored --test-threads=1 --skip free_decay_envelope_after_10s --skip regenerate_cc0_ies_files --skip lid_driven_cavity_128_refinement --skip cylinder_wake_ "$@"
