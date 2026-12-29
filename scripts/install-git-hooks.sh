#!/bin/sh
# Idempotently installs the repo's pre-push main-finalize guard into
# `.git/hooks/pre-push` without replacing codeyam's managed hook block and
# without setting `core.hooksPath`.

set -eu

HOOK_SCRIPT="scripts/git-hooks/pre-push-main-finalize.sh"
HOOK_LINE="sh $HOOK_SCRIPT \"\$@\" < /dev/stdin || exit 1"
MANAGED_BEGIN="# >>> codeyam-managed:"

emit_guard_block() {
  cat <<'EOF'
# >>> simbiguity-main-finalize-guard >>>
_simbiguity_pre_push_stdin=$(mktemp "${TMPDIR:-/tmp}/simbiguity-pre-push.XXXXXX")
trap 'rm -f "$_simbiguity_pre_push_stdin"' EXIT
cat > "$_simbiguity_pre_push_stdin"
sh scripts/git-hooks/pre-push-main-finalize.sh "$@" < "$_simbiguity_pre_push_stdin" || exit 1
exec < "$_simbiguity_pre_push_stdin"
# <<< simbiguity-main-finalize-guard <<<
EOF
}

create_fresh_hook() {
  target="$1"
  cat > "$target" <<'EOF'
#!/bin/sh
sh scripts/git-hooks/pre-push-main-finalize.sh "$@" < /dev/stdin || exit 1
EOF
  chmod +x "$target"
  echo "install-git-hooks: created $target"
}

install_alongside_managed_block() {
  target="$1"
  # The codeyam-managed block consumes stdin and ends with `exit 0`.
  # Insert the guard outside (before) the managed block and replay stdin
  # into the managed block via a temp file so both guards receive git's
  # pre-push ref lines and `codeyam-editor` hook refreshes leave ours intact.
  tmp_file=$(mktemp "${TMPDIR:-/tmp}/install-git-hooks.XXXXXX")
  trap 'rm -f "$tmp_file"' EXIT

  first_line=$(head -n 1 "$target")
  case "$first_line" in
    '#!'*)
      {
        printf '%s\n' "$first_line"
        emit_guard_block
        tail -n +2 "$target"
      } > "$tmp_file"
      ;;
    *)
      {
        printf '%s\n' '#!/bin/sh'
        emit_guard_block
        cat "$target"
      } > "$tmp_file"
      ;;
  esac

  mv "$tmp_file" "$target"
  chmod +x "$target"
  echo "install-git-hooks: wired $HOOK_SCRIPT alongside codeyam-managed block in $target"
}

hooks_dir=$(git rev-parse --git-path hooks)
mkdir -p "$hooks_dir"
hook_file="$hooks_dir/pre-push"

if [ ! -f "$hook_file" ]; then
  create_fresh_hook "$hook_file"
  exit 0
fi

if grep -qF "$HOOK_SCRIPT" "$hook_file"; then
  chmod +x "$hook_file"
  echo "install-git-hooks: $hook_file already calls $HOOK_SCRIPT (no change)"
  exit 0
fi

if grep -qF "$MANAGED_BEGIN" "$hook_file"; then
  install_alongside_managed_block "$hook_file"
  exit 0
fi

printf '\n%s\n' "$HOOK_LINE" >> "$hook_file"
chmod +x "$hook_file"
echo "install-git-hooks: appended $HOOK_SCRIPT to $hook_file"
