#!/bin/sh
# Full human/CI check; the editor runs scripts/check-extra.sh plus its own checks and test partitions instead.
# Usage: sh scripts/check-all.sh [lint|rust-tests|site|browser|budgets]
set -e

BROWSER_TESTS="
site/integration/browser-bench.test.js
site/integration/clouds-parity.test.js
site/integration/demo-health.test.js
site/integration/flagship-scorecard.test.js
site/integration/gpu-sim-parity.test.js
site/integration/indirect-performance.test.js
site/integration/p0-shader-parity.test.js
site/integration/p1-p2-shader-parity.test.js
site/integration/shadow-parity.test.js
site/integration/webgpu-photo-parity.test.js
site/integration/webgpu-prototype.test.js
site/integration/webgpu-renderer-parity.test.js
site/integration/webgpu-restir-gi.test.js
site/integration/worker-offload.test.js
site/js/repeat-visit.test.js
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
      *"${nl}${f}${nl}"*) continue ;;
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

run_browser() {
  set --
  for f in $BROWSER_TESTS; do
    if [ ! -f "$f" ]; then
      echo "check-all.sh: missing browser test file: $f" >&2
      exit 1
    fi
    case "$f" in
      site/integration/browser-bench.test.js) continue ;;
    esac
    set -- "$@" "$f"
  done
  node --test --test-concurrency=1 "$@"
  # Run browser timing repeatability serially after sibling suites (which invoke
  # cargo/xtask and Rust fixtures without holding the Chromium lock) complete.
  node --test site/integration/browser-bench.test.js
  sh scripts/check-xtask-browser.sh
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
