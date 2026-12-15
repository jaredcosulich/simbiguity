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
    r_trimmed=$(printf '%s' "$r_line" | sed 's/^[[:space:]]*//')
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

  awk -v baseline="$b_baseline_file" '
    function parse_approval_line(n, parts, raw_line, has_reason, inline_reason,    target, cap_str) {
      if (n != 3) {
        printf "ERROR: Malformed approval line in %s: %s\n", baseline, raw_line > "/dev/stderr"
        parse_err = 1
        return
      }
      target = parts[2]
      cap_str = parts[3]
      if (cap_str !~ /^[0-9]+$/) {
        printf "ERROR: Non-numeric approval cap '\''%s'\'' for %s in %s\n", cap_str, target, baseline > "/dev/stderr"
        parse_err = 1
        return
      }
      if (!has_reason && inline_reason == "") {
        printf "ERROR: Approval entry for %s in %s must include a reason\n", target, baseline > "/dev/stderr"
        parse_err = 1
        return
      }
      approved[target] = cap_str + 0
    }

    function parse_baseline_line(n, parts, raw_line,    file, bytes_str) {
      if (n != 2) {
        printf "ERROR: Malformed baseline line in %s: %s\n", baseline, raw_line > "/dev/stderr"
        parse_err = 1
        return
      }
      file = parts[1]
      bytes_str = parts[2]
      if (bytes_str !~ /^[0-9]+$/) {
        printf "ERROR: Non-numeric baseline '\''%s'\'' for %s in %s\n", bytes_str, file, baseline > "/dev/stderr"
        parse_err = 1
        return
      }
      base[file] = bytes_str + 0
      base_count++
      if (file !~ /\.simd\.wasm$/) {
        base_scalar_sum += bytes_str + 0
      }
    }

    function check_growth_cap(subject, actual, base_val, has_approved, approved_cap, approved_label,    cap) {
      if (has_approved) {
        if (actual > approved_cap) {
          printf "ERROR: %s (%.0f) exceeds %s (%.0f, baseline %.0f)\n", subject, actual, approved_label, approved_cap, base_val > "/dev/stderr"
          err = 1
        }
      } else if (actual * 10 > base_val * 11) {
        cap = int((base_val * 11) / 10)
        printf "ERROR: %s (%.0f) exceeds 10%% release growth cap (%.0f, baseline %.0f)\n", subject, actual, cap, base_val > "/dev/stderr"
        err = 1
      }
    }

    FILENAME == baseline {
      line = $0
      sub(/^[[:space:]]+/, "", line)
      if (line == "") {
        prev_reason = 0
        next
      }
      if (substr(line, 1, 1) == "#") {
        prev_reason = (line ~ /^#[[:space:]]*reason:[[:space:]]*[^[:space:]]/) ? 1 : 0
        next
      }

      inline_reason = ""
      hash_idx = index(line, "#")
      if (hash_idx > 0) {
        inline_reason = substr(line, hash_idx + 1)
        sub(/^[[:space:]]+/, "", inline_reason)
        sub(/[[:space:]]+$/, "", inline_reason)
        line = substr(line, 1, hash_idx - 1)
      }
      sub(/[[:space:]]+$/, "", line)

      n = split(line, parts, /[[:space:]]+/)
      if (parts[1] == "approve") {
        parse_approval_line(n, parts, $0, prev_reason, inline_reason)
      } else {
        parse_baseline_line(n, parts, $0)
      }
      prev_reason = 0
      next
    }

    {
      line = $0
      sub(/^[[:space:]]+/, "", line)
      if (line == "" || substr(line, 1, 1) == "#") {
        next
      }
      n = split(line, parts, /[[:space:]]+/)
      if (n != 2) {
        next
      }
      file = parts[1]
      budget = parts[2] + 0

      if (file in base) {
        check_growth_cap(file " budget", budget, base[file], (file in approved), approved[file], "approved release cap")
      }

      if (file !~ /\.simd\.wasm$/) {
        budget_scalar_sum += budget
      }
    }

    END {
      if (parse_err) {
        exit 1
      }
      if (base_count == 0) {
        printf "ERROR: No baseline entries found in %s\n", baseline > "/dev/stderr"
        exit 1
      }
      if (("total_scalar" in approved) || base_scalar_sum > 0) {
        check_growth_cap("total scalar WASM budget sum", budget_scalar_sum, base_scalar_sum, ("total_scalar" in approved), approved["total_scalar"], "approved total_scalar cap")
      }
      exit err
    }
  ' "$b_baseline_file" "$b_budget_file"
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

budget_input="$1"
pkg_dir="$2"
build_script="${3:-$(dirname "$0")/build-site.sh}"
baseline_file="${4:-}"

merged_budget_tmp=""
cleanup_budget_tmp() {
  if [ -n "$merged_budget_tmp" ]; then
    rm -f "$merged_budget_tmp"
  fi
}
trap cleanup_budget_tmp EXIT

budget_file=$(prepare_budget_file "$budget_input")
if [ "$budget_file" != "$budget_input" ]; then
  merged_budget_tmp="$budget_file"
fi

baseline_file=$(resolve_baseline_file "$budget_input" "$baseline_file")

bridges=$(extract_bridges "$build_script")
verify_all_bridges_budgeted "$budget_file" "$bridges" "$build_script"
check_wasm_budgets "$budget_file" "$pkg_dir"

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
