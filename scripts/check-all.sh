#!/bin/sh
# Full human/CI check; the editor runs scripts/check-extra.sh plus its own checks and test partitions instead.
# Usage: sh scripts/check-all.sh [lint|rust-tests|site|browser|budgets]
set -e

BROWSER_SHARD_COUNT=4
XTASK_BROWSER_SHARD=4

BROWSER_TESTS="
3 site/integration/browser-bench.test.js
3 site/integration/clouds-parity.test.js
1 site/integration/demo-health.test.js
2 site/integration/fireflies-sky-dome.test.js
3 site/integration/flagship-scorecard.test.js
4 site/integration/gpu-sim-parity.test.js
2 site/integration/indirect-performance.test.js
3 site/integration/p0-shader-parity.test.js
3 site/integration/p1-p2-shader-parity.test.js
2 site/integration/refraction-parity.test.js
2 site/integration/shadow-parity.test.js
4 site/integration/webgpu-photo-parity.test.js
1 site/integration/webgpu-prototype.test.js
2 site/integration/webgpu-renderer-parity.test.js
1 site/integration/webgpu-restir-gi.test.js
1 site/integration/worker-offload.test.js
3 site/js/repeat-visit.test.js
"

run_lint() {
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets -- -D warnings
  # The umbrella with every engine on: clippy across all features and targets.
  cargo clippy -p simbiguity --all-features --all-targets -- -D warnings
  # Docs for outside programs: no warnings (broken links, bad code blocks).
  RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features
}

run_rust_tests() {
  cargo test --workspace
  # The umbrella with every engine on: its prelude, doc tests and examples.
  cargo test -p simbiguity --all-features
  # Every worked example builds and runs to completion.
  cargo run -q -p simbiguity --all-features --example room_with_a_falling_book
  sh scripts/check-examples.sh
  # Heavy xtask release-SIMD, walk-path, and CPU realism suites (split out of default xtask).
  sh scripts/check-xtask-perf.sh
  if [ "${SIMBIGUITY_E2E_SCAFFOLD:-0}" = "1" ]; then
    cargo test -p xtask new_engine_end_to_end_builds_and_tests -- --ignored
  fi
}

run_budgets() {
  # Serial real-time frame/step budgets (run after parallel tests so nothing competes for CPU).
  sh scripts/check-realtime-budgets.sh
  # Serial reference convergence (run after parallel tests so nothing competes for CPU).
  sh scripts/check-reference-convergence.sh
  # Photo-versus-render licence, metadata-free PNG, demo-isolation, and byte-budget audit.
  cargo run -q -p xtask -- photo-pairs --check
}

run_site_node_tests() {
  nl=$(printf '\n_')
  nl=${nl%_}
  set --
  for f in $(find site -name '*.test.js' ! -path '*/node_modules/*' | LC_ALL=C sort); do
    case "${nl}${BROWSER_TESTS}${nl}" in
      *"${nl}${f}${nl}"*|*" ${f}${nl}"*) continue ;;
    esac
    set -- "$@" "$f"
  done
  node --test "$@"
}

run_site() {
  # Build WASM bridges into site/pkg/ before Node/WASM and workspace tests read them.
  sh scripts/build-site.sh
  run_site_node_tests
}

validate_browser_shard() {
  if [ -n "${BROWSER_SHARD:-}" ]; then
    case "$BROWSER_SHARD" in
      1|2|3|4) ;;
      *)
        echo "Usage: BROWSER_SHARD must be an integer 1..${BROWSER_SHARD_COUNT} (got: $BROWSER_SHARD)" >&2
        exit 2
        ;;
    esac
  fi
}

log_browser_shard() {
  if [ -n "${BROWSER_SHARD:-}" ]; then
    log_items="$1"
    if [ "$2" = "1" ]; then
      log_items="${log_items:+$log_items }scripts/check-xtask-browser.sh"
    fi
    echo "check-all.sh: browser shard ${BROWSER_SHARD}/${BROWSER_SHARD_COUNT}: ${log_items}"
  fi
}

run_browser() {
  validate_browser_shard

  nl=$(printf '\n_')
  nl=${nl%_}
  old_ifs=$IFS
  IFS=$nl
  set --
  run_bench=0
  shard_files=""
  for entry in $BROWSER_TESTS; do
    [ -z "$entry" ] && continue
    shard=${entry%% *}
    f=${entry#* }
    if [ "$shard" = "$entry" ] || [ -z "$f" ]; then
      IFS=$old_ifs
      echo "check-all.sh: BROWSER_TESTS entry missing shard number: $entry" >&2
      exit 1
    fi
    if [ -n "${BROWSER_SHARD:-}" ] && [ "$shard" != "$BROWSER_SHARD" ]; then
      continue
    fi
    if [ ! -f "$f" ]; then
      IFS=$old_ifs
      echo "check-all.sh: missing browser test file: $f" >&2
      exit 1
    fi
    shard_files="${shard_files:+$shard_files }$f"
    case "$f" in
      site/integration/browser-bench.test.js)
        run_bench=1
        continue
        ;;
    esac
    set -- "$@" "$f"
  done
  IFS=$old_ifs

  run_xtask_browser=0
  if [ -z "${BROWSER_SHARD:-}" ] || [ "$BROWSER_SHARD" = "$XTASK_BROWSER_SHARD" ]; then
    run_xtask_browser=1
  fi

  log_browser_shard "$shard_files" "$run_xtask_browser"

  if [ "$#" -gt 0 ]; then
    node --test --test-concurrency=1 "$@"
  fi
  if [ "$run_bench" = "1" ]; then
    # Run browser timing repeatability serially after sibling suites (which invoke
    # cargo/xtask and Rust fixtures without holding the Chromium lock) complete.
    node --test site/integration/browser-bench.test.js
  fi
  if [ "$run_xtask_browser" = "1" ]; then
    sh scripts/check-xtask-browser.sh
  fi
}

case "${1:-all}" in
  all)
    run_lint
    # Build WASM bridges into site/pkg/ before workspace tests (native-vs-WASM and budget tests read them).
    sh scripts/build-site.sh
    run_rust_tests
    run_budgets
    node --test "site/**/*.test.js"
    sh scripts/check-xtask-browser.sh
    ;;
  lint)
    run_lint
    ;;
  rust-tests)
    run_rust_tests
    ;;
  site)
    run_site
    ;;
  browser)
    run_browser
    ;;
  budgets)
    run_budgets
    ;;
  *)
    echo "Usage: sh scripts/check-all.sh [lint|rust-tests|site|browser|budgets]" >&2
    exit 2
    ;;
esac
