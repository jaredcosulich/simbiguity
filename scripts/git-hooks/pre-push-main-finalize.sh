#!/bin/sh
# Pre-push guard for `refs/heads/main`: refuses pushes to main when a finalize
# is owed (deferred-finalize commits or missing full branch-wide finalize),
# while letting plan-only ranges and pushes to non-main branches pass through.
#
# Installed into `.git/hooks/pre-push` by `sh scripts/install-git-hooks.sh`.
# Escape hatch: `codeyam-editor editor push --allow-deferred --reason "..."`
# (which sets CODEYAM_ALLOW_DEFERRED_PUSH=1).

set -eu

export CODEYAM_GIT_HOOK=1

ZERO_SHA="0000000000000000000000000000000000000000"

require_codeyam_editor() {
  if ! command -v codeyam-editor >/dev/null 2>&1; then
    echo "pre-push-main-finalize: refusing push to main — 'codeyam-editor' is not on PATH." >&2
    echo "  Install it first: npm install -g @codeyam-editor/codeyam-editor@latest" >&2
    echo "  (Or override with an audited reason: codeyam-editor editor push --allow-deferred --reason \"...\")" >&2
    exit 1
  fi
}

is_plan_only_push() {
  remote_sha="$1"
  local_sha="$2"
  plan_base="$remote_sha"
  if [ "$remote_sha" = "$ZERO_SHA" ]; then
    plan_base=$(git rev-parse --verify --quiet "refs/remotes/origin/main" 2>/dev/null || true)
  fi
  [ -n "$plan_base" ] || return 1
  codeyam-editor editor plan-only-range --base "$plan_base" --head "$local_sha" >/dev/null 2>&1
}

verify_main_push() {
  remote_sha="$1"
  local_sha="$2"
  if [ "$remote_sha" = "$ZERO_SHA" ]; then
    codeyam-editor editor verify-no-deferred-finalize --head "$local_sha" --format text || exit 1
  else
    codeyam-editor editor verify-no-deferred-finalize --base "$remote_sha" --head "$local_sha" --format text || exit 1
  fi
  codeyam-editor editor verify-full-finalize --format text || exit 1
}

if [ "${CODEYAM_ALLOW_DEFERRED_PUSH:-0}" = "1" ]; then
  echo "pre-push-main-finalize: CODEYAM_ALLOW_DEFERRED_PUSH=1 — skipping main finalize guard." >&2
  exit 0
fi

while read -r _local_ref local_sha remote_ref remote_sha; do
  [ -n "${remote_ref:-}" ] || continue

  # Act only on pushes targeting refs/heads/main.
  if [ "$remote_ref" != "refs/heads/main" ]; then
    continue
  fi

  # Skip branch deletions.
  if [ "$local_sha" = "$ZERO_SHA" ]; then
    continue
  fi

  require_codeyam_editor

  if is_plan_only_push "$remote_sha" "$local_sha"; then
    echo "pre-push-main-finalize: plan-only range — skipping finalize gates." >&2
    continue
  fi

  verify_main_push "$remote_sha" "$local_sha"
done

exit 0
