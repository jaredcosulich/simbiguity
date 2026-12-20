function parse_approval_line(n, parts, raw_line, has_reason, inline_reason,    target, cap_str) {
  if (n != 3) {
    printf "ERROR: Malformed approval line in %s: %s\n", baseline, raw_line > "/dev/stderr"
    parse_err = 1
    return
  }
  target = parts[2]
  cap_str = parts[3]
  if (cap_str !~ /^[0-9]+$/) {
    printf "ERROR: Non-numeric approval cap '%s' for %s in %s\n", cap_str, target, baseline > "/dev/stderr"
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
    printf "ERROR: Non-numeric baseline '%s' for %s in %s\n", bytes_str, file, baseline > "/dev/stderr"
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
