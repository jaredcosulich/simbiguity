# Per-feature WASM budget allowance loading and effective-budget resolution.
# Sourced by scripts/check-budgets.sh; uses only POSIX sh and awk.

allowance_files_for() {
  af_meta="$1"
  af_target="$2"
  if [ -z "$af_meta" ] || [ ! -s "$af_meta" ]; then
    return 0
  fi
  awk -F '	' -v target="$af_target" '
    $1 == target {
      if (out != "") out = out ", "
      out = out $3
    }
    END {
      if (out != "") printf "%s\n", out
    }
  ' "$af_meta"
}

collect_allowances_meta() {
  ca_allowances_dir="$1"
  ca_out="$2"

  for ca_art_dir in "$ca_allowances_dir"/*; do
    if [ ! -d "$ca_art_dir" ]; then
      continue
    fi
    ca_artifact="$(basename "$ca_art_dir")"
    for ca_file in "$ca_art_dir"/*.txt; do
      if [ ! -f "$ca_file" ]; then
        continue
      fi
      awk -v artifact="$ca_artifact" -v path="$ca_file" '
        {
          line = $0
          sub(/^[[:space:]]+/, "", line)
          sub(/[[:space:]]+$/, "", line)
          if (line == "" || substr(line, 1, 1) == "#") next
          count++
          saved = line
        }
        END {
          if (count == 0) {
            printf "ERROR: Malformed allowance file %s: expected one '\''+<bytes> <reason>'\'' line, found none\n", path > "/dev/stderr"
            exit 1
          }
          if (count > 1) {
            printf "ERROR: Malformed allowance file %s: expected exactly one '\''+<bytes> <reason>'\'' line\n", path > "/dev/stderr"
            exit 1
          }
          if (saved !~ /^\+[0-9]+[[:space:]]+[^[:space:]]/) {
            printf "ERROR: Malformed allowance file %s: expected '\''+<bytes> <reason>'\'' (got '\''%s'\'')\n", path, saved > "/dev/stderr"
            exit 1
          }
          delta = saved
          sub(/[[:space:]].*$/, "", delta)
          sub(/^\+/, "", delta)
          printf "%s\t%s\t%s\n", artifact, delta, path
        }
      ' "$ca_file" >> "$ca_out"
    done
  done
}

apply_allowances_to_budget_file() {
  ab_budget_file="$1"
  ab_meta_file="$2"
  ab_out_file="$3"

  awk -v meta="$ab_meta_file" '
    FILENAME == meta {
      split($0, f, "\t")
      extra[f[1]] += f[2] + 0
      if (files[f[1]] != "") files[f[1]] = files[f[1]] ", "
      files[f[1]] = files[f[1]] f[3]
      next
    }
    {
      line = $0
      sub(/^[[:space:]]+/, "", line)
      if (line == "" || substr(line, 1, 1) == "#") {
        print $0
        next
      }
      n = split(line, parts, /[[:space:]]+/)
      if (n == 2 && parts[2] ~ /^[0-9]+$/) {
        art = parts[1]
        seen[art] = 1
        if (art in extra) {
          printf "%s %.0f\n", art, (parts[2] + 0) + extra[art]
          next
        }
      }
      print $0
    }
    END {
      err = 0
      for (art in extra) {
        if (!(art in seen)) {
          printf "ERROR: Allowance for unknown budget artifact %s (%s)\n", art, files[art] > "/dev/stderr"
          err = 1
        }
      }
      if (err) exit 1
    }
  ' "$ab_meta_file" "$ab_budget_file" > "$ab_out_file"
}

# Resolves per-feature allowances under "$1/allowances" into caller-owned
# `allowance_meta_tmp`, `effective_budget_tmp`, and `budget_file` variables so
# the caller's EXIT trap cleans up every temp file on both success and failure.
apply_budget_allowances() {
  aba_budget_input="$1"
  if [ ! -d "$aba_budget_input" ] || [ ! -e "$aba_budget_input/allowances" ]; then
    return 0
  fi
  if [ ! -d "$aba_budget_input/allowances" ]; then
    echo "ERROR: Allowance store $aba_budget_input/allowances is not a directory" >&2
    exit 1
  fi
  allowance_meta_tmp="$(mktemp "${TMPDIR:-/tmp}/simbiguity-pkg-allowances.XXXXXX")"
  collect_allowances_meta "$aba_budget_input/allowances" "$allowance_meta_tmp"
  if [ -s "$allowance_meta_tmp" ]; then
    effective_budget_tmp="$(mktemp "${TMPDIR:-/tmp}/simbiguity-pkg-effective.XXXXXX")"
    apply_allowances_to_budget_file "$budget_file" "$allowance_meta_tmp" "$effective_budget_tmp"
    budget_file="$effective_budget_tmp"
  fi
}
