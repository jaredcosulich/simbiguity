#!/usr/bin/env sh
set -eu

# shellcheck source=scripts/check-budget-allowances.sh
. "$(dirname "$0")/check-budget-allowances.sh"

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
  case "$e_bridges" in
    *crates/\*-wasm*)
      e_root="$(cd "$(dirname "$e_build_script")/.." && pwd)"
      e_found=""
      for e_manifest in "$e_root"/crates/*-wasm/Cargo.toml; do
        if [ -f "$e_manifest" ]; then
          e_found="$e_found $(basename "$(dirname "$e_manifest")")"
        fi
      done
      e_found="${e_found# }"
      if [ -z "$e_found" ]; then
        echo "ERROR: No bridge crates found under $e_root/crates" >&2
        exit 1
      fi
      printf '%s\n' "$e_found"
      ;;
    *)
      printf '%s\n' "$e_bridges"
      ;;
  esac
}

verify_all_bridges_budgeted() {
  v_budget_file="$1"
  v_bridges="$2"
  v_build_script="$3"
  v_has_simd=0
  if grep -q '\.simd\.wasm' "$v_build_script"; then
    v_has_simd=1
  fi
  awk -v bridges="$v_bridges" -v has_simd="$v_has_simd" -v budget_file="$v_budget_file" '
    !/^[[:space:]]*(#|$)/ && NF >= 2 { seen[$1] = 1 }
    END {
      n = split(bridges, arr, /[[:space:]]+/)
      for (i = 1; i <= n; i++) {
        if (arr[i] == "") continue
        stem = arr[i]
        gsub(/-/, "_", stem)
        f = stem ".wasm"
        if (!(f in seen)) {
          printf "ERROR: Missing budget entry for %s in %s\n", f, budget_file > "/dev/stderr"
          exit 1
        }
        if (has_simd == 1) {
          sf = stem ".simd.wasm"
          if (!(sf in seen)) {
            printf "ERROR: Missing budget entry for %s in %s\n", sf, budget_file > "/dev/stderr"
            exit 1
          }
        }
      }
    }
  ' "$v_budget_file"
}

check_budget_entry() {
  c_budget_file="$1"
  c_pkg_dir="$2"
  c_line="$3"
  c_trimmed="$4"
  c_allowance_meta="${5:-}"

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
    c_allowances=$(allowance_files_for "$c_allowance_meta" "$c_file")
    if [ -n "$c_allowances" ]; then
      echo "ERROR: $c_file size ($c_size) exceeds budget ($c_budget; counted allowances: $c_allowances)" >&2
    else
      echo "ERROR: $c_file size ($c_size) exceeds budget ($c_budget)" >&2
    fi
    exit 1
  fi
}

check_wasm_budgets() {
  w_budget_file="$1"
  w_pkg_dir="$2"
  w_allowance_meta="${3:-}"
  w_checked=0

  while IFS= read -r w_line || [ -n "$w_line" ]; do
    w_trimmed="${w_line#"${w_line%%[! 	]*}"}"
    case "$w_trimmed" in
      ""|"#"*) continue ;;
    esac

    check_budget_entry "$w_budget_file" "$w_pkg_dir" "$w_line" "$w_trimmed" "$w_allowance_meta"
    w_checked=$((w_checked + 1))
  done < "$w_budget_file"

  if [ "$w_checked" -eq 0 ]; then
    echo "ERROR: No budget entries found in $w_budget_file" >&2
    exit 1
  fi
}

tightened_budget() {
  tb_measured="$1"
  if [ "$tb_measured" -le 100000 ]; then
    tb_target=$((tb_measured + 2000))
    printf '%s\n' $((((tb_target + 499) / 500) * 500))
  else
    printf '%s\n' $((((51 * tb_measured + 24999) / 25000) * 500))
  fi
}

check_ratchet_entry() {
  re_pkg_dir="$1"
  re_trimmed="$2"

  re_old_ifs="$IFS"
  IFS=' 	'
  set -f
  # shellcheck disable=SC2086
  set -- $re_trimmed
  set +f
  IFS="$re_old_ifs"

  re_file="$1"
  re_budget="$2"
  re_size=$(wc -c < "$re_pkg_dir/$re_file" | tr -d '[:space:]')
  re_headroom=$((re_budget - re_size))

  if [ "$re_headroom" -gt 4000 ] && [ $((re_headroom * 25)) -gt "$re_size" ]; then
    re_tight=$(tightened_budget "$re_size")
    echo "ERROR: $re_file budget ($re_budget) has excess headroom ($re_headroom B over measured $re_size B); tighten to $re_tight" >&2
    return 1
  fi
  return 0
}

check_wasm_ratchet() {
  r_budget_file="$1"
  r_pkg_dir="$2"
  r_failed=0

  while IFS= read -r r_line || [ -n "$r_line" ]; do
    r_trimmed="${r_line#"${r_line%%[! 	]*}"}"
    case "$r_trimmed" in
      ""|"#"*) continue ;;
    esac

    if ! check_ratchet_entry "$r_pkg_dir" "$r_trimmed"; then
      r_failed=1
    fi
  done < "$r_budget_file"

  return "$r_failed"
}

check_release_baseline() {
  b_budget_file="$1"
  b_baseline_file="$2"

  if [ ! -s "$b_baseline_file" ]; then
    echo "ERROR: No baseline entries found in $b_baseline_file" >&2
    return 1
  fi

  awk -v baseline="$b_baseline_file" -f "$(dirname "$0")/check-release-baseline.awk" "$b_baseline_file" "$b_budget_file"
}

resolve_baseline_file() {
  rb_budget_file="${1%/}"
  rb_explicit="$2"

  if [ -n "$rb_explicit" ]; then
    if [ ! -f "$rb_explicit" ]; then
      echo "ERROR: $rb_explicit is missing" >&2
      return 1
    fi
    printf '%s\n' "$rb_explicit"
    return 0
  fi

  rb_default="$(dirname "$rb_budget_file")/pkg-baseline.txt"
  if [ -f "$rb_default" ]; then
    printf '%s\n' "$rb_default"
  fi
}

prepare_budget_file() {
  pb_input="$1"
  if [ -f "$pb_input" ]; then
    printf '%s\n' "$pb_input"
    return 0
  fi
  if [ -d "$pb_input" ]; then
    pb_tmp="$(mktemp "${TMPDIR:-/tmp}/simbiguity-pkg-budget.XXXXXX")"
    pb_count=0
    for pb_part in "$pb_input"/*.txt; do
      if [ ! -f "$pb_part" ]; then
        continue
      fi
      cat "$pb_part" >> "$pb_tmp"
      printf '\n' >> "$pb_tmp"
      pb_count=$((pb_count + 1))
    done
    if [ "$pb_count" -eq 0 ]; then
      rm -f "$pb_tmp"
      echo "ERROR: No budget files found in $pb_input" >&2
      exit 1
    fi
    printf '%s\n' "$pb_tmp"
    return 0
  fi
  echo "ERROR: $pb_input is missing" >&2
  exit 1
}

cache_stamp_matches() {
  csm_dir="${CHECK_BUDGETS_CACHE_DIR:-}"
  csm_name="$1"
  csm_expected="$2"
  if [ "${CHECK_BUDGETS_FORCE:-0}" = "1" ] || [ -z "$csm_dir" ] || [ -z "$csm_expected" ]; then
    return 1
  fi
  csm_file="$csm_dir/$csm_name"
  if [ ! -f "$csm_file" ]; then
    return 1
  fi
  csm_actual="$(cat "$csm_file" 2>/dev/null || true)"
  [ "$csm_actual" = "$csm_expected" ]
}

write_cache_stamp() {
  wcs_dir="${CHECK_BUDGETS_CACHE_DIR:-}"
  wcs_name="$1"
  wcs_value="$2"
  if [ -z "$wcs_dir" ] || [ -z "$wcs_value" ]; then
    return 0
  fi
  mkdir -p "$wcs_dir"
  wcs_tmp="$wcs_dir/${wcs_name}.tmp.$$"
  printf '%s\n' "$wcs_value" > "$wcs_tmp"
  mv "$wcs_tmp" "$wcs_dir/$wcs_name"
}

check_bench_budgets() {
  b_bench_budget="site/bench-budget.txt"
  b_bench_out="site/status/bench.json"
  if [ -f "$b_bench_budget" ]; then
    if [ -f "$b_bench_out" ] && cache_stamp_matches "bench.stamp" "${CHECK_BUDGETS_BENCH_HASH:-}"; then
      return 0
    fi
    cargo run -q --release -p xtask -- bench --out "$b_bench_out"
    cargo run -q --release -p xtask -- check-bench "$b_bench_budget" "$b_bench_out"
    write_cache_stamp "bench.stamp" "${CHECK_BUDGETS_BENCH_HASH:-}"
  fi
}

check_realism_floors() {
  r_floor_file="site/realism-floor.txt"
  if [ -f "$r_floor_file" ]; then
    if cache_stamp_matches "realism.stamp" "${CHECK_BUDGETS_REALISM_HASH:-}"; then
      return 0
    fi
    cargo run -q --release -p xtask -- check-realism "$r_floor_file"
    write_cache_stamp "realism.stamp" "${CHECK_BUDGETS_REALISM_HASH:-}"
  fi
}

budget_input="$1"
pkg_dir="$2"
build_script="${3:-$(dirname "$0")/build-site.sh}"
baseline_file="${4:-}"

merged_budget_tmp=""
allowance_meta_tmp=""
effective_budget_tmp=""
cleanup_budget_tmp() {
  if [ -n "$merged_budget_tmp" ]; then
    rm -f "$merged_budget_tmp"
  fi
  if [ -n "$allowance_meta_tmp" ]; then
    rm -f "$allowance_meta_tmp"
  fi
  if [ -n "$effective_budget_tmp" ]; then
    rm -f "$effective_budget_tmp"
  fi
}
trap cleanup_budget_tmp EXIT

budget_file=$(prepare_budget_file "$budget_input")
if [ "$budget_file" != "$budget_input" ]; then
  merged_budget_tmp="$budget_file"
fi

apply_budget_allowances "$budget_input"

baseline_file=$(resolve_baseline_file "$budget_input" "$baseline_file")

bridges=$(extract_bridges "$build_script")
verify_all_bridges_budgeted "$budget_file" "$bridges" "$build_script"
check_wasm_budgets "$budget_file" "$pkg_dir" "$allowance_meta_tmp"

policy_failed=0
if ! check_wasm_ratchet "$budget_file" "$pkg_dir"; then
  policy_failed=1
fi
if [ -n "$baseline_file" ]; then
  if ! check_release_baseline "$budget_file" "$baseline_file"; then
    policy_failed=1
  fi
fi
if [ "$policy_failed" -ne 0 ]; then
  exit 1
fi

check_bench_budgets
check_realism_floors
