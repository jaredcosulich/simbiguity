#!/usr/bin/env sh
set -eu

extract_bridges() {
  e_build_script="$1"
  if [ ! -f "$e_build_script" ]; then
    echo "ERROR: $e_build_script is missing" >&2
    exit 1
  fi

  e_bridges=$(sed -n 's/^[[:space:]]*bridges="\([^"]*\)"[[:space:]]*$/\1/p' "$e_build_script")
  if [ -z "$e_bridges" ]; then
    echo "ERROR: Could not find bridges list in $e_build_script" >&2
    exit 1
  fi
  printf '%s\n' "$e_bridges"
}

verify_all_bridges_budgeted() {
  v_budget_file="$1"
  v_bridges="$2"
  v_build_script="$3"
  v_has_simd=0
  if grep -q '\.simd\.wasm' "$v_build_script"; then
    v_has_simd=1
  fi
  for v_crate in $v_bridges; do
    v_stem="$(printf '%s' "$v_crate" | tr - _)"
    v_file="${v_stem}.wasm"
    v_budget=$(awk -v f="$v_file" '!/^[[:space:]]*(#|$)/ && $1 == f {print $2; exit}' "$v_budget_file")
    if [ -z "$v_budget" ]; then
      echo "ERROR: Missing budget entry for $v_file in $v_budget_file" >&2
      exit 1
    fi
    if [ "$v_has_simd" -eq 1 ]; then
      v_simd_file="${v_stem}.simd.wasm"
      v_simd_budget=$(awk -v f="$v_simd_file" '!/^[[:space:]]*(#|$)/ && $1 == f {print $2; exit}' "$v_budget_file")
      if [ -z "$v_simd_budget" ]; then
        echo "ERROR: Missing budget entry for $v_simd_file in $v_budget_file" >&2
        exit 1
      fi
    fi
  done
}

check_budget_entry() {
  c_budget_file="$1"
  c_pkg_dir="$2"
  c_line="$3"
  c_trimmed="$4"

  c_old_ifs="$IFS"
  IFS=' 	'
  set -f
  # shellcheck disable=SC2086
  set -- $c_trimmed
  set +f
  IFS="$c_old_ifs"

  if [ "$#" -ne 2 ]; then
    echo "ERROR: Malformed budget line in $c_budget_file: $c_line" >&2
    exit 1
  fi
  c_file="$1"
  c_budget="$2"

  case "$c_budget" in
    ""|*[!0-9]*)
      echo "ERROR: Non-numeric budget '$c_budget' for $c_file in $c_budget_file" >&2
      exit 1
      ;;
  esac

  if [ ! -f "$c_pkg_dir/$c_file" ]; then
    echo "ERROR: Missing WASM artifact $c_pkg_dir/$c_file" >&2
    exit 1
  fi

  c_size=$(wc -c < "$c_pkg_dir/$c_file" | tr -d '[:space:]')
  if [ "$c_size" -gt "$c_budget" ]; then
    echo "ERROR: $c_file size ($c_size) exceeds budget ($c_budget)" >&2
    exit 1
  fi
}

check_wasm_budgets() {
  w_budget_file="$1"
  w_pkg_dir="$2"
  w_checked=0

  while IFS= read -r w_line || [ -n "$w_line" ]; do
    w_trimmed=$(printf '%s' "$w_line" | sed 's/^[[:space:]]*//')
    case "$w_trimmed" in
      ""|"#"*) continue ;;
    esac

    check_budget_entry "$w_budget_file" "$w_pkg_dir" "$w_line" "$w_trimmed"
    w_checked=$((w_checked + 1))
  done < "$w_budget_file"

  if [ "$w_checked" -eq 0 ]; then
    echo "ERROR: No budget entries found in $w_budget_file" >&2
    exit 1
  fi
}

check_bench_budgets() {
  b_bench_budget="site/bench-budget.txt"
  b_bench_out="site/status/bench.json"
  if [ -f "$b_bench_budget" ]; then
    cargo run -q --release -p xtask -- bench --out "$b_bench_out"
    cargo run -q --release -p xtask -- check-bench "$b_bench_budget" "$b_bench_out"
  fi
}

check_realism_floors() {
  r_floor_file="site/realism-floor.txt"
  if [ -f "$r_floor_file" ]; then
    cargo run -q --release -p xtask -- check-realism "$r_floor_file"
  fi
}

budget_file="$1"
pkg_dir="$2"
build_script="${3:-$(dirname "$0")/build-site.sh}"

if [ ! -f "$budget_file" ]; then
  echo "ERROR: $budget_file is missing" >&2
  exit 1
fi

bridges=$(extract_bridges "$build_script")
verify_all_bridges_budgeted "$budget_file" "$bridges" "$build_script"
check_wasm_budgets "$budget_file" "$pkg_dir"
check_bench_budgets
check_realism_floors
