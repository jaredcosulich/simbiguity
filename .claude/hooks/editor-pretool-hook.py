#!/usr/bin/env python3
"""
PreToolUse hook for editor mode — blocks tool execution outside allowed slugs.

Reads `.codeyam/editor-step.json` for the active slug and
`.codeyam/cache/step-metadata.json` for the per-slug capability
allowlists, then blocks:
- Write/Edit to non-`.codeyam/`, non-`.claude/` files at slugs that
  don't carry the code-change capability.
- Bash `git commit` / `git add` outside slugs in `commitSlugs`.
- Bash `git push` outside slugs in `pushSlugs`.
- Bash test runs (`refresh-tests` / raw runners) at slugs NOT in
  `testRunSlugs` — every phase whose `test_scope` is `none`. Pre-Demo
  slugs are blocked to hold the prototype-speed "no tests before Demo"
  boundary; post-hardening slugs (presentation, journal, sync, commit,
  push) are blocked because a test run is out of scope at a gate. The
  `noTestSlugs` projection says which kind a slug is, so the refusal
  names a recovery that actually exists at that position.
- AskUserQuestion at slugs in `previewRequiredSlugs` unless
  `.codeyam/preview-shown.json` matches the current step.

One rule is deliberately NOT step-scoped: the scripted-source-rewrite
guard. CLAUDE.md's ban on machine-rewriting tracked source holds in
every session, editor mode or not, so that guard runs before the
`CODEYAM_EDITOR_ACTIVE` short-circuit in `main`.

The slug allowlists are projected into the cache by
`crates/codeyam-editor/src/commands/editor/slug_capabilities.rs` (the
single source of truth for per-slug capabilities), so a future
workflow renumbering never silently breaks a gate.

The Plan-tab PTY does not set `CODEYAM_EDITOR_ACTIVE`, so this hook is
silent there by design — Plan-tab commits are always allowed.

Returns exit code 2 to block, 0 to allow. Stderr is fed back to
Claude as feedback, and every refusal carries an `Evidence:` line
stating what was actually observed — the resolved project dir, the
file consulted, expected versus found — so a block is debuggable
without reading this source.

Heredoc bodies are elided before any command is lexed
(`elide_heredoc_bodies`): a commit-message body is data by shell
semantics, and lexing one as shell turned backticked code spans into
commands and a single apostrophe into an unterminated quote that
failed four guards closed at once.

Run with `--explain` to get the verdict and its evidence on STDOUT at
exit 0, changing nothing: it records no repeat fingerprint and never
writes to stderr. The flag is read from argv only — never from the
environment or the event — so nothing on the enforcement path can
reach it.
"""

import collections
import hashlib
import json
import os
import re
import shlex
import subprocess
import sys
import tempfile
import time

# `_step_metadata` lives next to this file; add the hook directory to
# `sys.path` so the import works regardless of the cwd the hook runner
# launches from.
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from _step_metadata import cli_command, load_step_metadata, resolve_mode_table  # noqa: E402

# The per-harness edit vocabulary (`edit_vocab`) the refusal recoveries word
# themselves in; shared with the step hook's SessionStart block.
from _harness_vocab import _EDIT_VOCAB, edit_vocab  # noqa: E402,F401

# Plan files live here and are always commitable regardless of current step.
PLAN_PATH_PREFIX = ".codeyam/plans/"


def is_planning_path(project_dir, path):
    """True for a plan file, a built-in planning-state store
    (`PLANNING_STATE_FILES`, which includes the periodic-review log), or a
    project-declared `git.planningFiles` entry — the same set the plan-only
    push route ships at any step. `project_dir=None` reads no declarations."""
    if path.startswith(PLAN_PATH_PREFIX) or path in PLANNING_STATE_FILES:
        return True
    return project_dir is not None and path in declared_planning_files(project_dir)


def staged_paths_are_plans_only(project_dir):
    """True iff `git diff --cached --name-only` is non-empty and every path is
    a planning path (`is_planning_path`: plans, planning-state stores such as
    `.codeyam/periodic-reviews.jsonl`, declared `git.planningFiles`). So the
    speed / security procedures' "record the run" commit works at any step.
    An empty staged set returns False — the commit would be a no-op and the
    existing error path is more useful."""
    try:
        result = subprocess.run(
            ["git", "diff", "--cached", "--name-only"],
            cwd=project_dir,
            capture_output=True,
            text=True,
            timeout=2,
        )
    except Exception:
        return False
    if result.returncode != 0:
        return False
    lines = [l for l in result.stdout.splitlines() if l.strip()]
    if not lines:
        return False
    return all(is_planning_path(project_dir, l) for l in lines)


# The planning-state stores a proposed-plan decision commits beside the plan
# (plus the periodic-review log), and the state directory a `chore: update
# codeyam state` commit touches. Mirrors `PLANNING_STATE_FILES` in
# `crates/codeyam-editor/src/commands/editor/planning_paths.rs` and
# `STATE_DIR_PREFIX` in `.../push_plan_only.rs`; a test pins the two lists.
PLANNING_STATE_FILES = (
    ".codeyam/proposed-plans.json",
    ".codeyam/project-deliverables.json",
    ".codeyam/periodic-reviews.jsonl",
)
STATE_DIR_PREFIX = ".codeyam/state/"


def declared_planning_files(project_dir):
    """`git.planningFiles` from the project's COMMITTED `.codeyam/editor.json`
    (never `editor.local.json`, matching `PlanningPaths::load`). Any read or
    parse failure, or a malformed value, yields an empty tuple — the built-ins
    alone, which is the behavior before a project declared anything."""
    try:
        with open(os.path.join(project_dir, ".codeyam", "editor.json"), encoding="utf-8") as fh:
            declared = json.load(fh).get("git", {}).get("planningFiles", [])
    except Exception:
        return ()
    if not isinstance(declared, list) or not all(isinstance(p, str) for p in declared):
        return ()
    return tuple(declared)


def _git_lines(project_dir, args):
    """`git <args>` stdout lines, or None when git fails or times out."""
    try:
        result = subprocess.run(
            ["git", *args], cwd=project_dir, capture_output=True, text=True, timeout=2
        )
    except Exception:
        return None
    if result.returncode != 0:
        return None
    return [l for l in result.stdout.splitlines() if l.strip()]


def unpushed_range_is_plan_only(project_dir):
    """True iff `@{upstream}..HEAD` holds at least one commit and every one of
    them touches only planning paths or only `.codeyam/state/` — the range
    `codeyam-editor editor push` ships at any step without the commit queue.
    Mirrors `push_plan_only::commit_skips_queue`; anything git cannot answer
    is False, so the refusal keeps its ordinary wording."""
    shas = _git_lines(project_dir, ["rev-list", "@{upstream}..HEAD"])
    if not shas:
        return False
    planning_files = PLANNING_STATE_FILES + declared_planning_files(project_dir)
    for sha in shas:
        files = _git_lines(project_dir, ["diff-tree", "--no-commit-id", "--name-only", "-r", sha])
        if not files:
            return False
        planning = all(f.startswith(PLAN_PATH_PREFIX) or f in planning_files for f in files)
        state = all(f.startswith(STATE_DIR_PREFIX) for f in files)
        if not (planning or state):
            return False
    return True


def git_add_paths_are_plans_only(command, project_dir=None):
    """True iff a `git add` command targets only planning paths
    (`is_planning_path`; `project_dir` adds the declared `git.planningFiles`).

    Conservatively rejects any flag-like arg (-A/--all, -p/--patch,
    -i/--interactive, etc.) and a bare "." pathspec, since we cannot infer
    the eventual staged set in those cases."""
    tokens = command.split()
    try:
        add_idx = tokens.index("add")
    except ValueError:
        return False
    args = tokens[add_idx + 1:]
    if not args:
        return False
    for tok in args:
        if tok.startswith("-") or tok == ".":
            return False
    return all(is_planning_path(project_dir, p) for p in args)


def merge_in_progress(project_dir):
    """True while a rebase, merge, or cherry-pick is paused mid-operation.

    Staging a conflict resolution is not the same act as creating a commit, but
    both spell `git add`. `pre-commit-sync` starts a rebase and, on a
    modify/delete conflict in the regenerated test-cache blobs, prints a
    recovery that ends in `git add -- <path>` — which the commit-slug gate then
    refused, wedging the very step that printed it. The gate was always this
    broad; it only became reachable once the hook's exit code stopped being
    swallowed. `git commit` stays gated regardless, so this cannot land a commit
    outside the commit slug — it only lets an in-flight rebase be finished.

    `pre-commit-sync --continue-rebase` re-applies the parked recovery commit
    with `git cherry-pick --no-commit`, and a conflicting `--no-commit` pick
    writes none of git's markers above. The editor records that paused re-apply
    in `.codeyam/state/pre-commit-sync-reapply-in-progress` instead; without
    reading it here, the Edits and `git add` that resolve the conflict were
    refused (VM18, 2026-12-03).

    Git writes those markers into the PER-WORKTREE git dir. In a linked
    worktree `.git` is a file pointing there, so `<project>/.git/rebase-merge`
    never exists and a conflicted `pre-commit-sync` could not be finished by
    following its own `git add` recovery (codeyam-fleet fnd-7cfc3f620a39). An
    unreadable `.git` skips the marker check: the gate stays on."""
    git_dir = _git_dir(project_dir)
    if git_dir is not None and any(
        os.path.exists(os.path.join(git_dir, marker))
        for marker in ("rebase-merge", "rebase-apply", "MERGE_HEAD", "CHERRY_PICK_HEAD")
    ):
        return True
    return os.path.exists(
        os.path.join(project_dir, ".codeyam", "state", "pre-commit-sync-reapply-in-progress")
    )


# The Build tab's inline-activity marker. Mirrors `MARKER_FILENAME` in
# `crates/control-api/src/build_activity_state.rs`.
BUILD_ACTIVITY_MARKER = os.path.join(".codeyam", "state", "build-activity.json")


def prototype_activity_in_progress(project_dir):
    """True while the Build tab records a prototype in progress: a
    `prototype` activity, or a `chat` that escalated itself into prototyping.
    An absent or unreadable marker is False — no prototype is known."""
    try:
        with open(os.path.join(project_dir, BUILD_ACTIVITY_MARKER), "r") as f:
            marker = json.load(f)
    except (OSError, ValueError):
        return False
    if not isinstance(marker, dict):
        return False
    activity = marker.get("activity")
    return activity == "prototype" or (activity == "chat" and marker.get("escalated") is True)


def _workflow_slug(project_dir):
    """The workflow step slug in `.codeyam/editor-step.json`, or ''."""
    try:
        with open(os.path.join(project_dir, ".codeyam", "editor-step.json"), "r") as f:
            state = json.load(f)
    except (OSError, ValueError):
        return ""
    return (state.get("slug") or "") if isinstance(state, dict) else ""


def prototype_git_refusal(project_dir, command, git_start):
    """`(rule, reason, evidence)` when `command` is a `git commit` / `git push`
    the prototype skill forbids, else None.

    The prototype skill already says "Do NOT run `git add` or `git commit`";
    nothing enforced it, and a laptop prototype commit broke nine UI tests for
    every machine on a shared Fast Commit branch. A prototype pane is an inline
    pane, which exports no `CODEYAM_EDITOR_ACTIVE`, so this runs before that
    short-circuit. A pane that IS driving a workflow step keeps its own step
    gates instead. Plan-only commits and pushes stay allowed: the prototype's
    "Finish and Formalize in Build" writes and commits a plan."""
    if not prototype_activity_in_progress(project_dir):
        return None
    if os.environ.get("CODEYAM_EDITOR_ACTIVE") and _workflow_slug(project_dir):
        return None
    if invokes_git_subcommand(command, "commit"):
        if staged_paths_are_plans_only(project_dir) or runs_git_outside_project(
            command, "commit", project_dir, git_start
        ):
            return None
        return (
            "prototype-git-commit",
            "a prototype does not commit — its source changes ride into the feature "
            "commit of the Build cycle that formalizes it. A raw commit carries no test "
            "run, and once pushed every machine on the branch pays for its reds.",
            "the Build tab records a prototype in progress "
            f"({BUILD_ACTIVITY_MARKER}); {git_verb_evidence(command, 'commit')}; the "
            "staged set is not plans-only",
        )
    if invokes_git_subcommand(command, "push"):
        if unpushed_range_is_plan_only(project_dir) or runs_git_outside_project(
            command, "push", project_dir, git_start
        ):
            return None
        return (
            "prototype-git-push",
            "a prototype does not push — the unpushed commits carry no test run, and "
            "once on the shared branch every machine pays for their reds.",
            "the Build tab records a prototype in progress "
            f"({BUILD_ACTIVITY_MARKER}); {git_verb_evidence(command, 'push')}; the "
            "unpushed range is not plan-only",
        )
    return None


# An upstream ref named in a `git merge` / `git rebase`: that integration stops
# on a dirty tree exactly like `git pull` does.
_UPSTREAM_REF = re.compile(r"(^|\s)(origin/\S+|\S*@\{(u|upstream)\})")


def dirty_codeyam_paths(project_dir):
    """Tracked `.codeyam/` paths with uncommitted changes, or [] when git fails."""
    lines = _git_lines(
        project_dir, ["status", "--porcelain", "--untracked-files=no", "--", ".codeyam"]
    )
    return [line[3:] for line in (lines or []) if len(line) > 3]


def summarize_paths(paths, limit=5):
    """The first `limit` paths comma-joined, with a `(+N more)` tail when
    there are more — so a refusal names files without flooding the line."""
    shown = ", ".join(paths[:limit])
    extra = len(paths) - limit
    return f"{shown} (+{extra} more)" if extra > 0 else shown


def raw_pull_refusal(project_dir, command, git_start):
    """`(dirty_paths, verb)` when `command` runs a raw upstream integration
    (`git pull`, or `git merge` / `git rebase` onto an upstream ref) in this
    project while codeyam's own tracked state is uncommitted, else None.

    git refuses to integrate over an uncommitted change before any merge driver
    runs, so that pull stops on files codeyam wrote and leaves the user to clean
    them up. `codeyam-editor editor pull` commits that state first. A clean
    tree passes through untouched.

    Unlike the step gates, this guard FAILS OPEN on a command it cannot
    tokenize: it refuses only a verdict of `runs`. A missed pull costs nothing
    git does not already report — git itself refuses to integrate over a dirty
    tree and names the files — while a false refusal blocks an arbitrary,
    usually read-only command (`echo it's`, a quote-nested `$( … )` loop) and
    sends the agent to `editor pull`, which it never wanted."""
    verb = next(
        (
            v
            for v in ("pull", "merge", "rebase")
            if git_subcommand_verdict(command, v)[0] == "runs"
        ),
        None,
    )
    if verb is None:
        return None
    if verb != "pull" and not _UPSTREAM_REF.search(command):
        return None
    if runs_git_outside_project(command, verb, project_dir, git_start):
        return None
    dirty = dirty_codeyam_paths(project_dir)
    return (dirty, verb) if dirty else None


def _slug_label(state, slug):
    """Human-readable identifier for BLOCKED messages. Slug is the
    primary handle; label is shown alongside when state carries it."""
    label = state.get("label", "") or ""
    if label:
        return f"{label} (slug={slug})"
    return f"slug={slug}"


def _commit_gate_phrase(commit_slugs):
    """Name the slug(s) a refusal should steer the agent toward, rendered
    for prose ("`commit`", "`assist-wrap`", "`a` / `b`").

    Derived from the active mode's own `commitSlugs` rather than written
    out, because the literal `commit` is the BUILD flow's gate. An assist
    session's one approval gate is `assist-wrap`, so a hard-coded
    "advance until the `commit` slug" told that session to walk toward a
    slug its 4-step track does not contain. For the build flow the set is
    `["commit"]` and this renders exactly the previous wording."""
    slugs = sorted(s for s in (commit_slugs or []) if isinstance(s, str))
    if not slugs:
        return "`commit`"
    return " / ".join(f"`{s}`" for s in slugs)


_REFUSAL_LOG = os.path.join(".codeyam", "state", "refusal-fingerprints.json")

# How long a refusal stays "recent" for repeat detection. Long enough to
# span the retry loops seen in the transcripts (four blocks inside 65
# seconds, two of them one second apart), short enough that a genuine
# return to the same slug an hour later is not scolded as a repeat.
_REPEAT_WINDOW_SEC = 600

# Cap on retained fingerprints. This is a debounce hint, not durable
# state — an unbounded file would grow for the life of the branch.
_REFUSAL_LOG_MAX = 40

# How many times a RULE must have been refused — ever, across sessions and
# across differing arguments — before its block announces itself as a
# recurring trap. Three, because the measured shape is one refusal per
# session (the journal-timestamp guard fired in five separate sessions,
# exactly once in each), so by the third the agent is rediscovering
# something the project already documents.
_RULE_RECURRENCE_MIN = 3

# Cap on the per-rule aggregate. Unlike `entries` this half IS durable — it
# has to outlive the session to see a cross-session repeat at all — so what
# bounds it is the hook's closed set of rule names, not a time window.
_RULE_LOG_MAX = 64


def _ordinal(n):
    """`3` -> "3rd". Pure, so the 11/12/13 exceptions are assertable
    without emitting a refusal."""
    if n % 100 in (11, 12, 13):
        suffix = "th"
    else:
        suffix = {1: "st", 2: "nd", 3: "rd"}.get(n % 10, "th")
    return f"{n}{suffix}"


def _capped_rules(rules):
    """The per-rule aggregate trimmed to the most recently seen rules.

    The map is keyed on the hook's own closed set of rule names, so it is
    already small in practice. The cap makes boundedness a property of the
    file rather than of the caller — a rule name that ever becomes dynamic
    must not be able to grow this file for the life of the branch.
    """
    if len(rules) <= _RULE_LOG_MAX:
        return rules
    ordered = sorted(rules.items(), key=lambda kv: kv[1].get("lastAt", 0))
    return dict(ordered[-_RULE_LOG_MAX:])


def _load_refusal_log(path, now):
    """Read the refusal log at `path` as `(entries, rules)`.

    `entries` is the windowed fingerprint list with everything older than
    `_REPEAT_WINDOW_SEC` already dropped; `rules` is the durable per-rule
    aggregate. Malformed rows are discarded individually rather than
    condemning the whole file, so one bad entry cannot reset every count.

    A bare JSON list is the pre-`rules` shape. Reading it as `entries`
    keeps an existing log's debounce working across the upgrade instead
    of silently resetting every count to 1 the first time a refusal is
    recorded by a newer hook.

    Unreadable, absent, or corrupt degrades to `([], {})` — which renders
    exactly today's message — because this only decorates a refusal that
    is being emitted anyway and must never turn one into a crash.
    """
    try:
        with open(path) as f:
            loaded = json.load(f)
    except Exception:
        return [], {}

    raw_entries = loaded.get("entries") if isinstance(loaded, dict) else loaded
    raw_rules = loaded.get("rules") if isinstance(loaded, dict) else None

    entries = []
    if isinstance(raw_entries, list):
        entries = [
            e
            for e in raw_entries
            if isinstance(e, dict)
            and isinstance(e.get("at"), (int, float))
            and now - e["at"] <= _REPEAT_WINDOW_SEC
        ]

    rules = {}
    if isinstance(raw_rules, dict):
        rules = {
            name: agg
            for name, agg in raw_rules.items()
            if isinstance(agg, dict) and isinstance(agg.get("count"), int)
        }

    return entries, rules


def _record_refusal(project_dir, fingerprint, rule=None, now=None, refused_path=None):
    """Record a refusal and return `(call_count, rule_count)`, both
    INCLUDING this one. `(1, 1)` means a first refusal on either tier.

    Two tiers, two windows, deliberately. `call_count` counts this exact
    `fingerprint` inside `_REPEAT_WINDOW_SEC` — the retry loop, where the
    agent re-issues a call that was just refused. `rule_count` counts
    `rule` with no time filter at all, because the mistake it exists to
    catch has the opposite shape: it recurs ACROSS sessions, with
    different arguments each time, so no windowed count of identical
    calls can ever see it.

    Durable and bounded at once. The `entries` half keeps its window and
    its cap and stays a debounce hint; the per-rule aggregate is keyed on
    the hook's closed set of rule names, so it is bounded by that set
    rather than by how long the branch lives.

    Best-effort by construction: this only decorates a message that is
    being emitted anyway, so an unreadable or unwritable log must never
    turn a clean refusal into a crash. Every failure path returns
    `(1, 1)`, which renders exactly today's message.

    `refused_path` is the repo-relative file the refusal protected, stored on the
    entry so `recent_scripted_refusal_age` can pair a later whole-file Write
    with it. Older entries carry none and read as no path.
    """
    now = time.time() if now is None else now
    # The scripted-rewrite guard fires before the editor-mode short-circuit,
    # so this runs in non-codeyam repos too. Never CREATE `.codeyam/` as a
    # side effect of refusing something — no project state, no repeat log.
    if not os.path.isdir(os.path.join(project_dir, ".codeyam")):
        return 1, 1
    path = os.path.join(project_dir, _REFUSAL_LOG)
    entries, rules = _load_refusal_log(path, now)

    count = sum(1 for e in entries if e.get("fingerprint") == fingerprint) + 1
    entry = {"fingerprint": fingerprint, "at": now}
    if refused_path:
        entry["path"] = refused_path
    entries.append(entry)

    rule_count = 1
    if rule:
        prior = rules.get(rule)
        rule_count = (prior["count"] if prior else 0) + 1
        rules[rule] = {
            "count": rule_count,
            "firstAt": prior.get("firstAt", now) if prior else now,
            "lastAt": now,
        }

    try:
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            json.dump(
                {
                    "entries": entries[-_REFUSAL_LOG_MAX:],
                    "rules": _capped_rules(rules),
                },
                f,
            )
    except Exception:
        pass
    return count, rule_count


def _repeat_notice(count, rule_count=1):
    """The line that leads a repeated refusal, or "" on the first one.

    Two tiers, and the exact-call one wins whenever both apply — it is
    both the more specific and the more urgent statement.

    Agents re-issued identical refused calls within seconds — four in a
    row at `backend-journal`. A block that reads the same the second time
    gives no signal that the state has not moved, so the retry looks as
    reasonable as the first attempt. Saying so explicitly is the cheapest
    thing that distinguishes them.

    The second tier catches the shape the first cannot see at all: one
    refusal per session, across sessions, with different arguments each
    time. The journal-timestamp guard alone fired in five separate sessions,
    each a first encounter. For an agent meeting that rule for the first
    time the accusatory wording would simply be false, and reusing it would
    train agents to discount the line — so this tier is informational.

    The exact-call tier is only as true as its fingerprint. An earlier
    measurement (20 sessions, `ALREADY REFUSED` rendered zero times) was
    cited here as evidence the wording rarely fires; on 2026-10-06 one VM
    rendered it 14 times in a single day, and every one was FALSE — sibling
    `Edit`s to one file in one turn, fingerprinted identically because
    `describe_call` dropped the edit payload. That is fixed there, not by
    softening this wording: with a correct fingerprint the claim is true.
    The second tier's rule is a known
    recurring trap, and the canonical path below is worth reading once
    rather than rediscovering.
    """
    if count >= 2:
        return (
            f"ALREADY REFUSED ({count}x in the last "
            f"{_REPEAT_WINDOW_SEC // 60} minutes): this exact call was refused "
            f"before and nothing has changed since. Re-issuing it will be "
            f"refused again — take the next valid action above instead.\n"
        )
    if rule_count >= _RULE_RECURRENCE_MIN:
        return (
            f"RECURRING GUARDRAIL ({_ordinal(rule_count)} time in this "
            f"project): this rule has blocked a call {rule_count} times here, "
            f"typically once each in a different session — so it is a known "
            f"recurring trap rather than a first encounter. The next valid "
            f"action above is the canonical path; it is worth reading once "
            f"rather than rediscovering.\n"
        )
    return ""


# Read-only explain mode, set ONCE from argv in `main`. Deliberately not an
# environment variable and not an event field: both are reachable from the
# enforcement path, and a verdict channel that the thing being judged can
# switch on is not a diagnostic, it is a bypass. argv belongs to whoever
# invokes the hook, which for a real PreToolUse call is Claude Code itself.
_EXPLAIN_MODE = False


def explain_requested(argv):
    """True when `--explain` appears in `argv`.

    Pure, so the one thing that must never be true during enforcement is
    assertable without running the hook."""
    return "--explain" in argv


def _emit_verdict(verdict, rule, detail, message):
    """Print an explain-mode verdict to STDOUT and exit 0.

    stdout, not stderr, is deliberate: stderr is the enforcement channel Claude
    reads as feedback, and an explain run must be inert there. Exit 0 for the
    same reason — `--explain` answers "what would this do", it never does it."""
    lines = [f"VERDICT: {verdict}"]
    if rule:
        lines.append(f"RULE: {rule}")
    if detail:
        lines.append(f"DETAIL: {detail}")
    if message:
        lines.append(message)
    if _UPDATED_INPUT is not None:
        lines.append(f"REWRITTEN COMMAND: {_UPDATED_INPUT.get('command', '')}")
    lines.extend(_PENDING_CONTEXT)
    print("\n".join(lines))
    sys.exit(0)


def allow(reason):
    """Allow the in-flight call — exit 0, silently under enforcement.

    Every allow path in `main` funnels through here so `--explain` can report
    WHICH allow fired. Under enforcement this is exactly `sys.exit(0)`; the
    reason string is never printed, so it costs a normal call nothing."""
    apply_zsh_compat()
    if _EXPLAIN_MODE:
        _emit_verdict("ALLOWED", "", "", reason)
    elif _AWAITING_USER_PROJECT_DIR:
        record_awaiting_user(_AWAITING_USER_PROJECT_DIR, _AWAITING_USER_QUESTIONS)
    _deliver_context_on_allow()
    sys.exit(0)


# Set in `main` when the call being judged is an `AskUserQuestion`, so the
# allow verdict — whichever of the many exits it leaves through — records that
# the session is about to park on its user. A refusal never reaches `allow`, so
# a question the preview gate turns away does not stamp the marker.
_AWAITING_USER_PROJECT_DIR = ""
# The `questions` payload of that same `AskUserQuestion`, recorded into the
# marker so a remote orchestrator can read what is being asked, not only that
# something is.
_AWAITING_USER_QUESTIONS = []


def awaiting_user_question_content(questions):
    """The marker's copy of `questions`: only the fields a remote answerer
    needs (`question`, `header`, `options[{label, description}]`,
    `multiSelect`), each coerced to its type so a malformed payload records
    empty strings rather than failing the marker write."""
    content = []
    for question in questions if isinstance(questions, list) else []:
        if not isinstance(question, dict):
            continue
        options = []
        for option in question.get("options") or []:
            option = option if isinstance(option, dict) else {}
            options.append(
                {
                    "label": str(option.get("label") or ""),
                    "description": str(option.get("description") or ""),
                }
            )
        content.append(
            {
                "question": str(question.get("question") or ""),
                "header": str(question.get("header") or ""),
                "options": options,
                "multiSelect": bool(question.get("multiSelect")),
            }
        )
    return content


def awaiting_user_question_id(content, asked_at):
    """A stable id for one asking of `content`: the same payload asked twice
    gets two ids (the stamp differs), so an answer aimed at the first can
    never land on the second."""
    canonical = json.dumps(content, sort_keys=True, ensure_ascii=False) + "|" + asked_at
    return hashlib.sha256(canonical.encode("utf-8")).hexdigest()[:16]


def awaiting_user_marker(questions, asked_at):
    """The awaiting-user marker body. `askedAt` is always present; the
    question content and its id only when there is a structured payload.

    Each recorded question may also carry `"allowsOther": false` when the
    harness's picker offers no free-text "Other" row. Claude's picker always
    offers one, so this hook omits the field and readers default it to true;
    another harness's hook records `false` so a remote "Other" answer is
    refused instead of typed into a picker that has no row for it."""
    marker = {"askedAt": asked_at}
    content = awaiting_user_question_content(questions)
    if content:
        marker["questionId"] = awaiting_user_question_id(content, asked_at)
        marker["questions"] = content
    return marker


def record_awaiting_user(project_dir, questions=None):
    """Record when the session raised a question to its user.

    Two readers want this: this machine's commit-queue liveness beat (which
    tells waiters the truth and, holding the head, gives it up after a while)
    and the plan run schedule's poller (which starts the next scheduled plan
    once the question has outlived its grace). Neither cares whether a
    workflow step is active, and the closing question is asked after
    feature-complete has deleted the step state — so this is written on every
    allowed question, not only inside the step gates. The step hook removes
    the file once the answer arrives. A third reader, `GET /api/agent-question`,
    serves the recorded question content to a remote answerer. Best-effort."""
    try:
        run_dir = os.path.join(project_dir, ".codeyam", "run")
        os.makedirs(run_dir, exist_ok=True)
        asked_at = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
        with open(os.path.join(run_dir, "awaiting-user.json"), "w") as f:
            json.dump(awaiting_user_marker(questions or [], asked_at), f)
    except OSError:
        pass


# The question-copy check, run on the payload the agent is actually sending.
#
# The step guidance tells the agent to run `check-question-copy --structured`
# on its question before asking. That is a request to self-report, so the
# checker graded whichever draft the agent chose to paste: reviewed sessions
# checked a draft, fixed one term, introduced another, and sent the unchecked
# version; or checked the body alone and sent an option naming a file path.
# Scoring `tool_input` here grades the words the user will read.
#
# It bounces each distinct payload AT MOST ONCE. A re-send of the identical
# payload goes through, so a finding the agent judges wrong costs one round
# trip, never a stranded question — the checker's vocabulary has known false
# positives, and a hard gate would teach agents to word around the lint
# instead of for the reader. The `recommended` finding is the exception: it
# is not a wording judgment but "this is yours to decide", so a re-send of a
# choice already told that is refused (`gate_question_copy`). The step hook reads the same file to record
# `bouncedFirst` on the question that finally reaches the user.
QUESTION_COPY_BOUNCE_FILE = "question-copy-bounce.json"
QUESTION_COPY_CHECK_TIMEOUT_S = 3
# Bounded so the file cannot grow without limit across a long-lived project.
QUESTION_COPY_BOUNCE_MAX_SESSIONS = 20
QUESTION_COPY_BOUNCE_MAX_HASHES = 20
QUESTION_COPY_BOUNCE_MAX_RAISED = 100


def question_payload_hash(questions):
    """Stable digest of a question payload: key order never changes it."""
    canonical = json.dumps(questions, sort_keys=True, ensure_ascii=False)
    return hashlib.sha256(canonical.encode("utf-8")).hexdigest()[:16]


def _question_copy_bounce_path(project_dir):
    return os.path.join(project_dir, ".codeyam", "run", QUESTION_COPY_BOUNCE_FILE)


def _load_question_copy_bounces(project_dir):
    try:
        with open(_question_copy_bounce_path(project_dir), "r") as f:
            doc = json.load(f)
        return doc if isinstance(doc, dict) else {}
    except (OSError, ValueError):
        return {}


def question_payload_was_bounced(project_dir, session_id, payload_hash):
    entry = _load_question_copy_bounces(project_dir).get(session_id or "") or {}
    return payload_hash in (entry.get("hashes") or [])


def question_findings_already_raised(project_dir, session_id):
    """The finding keys this session has already been shown, as a set.

    A malformed record reads as "none raised" — the worst case is one more
    bounce for a finding the agent has seen, never a crash."""
    entry = _load_question_copy_bounces(project_dir).get(session_id or "") or {}
    raised = entry.get("raised") if isinstance(entry, dict) else None
    return set(raised) if isinstance(raised, list) else set()


def question_recommended_already_raised(project_dir, session_id):
    """The recommended-subjects this session was already told are its own call.

    Same fail-open rule as `question_findings_already_raised`: a malformed
    record reads as "none", so the worst case is one more advisory bounce."""
    entry = _load_question_copy_bounces(project_dir).get(session_id or "") or {}
    subjects = entry.get("recommendedSubjects") if isinstance(entry, dict) else None
    return set(subjects) if isinstance(subjects, list) else set()


def recommended_subject(question):
    """A stable key for "this choice", taken from its option labels.

    Keyed on the options, not the body, because the body is what an agent
    rewords to clear the other findings: VM-21 cae4881b reworded only a gloss
    and re-sent the same three options. The `(Recommended)` marker and case
    are dropped so moving the marker or re-casing a label is the same choice."""
    labels = sorted(
        re.sub(r"\(recommended\)", "", (label or "").lower()).strip()
        for label in _option_labels(question)
    )
    digest = hashlib.sha256("\x1f".join(labels).encode("utf-8")).hexdigest()[:16]
    return f"rec:{digest}"


def recommended_subjects(questions, keyed):
    """The subjects of every question in `questions` whose findings in
    `keyed` include the `recommended` advisory (key `q<i>:recommended`)."""
    keys = {key for key, _ in keyed}
    return [
        recommended_subject(question)
        for index, question in enumerate(questions)
        if f"q{index}:recommended" in keys
    ]


def next_bounce_record(bounces, key, payload_hash, raised=(), recommended=()):
    """Return `bounces` with `payload_hash` recorded for session `key`.

    Pure, so the caps are testable without a file: the session's hashes are
    de-duplicated and capped to the newest `QUESTION_COPY_BOUNCE_MAX_HASHES`,
    the session is marked `pending`, and it moves to the END of the mapping
    so the oldest sessions are the first evicted once there are more than
    `QUESTION_COPY_BOUNCE_MAX_SESSIONS`. A malformed entry starts over.

    `raised` is the finding keys this bounce showed. They are merged into the
    session's `raised` list (capped to the newest
    `QUESTION_COPY_BOUNCE_MAX_RAISED`), which is what lets a REWORDED draft
    through when every finding it still carries was already shown. The key is
    omitted while the list is empty, so a record without it is unchanged.

    `recommended` is the subjects (`recommended_subject`) this bounce told the
    agent were its own call. They are merged into `recommendedSubjects` the
    same way, and a re-send of any of them is refused, never let through."""
    bounces = dict(bounces)
    entry = bounces.pop(key, None)
    if not isinstance(entry, dict):
        entry = {}
    previous = entry.get("hashes")
    if not isinstance(previous, list):
        previous = []
    hashes = [h for h in previous if h != payload_hash]
    hashes.append(payload_hash)
    record = {"hashes": hashes[-QUESTION_COPY_BOUNCE_MAX_HASHES:], "pending": True}
    merged = _merged_raised(entry.get("raised"), raised)
    if merged:
        record["raised"] = merged
    subjects = _merged_raised(entry.get("recommendedSubjects"), recommended)
    if subjects:
        record["recommendedSubjects"] = subjects
    bounces[key] = record
    while len(bounces) > QUESTION_COPY_BOUNCE_MAX_SESSIONS:
        bounces.pop(next(iter(bounces)))
    return bounces


def _merged_raised(previous, raised):
    """`previous` raised keys with `raised` appended, de-duplicated so a
    re-raised key moves to the newest end, capped to the newest
    `QUESTION_COPY_BOUNCE_MAX_RAISED`. A non-list `previous` starts over."""
    if not isinstance(previous, list):
        previous = []
    merged = [k for k in previous if k not in raised] + list(dict.fromkeys(raised))
    return merged[-QUESTION_COPY_BOUNCE_MAX_RAISED:]


def remember_question_bounce(project_dir, session_id, payload_hash, raised=(), recommended=()):
    """Record that this payload was bounced, so its re-send passes, and which
    findings it showed, so a reworded draft is not shown them again.

    `pending` is what the step hook consumes: the next question this session
    actually asks is logged with `bouncedFirst: true`. Best-effort — a write
    failure means the re-send is bounced once more, never that it is stuck."""
    try:
        bounces = next_bounce_record(
            _load_question_copy_bounces(project_dir),
            session_id or "",
            payload_hash,
            raised,
            recommended,
        )
        path = _question_copy_bounce_path(project_dir)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            json.dump(bounces, f)
    except OSError:
        pass


def _option_position(labels, label):
    """The option's position in the question, or its label when it is not
    found. A finding about an option keys on its POSITION so that rewording
    the label — the very fix the finding asks for — keeps the same key."""
    try:
        return str(list(labels).index(label))
    except ValueError:
        return f"label:{label}"


def _question_copy_keyed_findings(row, labels=()):
    """Render one structured-checker row as `(key, line)` pairs.

    The checker's JSON is the source of truth; this only lays it out. Each
    line names the exact words that were flagged, so the agent can find
    them in the payload it just tried to send. The key is the finding's kind
    plus its STABLE subject — the term for a jargon hit, the option position
    (from `labels`, the question's option labels in order) for an option
    finding — so a reworded draft carrying the same finding has the same
    key, and the gate does not raise it twice."""
    findings = []
    for term in row.get("terms") or []:
        # `blocking: false` is a word the project uses in its own domain
        # ("push a face" in a CAD app): reported by the checker, never bounced.
        # A row from an older binary has no `blocking` key and still bounces.
        if term.get("blocking") is False:
            continue
        # Every un-glossed term in the question is listed in this one bounce,
        # and the line says to gloss in place: swapping a flagged word for
        # another ("merge" -> "main") is what made one question bounce 7 times.
        findings.append((
            f"term:{(term.get('term') or term.get('matched') or '').lower()}",
            f"`{term.get('matched') or term.get('term')}` is stated with no gloss — "
            f"keep the word and add the outcome, e.g. ({term.get('gloss')})",
        ))
    recommended = row.get("recommended")
    if recommended:
        findings.append((
            "recommended",
            recommended.get("guidance") or "an option is marked recommended without saying why",
        ))
    for stake in row.get("stakes") or []:
        kind = stake.get("kind") or ""
        if kind in (QUESTION_OWN_WORK_KIND, QUESTION_READER_TASK_KIND):
            findings.append((f"stakes:{kind}", f"do not ask this — {stake.get('guidance')}"))
            continue
        findings.append((
            f"stakes:{kind}",
            f"names a mechanism and no outcome — {stake.get('guidance')}",
        ))
    unaccompanied = row.get("unaccompanied")
    if unaccompanied:
        excerpt = (unaccompanied.get("marker") or {}).get("excerpt", "")
        findings.append((
            "unaccompanied",
            f"the body carries technical detail (`{excerpt}`) with no plain sentence "
            f"beside it — {unaccompanied.get('guidance')}",
        ))
    for shape in row.get("shapes") or []:
        findings.append((
            f"shape:{shape.get('shape')}:{shape.get('matched')}",
            f"`{shape.get('matched')}` ({shape.get('shape')}) — {shape.get('guidance')}",
        ))
    findings.extend(_option_keyed_findings(row.get("options") or {}, labels))
    for entry in row.get("optionUnaccompanied") or []:
        finding = entry.get("finding") or {}
        excerpt = (finding.get("marker") or {}).get("excerpt", "")
        findings.append((
            f"option-unaccompanied:{_option_position(labels, entry.get('label'))}",
            f'option "{entry.get("label")}" describes itself with technical detail '
            f"(`{excerpt}`) and no plain sentence beside it — {finding.get('guidance')}",
        ))
    return findings


def _option_keyed_findings(options, labels=()):
    """`(key, line)` pairs for the checker's `options` block: options that
    name a mechanism instead of an outcome, and groups of options the reader
    cannot tell apart. Keyed on option positions, never labels."""
    findings = [
        (
            f"option-mechanism:{_option_position(labels, label)}",
            f'option "{label}" says what it operates on, not what happens to the reader',
        )
        for label in options.get("mechanismOptions") or []
    ]
    for group in options.get("indistinguishable") or []:
        positions = sorted(_option_position(labels, label) for label in group)
        findings.append((
            "option-indistinguishable:" + ",".join(positions),
            "options " + " and ".join(f'"{label}"' for label in group)
            + " differ in nothing the reader can weigh",
        ))
    return findings


def run_structured_question_check(project_dir, questions):
    """Run `check-question-copy --structured` over the real payload.

    Returns the checker's rows, or None when the check could not run. Failing
    open is deliberate and matches the step hook's `_flagged_terms`: a missing
    binary, a timeout or unparseable output must never block a question,
    because an unattended run would be stranded on a hook failure rather than
    on anything the agent wrote. No `stderr=STDOUT`: under `--format json` the
    marker lines go to stderr, and merging them is what would break the parse."""
    try:
        proc = subprocess.run(
            [cli_command(), "editor", "check-question-copy", "--structured", "--format", "json"],
            cwd=project_dir,
            input=json.dumps({"questions": questions}).encode("utf-8"),
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            timeout=QUESTION_COPY_CHECK_TIMEOUT_S,
        )
        doc = json.loads(proc.stdout.decode("utf-8", "replace"))
        rows = doc.get("entries")
    except Exception:
        return None
    return rows if isinstance(rows, list) else None


def _option_labels(question):
    """The question's option labels in order, or () for a malformed one."""
    if not isinstance(question, dict):
        return ()
    return tuple(
        (option or {}).get("label") if isinstance(option, dict) else None
        for option in question.get("options") or []
    )


def question_copy_keyed_findings(project_dir, questions):
    """`(key, line)` pairs for the real payload, or [] when the copy is clean
    OR the check could not run (see `run_structured_question_check`). Each
    line is prefixed `Qn:` when the payload asks more than one question, and
    each key with its question's position."""
    rows = run_structured_question_check(project_dir, questions) or []
    findings = []
    for index, row in enumerate(rows):
        prefix = f"Q{index + 1}: " if len(rows) > 1 else ""
        question = questions[index] if index < len(questions) else None
        findings.extend(
            (f"q{index}:{key}", prefix + line)
            for key, line in _question_copy_keyed_findings(row or {}, _option_labels(question))
        )
    return findings


def refuse_recommended_resend(project_dir, session_id, subjects, payload_hash, call):
    """Refuse (exit 2) when any of `subjects` was already told to this session
    as its own call; return otherwise. No escape: an identical re-send is
    refused too, because the finding is not about wording."""
    told = question_recommended_already_raised(project_dir, session_id)
    if not any(subject in told for subject in subjects):
        return
    block(
        project_dir,
        "question-recommended-resend",
        "you were already told this choice is yours to make: a wrong pick can be undone, "
        "and you marked one option Recommended. Asking it again would park the run on a "
        "question you can answer yourself.",
        "take the Recommended option, do the work, and tell the user in one line what you "
        "chose and how to undo it. Do not ask. If the choice genuinely cannot be undone, "
        "say so in the question body and drop the (Recommended) marker.",
        detail=payload_hash,
        evidence=f"payload {payload_hash}; bounce record at {_question_copy_bounce_path(project_dir)}",
        call=call,
        count_rule=False,
    )


# The checker's `kind` for a question that asks the reader to judge the
# agent's own work (`question_own_work::OWN_WORK_KIND`). On 2026-12-01 four
# fleet agents asked a user with no context to move their own test limits,
# skip their own tests, or choose whether they kept working — the advisory
# finding named the shape and none of them stopped. So this one finding is
# refused outright, with no re-send escape.
QUESTION_OWN_WORK_KIND = "judges-own-work"


def refuse_own_work_question(project_dir, keyed, payload_hash, call):
    """Refuse (exit 2) a question carrying the own-work finding; return
    otherwise. No escape: an identical re-send is refused too, because the
    finding is about who owns the decision, not about wording."""
    _refuse_stakes_kind(
        project_dir,
        keyed,
        QUESTION_OWN_WORK_KIND,
        "this question asks the user to judge your own work — a test threshold, a "
        "skipped test, or whether you keep working. They do not have the measurements "
        "or the history to answer it:",
        "do not ask. Keep working while progress is possible. If a required value "
        "truly cannot be met, ask ONE question about the requirement itself: state the "
        "plan's value, what you measured, and what you tried, and ask whether the "
        "product can accept that. Anything else, decide it and report what you chose.",
        payload_hash,
        call,
    )


def _refuse_stakes_kind(project_dir, keyed, kind, reason, fix, payload_hash, call):
    """Refuse (exit 2) under rule `question-<kind>` when any keyed finding is
    the `stakes` finding `kind`, listing each one under `reason`; return
    otherwise. Never counted toward the re-send escape: these kinds have none."""
    lines = [line for key, line in keyed if key.endswith(f":stakes:{kind}")]
    if not lines:
        return
    block(
        project_dir,
        f"question-{kind}",
        reason + "\n" + "\n".join(f"  - {line}" for line in lines),
        fix,
        detail=payload_hash,
        evidence=f"payload {payload_hash}",
        call=call,
        count_rule=False,
    )


# The checker's `kind` for an option that hands the reader a developer task —
# editing harness settings, granting a permission, or typing a command
# (`question_reader_task::READER_TASK_KIND`). On 2026-12-03 (VM20 29f78620)
# such a question was reworded around the flagged tokens, went through on
# its third send, and the run sat 2h41m on it. The checker drops this kind
# for a reader recorded as `technical`, so whenever it arrives here it is
# refused outright, with no re-send escape.
QUESTION_READER_TASK_KIND = "hands-reader-a-technical-act"


def refuse_reader_task_question(project_dir, keyed, payload_hash, call):
    """Refuse (exit 2) a question carrying the reader-task finding; return
    otherwise. No escape: rewording cannot make a developer task something a
    plain reader can do."""
    _refuse_stakes_kind(
        project_dir,
        keyed,
        QUESTION_READER_TASK_KIND,
        "this question asks the user to do a developer task — change a settings file, "
        "grant a permission, or type a command. They cannot do it:",
        "do not ask. Run the operation yourself through an editor command. If a human "
        "truly must act (an operator, not this user), say what they must do in one plain "
        "sentence and end the turn with no question — you are resumed when it clears.",
        payload_hash,
        call,
    )


def gate_question_copy(project_dir, session_id, questions, call):
    """Bounce a question whose real payload has copy findings the session has
    not already been shown.

    Two escapes, both per session. An identical re-send passes (its hash was
    bounced). And a REWORDED draft passes when every finding it still carries
    was already raised: the agent has seen that finding and judged it, and
    bouncing it again on every reword is what made one closing question cost
    three round trips. A draft with any NEW finding still bounces, listing only
    the new ones.

    The one finding with NO escape is `recommended`: the checker only raises
    it where a wrong pick can be undone and the question is not one a gate
    requires the user to answer (the test-expectation gate and the approval
    gates are exempt in the checker). Once the session has been told a choice
    is its own call, re-sending that choice — unchanged or reworded — is
    refused. VM-21 cae4881b re-sent one twice and the run stalled 4h16m on it."""
    if not questions:
        return
    payload_hash = question_payload_hash(questions)
    keyed = question_copy_keyed_findings(project_dir, questions)
    refuse_own_work_question(project_dir, keyed, payload_hash, call)
    refuse_reader_task_question(project_dir, keyed, payload_hash, call)
    subjects = recommended_subjects(questions, keyed)
    refuse_recommended_resend(project_dir, session_id, subjects, payload_hash, call)
    if question_payload_was_bounced(project_dir, session_id, payload_hash):
        return
    if not keyed:
        return
    raised = question_findings_already_raised(project_dir, session_id)
    findings = [line for key, line in keyed if key not in raised]
    if not findings:
        return
    remember_question_bounce(
        project_dir, session_id, payload_hash, [key for key, _ in keyed], subjects
    )
    block(
        project_dir,
        "question-copy",
        f"this question's copy has {len(findings)} finding(s), checked on the exact "
        f"payload you are sending (body, header, every option label and description):\n"
        + "\n".join(f"  - {line}" for line in findings),
        "fix those words and send the revised question. If a finding is wrong, send the "
        "SAME question again unchanged — each payload is bounced at most once, so the "
        "re-send goes through. A finding is raised once per session: a reworded question "
        "is bounced again only for a finding it has not been shown yet. The exception is a "
        "finding that says the choice is yours to make: decide it and report it, because "
        "re-sending that choice is refused.",
        detail=payload_hash,
        evidence=f"payload {payload_hash}; bounce record at {_question_copy_bounce_path(project_dir)}",
        call=call,
        count_rule=False,
    )


# A waived check-in's body says "REPORT, DO NOT ASK". Claude obeyed the text;
# a Gemini agent asked anyway through its question tool and parked an
# unattended scheduled run on a question nobody was watching. The verdict is
# the CLI's (`check-in-status --format json`), resolved by the same rule that
# renders the waived body, so the refusal and the step text cannot disagree.
WAIVED_QUESTION_CHECK_TIMEOUT_S = 5


def read_waived_question_verdict(project_dir, slug):
    """`(questions_waived, exception_open, next_action)` for `slug`, or None
    when the verdict could not be read. None fails OPEN: a waived run that asks
    is today's behaviour, while a hook bug refusing every question would be
    worse. `next_action` is the CLI's per-slug `waivedNextAction` (at `push`,
    run the push rather than advance past it), or None from an older binary."""
    try:
        proc = subprocess.run(
            [cli_command(), "editor", "check-in-status", "--slug", slug, "--format", "json"],
            cwd=project_dir,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            timeout=WAIVED_QUESTION_CHECK_TIMEOUT_S,
        )
        if proc.returncode != 0:
            return None
        doc = json.loads(proc.stdout.decode("utf-8", "replace"))
    except Exception:
        return None
    if not isinstance(doc, dict):
        return None
    waived = doc.get("questionsWaived")
    exception_open = doc.get("testExpectationExceptionOpen")
    if not isinstance(waived, bool) or not isinstance(exception_open, bool):
        return None
    next_action = doc.get("waivedNextAction")
    if not isinstance(next_action, str) or not next_action.strip():
        next_action = None
    return waived, exception_open, next_action


def gate_waived_check_in_question(project_dir, slug, call):
    """Refuse a question at a check-in the user waived, unless the review
    check-in's changed-test-expectation question is still owed."""
    if not slug:
        return
    verdict = read_waived_question_verdict(project_dir, slug)
    if verdict is None:
        return
    questions_waived, exception_open, next_action = verdict
    if not questions_waived or exception_open:
        return
    cli = cli_command()
    block(
        project_dir,
        "waived-check-in-question",
        f"this check-in ({slug}) is waived — the user turned approvals off for this "
        f"work, so nobody is there to answer a question and the run would stall on it.",
        next_action
        or f"report the step's results to the user as a statement (no question), then run "
        f"`{cli} editor advance` in this same turn.",
        reference=f"`{cli} editor check-in-status --slug {slug}` shows the waiver.",
        detail=slug,
        evidence=f"check-in-status --slug {slug}: questionsWaived=true, "
        f"testExpectationExceptionOpen=false",
        call=call,
    )


def notice(rule, message):
    """Queue a pointer for the call and FALL THROUGH — never exit.

    For a call that may be safe but costs the caller something they should
    know about. It is deliberately NOT a verdict: it used to exit 0 on the
    spot, and because the notices run before the step-scoped gates, any
    compound that tripped one skipped every gate below it —
    `refresh-tests && cargo test` sailed past the test-run gate at `commit`
    while a bare `cargo test` was refused. A notice must never answer for a
    gate, so it rides on whichever verdict the run reaches instead: as
    `additionalContext` on an allow, beside the refusal on a block.

    Not stderr: on an exit-0 PreToolUse hook stderr reaches only the debug
    log, so every notice printed there was invisible to the model and the user
    alike. And no `permissionDecision` in the document: an exit-0 hook that
    prints one would also be *granting* permission for the call, which is a
    much bigger claim than "here is a pointer" and would silently bypass a
    prompt the user might otherwise see."""
    _PENDING_CONTEXT.append(f"NOTICE ({rule}): {message}" if _EXPLAIN_MODE else message)


def block(
    project_dir,
    rule,
    reason,
    next_action,
    reference="",
    detail="",
    evidence="",
    call="",
    count_rule=True,
    refused_path="",
):
    """Emit a phase-gate refusal on the two-line contract and exit 2.

    Every refusal this hook emits goes through here, which is what makes
    `BLOCKED:` / `Next valid action:` an enforced contract rather than a
    documented convention — a new gate cannot ship without a recovery,
    because there is no other way to refuse. `reference` carries material
    the agent may want AFTER it knows what to do (the list of permitted
    slugs, the rationale); it never substitutes for `next_action`.

    `evidence` states what the hook actually OBSERVED — the resolved
    project dir, the file it consulted, expected versus found. It changes
    no verdict. Without it the only way to debug a refusal is to read this
    source, which is what agents did: one spent ~10 tool calls grepping
    this file to discover its own cwd had drifted, a fact the refusal held
    and did not print.

    The repeat fingerprint is `rule` + `detail` + the actual `call` + the
    evidence. Including the call is what stops three DIFFERENT commands
    refused under one rule from escalating to "this exact call was refused
    before" — a false statement that punished an agent for varying its
    approach. Including the evidence resets the counter when the consulted
    state genuinely changed, so a corrective action is no longer scolded as
    a repeat.

    The reason carries a leading `guardrail, not a breakage —` clause because
    the agent is not the only reader. Every one of these refusals is rendered
    into the client's Build tab in red, and a bare `BLOCKED: this pipes a
    gating command into a filter` reads to a watching human as the system
    falling over, when it is in fact the system doing precisely its job. On
    the sessions that were measured, 13 of 71 red results were guardrails
    working exactly as designed. The clause is deliberately INSIDE the reason
    rather than on a line above it, so the `BLOCKED: ` first-token contract
    that agents and `is_recovery_contract` grep for is left untouched.

    The text is laid out by `refusal_text` — action first, evidence last,
    and a repeat collapsed to two lines; see there for why.

    `count_rule=False` keeps the refusal out of the per-rule tally, so it can
    never render the RECURRING GUARDRAIL tier. That tier calls a rule "a known
    recurring trap" whose next valid action is "the canonical path" — true
    for a hard gate, false for an advisory whose escape is "re-send if the
    finding is wrong". On the question-copy bounce it pushed agents to reword
    rather than to judge. The exact-call tier still applies.

    `refused_path` records which file the refusal protected, on the log entry
    (see `_record_refusal`); it changes nothing in the message.
    """
    if _EXPLAIN_MODE:
        _emit_verdict(
            "BLOCKED", rule, detail, refusal_text(reason, next_action, reference, evidence)
        )
    count, rule_count = _record_refusal(
        project_dir,
        "\x00".join((rule, detail, call, evidence)),
        rule if count_rule else None,
        refused_path=refused_path or None,
    )
    # The leading newline is for the harness, which prints
    # `PreToolUse:<Tool> hook error: [<the hook's whole shell command>]: `
    # immediately before this text. Without it the action is glued to the
    # end of ~130 characters of plumbing; with it, the action starts a line.
    text = allow_context_message(
        [
            refusal_text(reason, next_action, reference, evidence, count, rule_count),
            *_PENDING_CONTEXT,
            _UNFINISHED_WARNING,
        ]
    )
    print("\n" + text, file=sys.stderr)
    sys.exit(2)


def refusal_text(reason, next_action, reference="", evidence="", count=1, rule_count=1):
    """The refusal as the agent reads it: recovery first, evidence last.

    The harness prefix is the one part of the line the hook cannot control,
    so the hook's own FIRST words are the instruction. The order used to be
    reassurance, cause, action, evidence — and with the action sandwiched,
    agents re-issued the identical refused `Edit` four times in a row at
    `present-live` before reading far enough to run `editor change`, which
    the very first refusal had named.

    A repeat (`count >= 2`) is REPLACED, not prepended to: the action plus a
    one-line `BLOCKED: ALREADY REFUSED …`, with no cause, evidence, or
    reference. The full form was already printed once and nothing has
    changed since (the fingerprint includes the evidence), so re-printing it
    only re-buries the one line that matters under the same wall.

    Both lines of the `BLOCKED:` / `Next valid action:` contract are present
    in both shapes; only their order differs from the CLI's, because a CLI
    error is read from the top of a terminal and this one is read after a
    prefix that eats the first line's attention.
    """
    action = f"Next valid action: {next_action}"
    notice = _repeat_notice(count, rule_count)
    if count >= 2:
        return f"{action}\nBLOCKED: {notice.rstrip()}"
    lines = [action, f"BLOCKED: guardrail, not a breakage — {reason}"]
    if notice:
        lines.append(notice.rstrip())
    if reference:
        lines.append(reference)
    if evidence:
        lines.append(f"Evidence: {evidence}")
    return "\n".join(lines)


def resolved_context(project_dir, consulted=""):
    """The evidence prefix every gate can state: where the hook thinks the
    project is, and which file it read to decide.

    `project_dir` falls back to `os.getcwd()` when `CLAUDE_PROJECT_DIR` is
    unset, so a session whose cwd drifted gets judged against the wrong repo
    and never learns why. Printing it makes that one-line obvious."""
    source = "CLAUDE_PROJECT_DIR" if os.environ.get("CLAUDE_PROJECT_DIR") else "os.getcwd()"
    parts = [f"project dir {project_dir} (from {source})"]
    if consulted:
        parts.append(f"consulted {consulted}")
    return "; ".join(parts)


def _test_run_block_message(state, slug, info, project_dir=None, at_edit_slug=False):
    """Word the test-run block for `slug` from its phase kind.

    Returns a `(reason, next_action)` pair for `block`, which owns the
    two-line rendering. Returning the parts rather than a finished string
    is what keeps this gate on the same contract as every other one.

    `info` is the slug's `noTestSlugs` entry, or None when the cache
    predates that projection (or dropped the entry as malformed).

    Sixteen phases declare `test_scope: none`, but only five of them —
    plan / confirm / prepare / prototype / demo — are actually pre-Demo. The
    rest (final-presentation, journal, pre-commit-sync, commit, push,
    feature-complete) sit AFTER every test-running phase, so telling an
    agent there that hardening "starts at Deconstruct" and to run tests at
    `*-extract-tdd` names a step it has already passed and cannot reach
    without `editor change`. The block is right at both; only the
    explanation and the named recovery differ.

    A post-hardening block while a rebase or merge is paused gets its own
    recovery. The agent there has just hand-resolved a conflict and wants to
    test it; "advance" would leave the rebase open, and no test run is owed
    by the agent at all — finishing the sync runs the partitions owning every
    hand-resolved file (`conflict_resolution_owed_run.rs`), in every mode."""
    where = _slug_label(state, slug)
    if not info or info.get("kind") != "post-hardening":
        # Pre-Demo, or no projection to judge by. This wording is accurate
        # where it applies, and it is the status-quo degrade where the cache
        # cannot say.
        return (
            f"test runs are not allowed at {where} "
            f"(pre-Demo, test_scope: none). The Plan→Demo stretch is for building "
            f"fast and getting working functionality in front of the user — "
            f"hardening (tests, extraction, glossary) starts at Deconstruct.",
            "keep building — run tests at "
            "`ui-extract-tdd` / `backend-extract-tdd`.",
        )
    if project_dir and merge_in_progress(project_dir):
        return (
            f"test runs are not allowed at {where} (test_scope: none), and "
            f"none is needed: a rebase is in progress, and when the sync "
            f"finishes it runs the tests of the partitions that own every file "
            f"you resolved by hand. A compile check (e.g. a build or type "
            f"check) is not a test run and is allowed, and so is a "
            f"seconds-long `{cli_command()} editor refresh-tests --test <key>` "
            f"check of one test.",
            f"`{cli_command()} editor pre-commit-sync --continue-rebase` — it "
            f"finishes the rebase and runs those owed tests.",
        )
    next_slug = info.get("nextTestRunSlug")
    if slug in _TEST_GATING_SLUGS:
        # The sync or push itself refuses on a red test, so "advance" would
        # name a step that refuses the same red (VM21 737763df). The targeted
        # check is the seconds-long way to judge a fix; the step's own re-run
        # is what discharges the gate.
        recovery = (
            f"`{cli_command()} editor refresh-tests --test <the failing test>` "
            f"to check a fix in seconds; then re-run `{cli_command()} editor "
            f"{slug}`, which re-checks the whole partition."
        )
    elif next_slug:
        recovery = (
            f"advance to `{next_slug}` — the next step in this mode where "
            f"test runs are in scope."
        )
    else:
        recovery = (
            "advance — no test-running step remains in this mode, so there is "
            "nowhere left to re-run this."
        )
    file_clause = _file_narrowed_clause(slug, at_edit_slug)
    return (
        f"test runs are not allowed at {where} "
        f"(test_scope: none). The hardening phases already ran the tests; this "
        f"step is a presentation / commit gate, where a test run is out of "
        f"scope. Two narrowed runs are allowed here: `{cli_command()} editor "
        f"refresh-tests --test <key>` to check one failing test, and "
        f"`{cli_command()} editor refresh-tests --partition <name>`, a "
        f"stale-partition refusal's own recovery.{file_clause}",
        recovery,
    )


# Post-hardening slugs whose own command refuses on a red test. A test-run
# refusal there must never recommend `advance`: the step being advanced from
# is the one refusing.
_TEST_GATING_SLUGS = ("pre-commit-sync", "push")

# Post-hardening slugs where a `--file`-narrowed `refresh-tests` is also
# admitted. The deferred-commit push refusal
# (`deferred_push_commits.rs::refusal_next_action`) names per-file runs, and
# refusing them verbatim forced a hand translation to `--partition`, which
# widened a few-file run to a 30k-test partition (~10 min). It fires only at
# push, so the `--file` admission stays there.
_FILE_NARROWED_SLUGS = ("push",)


def _file_narrowed_clause(slug, at_edit_slug):
    """The test-run refusal's sentence naming which wider narrowed run `slug`
    admits: `--file` at push, `--file` and `--owed` at a post-hardening slug
    that allows edits (the Review check-in), and none (the empty string)
    everywhere else."""
    if slug in _FILE_NARROWED_SLUGS:
        return (
            f" At push, `{cli_command()} editor refresh-tests --file <path>` — the "
            f"deferred-commit push refusal's own recovery — is allowed too."
        )
    if at_edit_slug:
        return (
            f" This step allows edits, so `{cli_command()} editor refresh-tests "
            f"--file <path>` and `{cli_command()} editor refresh-tests --owed` — "
            f"the owed-test recoveries leaving this step names — are allowed too."
        )
    return ""


def _is_refresh_tests(tokens):
    """True when the tokenized segment `tokens` runs codeyam's own
    `refresh-tests` verb."""
    return bool(
        tokens
        and _program_name(tokens[0]) in _CODEYAM_CLIS
        and _codeyam_verb(tokens[1:]) == "refresh-tests"
    )


def is_narrowed_refresh_only(command, project_dir, allow_file=False, allow_owed=False):
    """True when every test run in `command` is codeyam's own `refresh-tests`
    narrowed by at least one `--partition` or `--test` (or `--file`, when
    `allow_file`; or `--owed`, when `allow_owed`) — the exact recoveries a
    stale-partition refusal, a red owed run, the deferred-commit push refusal
    and the Review advance's owed-test refusal print — and nothing else.

    `--partition` is what `commit --out-of-workflow` names when the commit's
    partitions are stale, and it fires at the commit and push slugs. Refusing
    it there left a refusal whose only named way out was itself refused, and
    the observed escape was stepping the workflow back to Glossary to run it.
    `--test <key>` is the seconds-long check a red at pre-commit-sync / push
    names (`retry_action_because`, `proof_command`); refusing it cost VM13
    a4d95432 two extra 9–11 minute syncs and sent VM21 737763df to raw
    `cargo test`. Neither discharges a gate on its own — the sync or push
    still re-checks the whole partition. A whole-suite or `--changed` run, a
    raw runner, or a mixed compound stays a test run and stays blocked."""
    saw_refresh = False
    for segment in _split_commands(command):
        try:
            tokens = shlex.split(segment, posix=True)
        except ValueError:
            return False
        if not (
            _runs_tests(tokens)
            or _invokes_configured_script(tokens, project_dir)
            or _shell_c_payload(tokens)
        ):
            continue
        is_refresh = _is_refresh_tests(tokens)
        flags = (
            ("--partition", "--test")
            + (("--file",) if allow_file else ())
            + (("--owed",) if allow_owed else ())
        )
        is_narrowed = any(
            tok in flags or tok.startswith(tuple(f"{f}=" for f in flags))
            for tok in tokens
        )
        if not (is_refresh and is_narrowed):
            return False
        saw_refresh = True
    return saw_refresh


def _preview_hint(mode, project_dir):
    """Hint shown when AskUserQuestion is blocked for missing preview.

    Backend mode never has a live preview — point at the results
    panel instead. UI mode points at `editor preview` with the
    user-configured default screen size."""
    cli = cli_command()
    if mode == "backend":
        return f"{cli} editor show-results"
    default_dim = "Desktop"
    editor_config_path = os.path.join(project_dir, ".codeyam", "editor.json")
    try:
        with open(editor_config_path, "r") as f:
            cfg = json.load(f)
        default_dim = cfg.get("defaultScreenSize", "Desktop")
    except Exception:
        pass
    return f'{cli} editor preview \'{{"dimension":"{default_dim}"}}\''


# Stack-agnostic raw test runners, matched by TOKEN SHAPE rather than by a
# regex over the raw command string, so a runner NAME is only a test run when
# it names the program actually being run. A runner name inside a quoted
# argument is data: `editor change "Fix: missing pytest in the VM image"`,
# `git commit -m "add pytest coverage"`, and `python3 -c "print('refresh-tests')"`
# all mention a runner without invoking one, and a whole-string matcher refused
# every one of them. This is the same command-position discipline
# `_has_inplace_editor` and `_uses_pcre_grep` use — see `_in_command_position`
# and `_split_commands`, defined with the scripted-rewrite guard below.
#
# Runners invoked by bare name: `pytest tests/`, `jest`, `vitest run`.
_TEST_RUNNER_PROGRAMS = frozenset(("pytest", "jest", "vitest"))
# Runners that are a program plus a subcommand — `cargo build` is not a test
# run, `cargo test` is.
_TEST_RUNNER_SUBCOMMANDS = {
    "cargo": frozenset(("test", "nextest")),
    "go": frozenset(("test",)),
}
# `python3 -m pytest` — the module names the runner, not the interpreter. Any
# `python`/`python3`/`python3.12` spelling counts.
_PYTHON_INTERPRETER = re.compile(r"^python[0-9.]*$")
# `refresh-tests` is codeyam's own test command — the one the workflow actually
# uses — and is always a test run when it is the CLI's VERB. As an argument to
# some other verb it is a feature title or a search string, not a run.
_CODEYAM_CLIS = frozenset(("codeyam-editor", "codeyam-editor-dev"))
_CODEYAM_TEST_VERBS = frozenset(("refresh-tests",))
# Shells that run a script named as their argument, so a configured test script
# reached through one is still an invocation of it.
_SCRIPT_INTERPRETERS = frozenset(("bash", "sh", "zsh", "ksh", "dash"))

# The builtins that run a script file in the CURRENT shell. Sourcing is a script
# run like any other: VM 15 08c64753 ran a refused script by sourcing it.
_SOURCE_BUILTINS = frozenset((".", "source"))

# The language a script executed by path (`./x.py`) is scanned in. Anything
# else — `.sh`, `.bash`, no extension — is read as shell.
_SCRIPT_EXTENSION_LANGS = {".py": "py", ".js": "js", ".mjs": "js", ".cjs": "js"}


def _configured_test_scripts(project_dir):
    """Project-specific test-runner SCRIPT invocations derived from
    `testRunners[].command` in editor.json — e.g. `bash scripts/run-shell-tests.sh`.

    Lets the gate catch a raw run of the project's OWN test script, not just
    the stack-agnostic runners above, so the gate is config-aware rather than a
    fixed hardcoded list. Only tokens that look like a script path (`scripts/…`
    or ending in `.sh`) are lifted — that deliberately skips a bare interpreter
    like `python3` in `python3 -m pytest`, which `_test_runner_index` already
    covers and which would over-block if treated as a runner."""
    cfg_path = os.path.join(project_dir, ".codeyam", "editor.json")
    scripts = []
    try:
        with open(cfg_path) as f:
            cfg = json.load(f)
    except Exception:
        return scripts
    for runner in cfg.get("testRunners", []) or []:
        cmd = runner.get("command", "") if isinstance(runner, dict) else ""
        for tok in cmd.split():
            if tok.startswith("scripts/") or tok.endswith(".sh"):
                scripts.append(tok)
    return scripts


def _leading_operand(tokens):
    """The first token that is a subcommand rather than an option — the `test`
    in `cargo +nightly test -p codeyam-types`. None when there is none."""
    for tok in tokens:
        if tok.startswith("-") or tok.startswith("+"):
            continue
        return tok
    return None


def _module_target(tokens):
    """The module an interpreter's `-m` flag runs — `pytest` in
    `python3 -m pytest tests/`. None when there is no `-m`."""
    for index, tok in enumerate(tokens):
        if tok == "-m" and index + 1 < len(tokens):
            return tokens[index + 1]
    return None


def _codeyam_verb(tokens):
    """The subcommand verb of a codeyam CLI invocation, skipping options and the
    `editor` subcommand group — `refresh-tests` in `codeyam-editor editor
    refresh-tests --changed`, but `change` in `codeyam-editor editor change
    "Fix: missing pytest in the VM image"`. None when there is no verb."""
    for tok in tokens:
        if tok.startswith("-") or tok == "editor":
            continue
        return tok
    return None


def _test_runner_index(tokens):
    """The index of the program in command position of one already-split command
    that is a test runner, in any of the shapes a runner is actually invoked
    through: bare name, program + subcommand, interpreter + module, or codeyam
    CLI verb. None when no runner is invoked.

    Blind to quoted text by construction — `shlex` has already collapsed each
    quoted region into a single token, so a runner name inside a feature title,
    a commit message, or a string literal can never be the program."""
    for index, tok in enumerate(tokens):
        if not _in_command_position(tokens, index):
            continue
        program = _program_name(tok)
        rest = tokens[index + 1:]
        if program in _TEST_RUNNER_PROGRAMS:
            return index
        if _leading_operand(rest) in _TEST_RUNNER_SUBCOMMANDS.get(program, ()):
            return index
        if _PYTHON_INTERPRETER.match(program) and _module_target(rest) in _TEST_RUNNER_PROGRAMS:
            return index
        if program in _CODEYAM_CLIS and _codeyam_verb(rest) in _CODEYAM_TEST_VERBS:
            return index
    return None


# Flags that make any recognized runner print and exit without running a test.
# A closed list on purpose: `cargo test --no-run` compiles the whole test binary
# (the cost the pre-Demo gate exists to defer) and `pytest --collect-only`
# imports every test module, so neither is here.
_NON_EXECUTING_RUNNER_FLAGS = frozenset(("--help", "-h", "--version"))


def _is_non_executing_runner_call(tokens, runner_index):
    """True when the runner at `tokens[runner_index]` is asked only to print —
    `--help` / `-h` / `--version`, or `refresh-tests --dry-run` (clap rejects
    that flag without `--owed`, and `--owed --dry-run` lists the owed set
    without running it).

    Only the runner's OWN arguments count: everything after a `--` is handed to
    the test binary, so `cargo test -- --help` still compiles the binary and is
    still a run."""
    args = tokens[runner_index + 1:]
    if "--" in args:
        args = args[:args.index("--")]
    if any(arg in _NON_EXECUTING_RUNNER_FLAGS for arg in args):
        return True
    program = _program_name(tokens[runner_index])
    return (
        program in _CODEYAM_CLIS
        and _codeyam_verb(args) == "refresh-tests"
        and "--dry-run" in args
    )


def _runs_tests(tokens):
    """True when one already-split command invokes a test runner AND asks it to
    run tests — a help, version, or dry-run call invokes the runner but runs
    nothing, which is how an agent checks a flag it just built."""
    index = _test_runner_index(tokens)
    return index is not None and not _is_non_executing_runner_call(tokens, index)


def _shell_c_payload(tokens):
    """The command string a shell is asked to run — `pytest tests/` in
    `bash -c "pytest tests/"`. None when this is not a `-c` invocation.

    Tokenizing alone would read that payload as one opaque argument and let a
    real test run through, so the payload is re-scanned as a command in its own
    right. This is the one place a quoted string IS an invocation."""
    for index, tok in enumerate(tokens):
        if _program_name(tok) not in _SCRIPT_INTERPRETERS:
            continue
        if not _in_command_position(tokens, index):
            continue
        rest = tokens[index + 1:]
        for offset, arg in enumerate(rest):
            if arg == "-c" and offset + 1 < len(rest):
                return rest[offset + 1]
    return None


def _program_name(token):
    """A token reduced to the name it is compared on, so a path-qualified
    invocation matches its bare spelling — `/usr/bin/pytest` is `pytest`, and a
    configured `scripts/run-shell-tests.sh` matches `./scripts/run-shell-tests.sh`."""
    return token.rsplit("/", 1)[-1]


def _invokes_configured_script(tokens, project_dir):
    """True when one of the project's configured test scripts is what this
    command runs — in command position (`./scripts/run-shell-tests.sh`) or as the
    script argument of a shell (`bash scripts/run-shell-tests.sh`) or of `.` /
    `source`.

    Comparing whole tokens is what keeps `git commit -m "fixes
    scripts/run-shell-tests.sh"` allowed: a quoted message is one token, and one
    token is never equal to the script path inside it. The shell must itself be
    in command position: VM 4 c8d1c6d8's `grep -n bash scripts/run-shell-tests.sh`
    names `bash` only as a search term, and was refused as a test run."""
    scripts = {_program_name(s) for s in _configured_test_scripts(project_dir)}
    if not scripts:
        return False
    for index, tok in enumerate(tokens):
        if _program_name(tok) not in scripts:
            continue
        if _in_command_position(tokens, index) or _runs_as_script_argument(tokens, index):
            return True
    return False


def _runs_as_script_argument(tokens, index):
    """True when `tokens[index]` is the script a shell or `.`/`source` directly
    before it runs — and that runner is itself in command position, so
    `grep -n bash x.sh` (where `bash` is a search term) is not a run of x.sh."""
    if index == 0:
        return False
    runner = tokens[index - 1]
    if _program_name(runner) not in _SCRIPT_INTERPRETERS and runner not in _SOURCE_BUILTINS:
        return False
    return _in_command_position(tokens, index - 1)


def is_test_run_command(command, project_dir):
    """True when `command` invokes a test run — a common raw runner, codeyam's
    own `refresh-tests`, or the project's configured test script — False when
    it provably does not, and None when a stage cannot be tokenized.

    Scoped to one command at a time, so a runner in one segment says nothing
    about the next. The caller fails closed on None, so a malformed quote is
    never an evasion path — the same contract `_uses_pcre_grep` carries, and
    split from True for the same reason: an apostrophe in a heredoc comment
    used to be refused as a "test run" it never contained."""
    undecidable = False
    for segment in _split_commands(command):
        try:
            tokens = shlex.split(segment, posix=True)
        except ValueError:
            undecidable = True
            continue
        if _runs_tests(tokens):
            return True
        if _invokes_configured_script(tokens, project_dir):
            return True
        payload = _shell_c_payload(tokens)
        if payload is not None:
            nested = is_test_run_command(payload, project_dir)
            if nested:
                return True
            undecidable = undecidable or nested is None
    return None if undecidable else False


# --- Scripted source-rewrite guard -----------------------------------------
#
# CLAUDE.md bans machine-rewriting tracked source ("never a `python`/regex/
# brace-matching find-and-replace … such scripts parse the language with the
# wrong grammar and self-match the code they just generated"). Documentation
# alone did not hold, so this guard turns the guideline into a refusal that
# names the sanctioned alternatives.
#
# The signature is the SHAPE, not the interpreter: a shell command that both
# computes a text transform in-process AND lands it on a git-tracked source
# file. Inspecting JSON state, running a committed script, and writing to a
# temp/untracked path all stay allowed.

# Suffixes whose files a reviewer reads as a diff, and which must therefore be
# edited with the Edit tool rather than machine-rewritten. Deliberately broad
# and additive across stacks: a language absent from this list is simply not
# guarded, so an unlisted extension degrades to "allow", never to a spurious
# block. `.json` is omitted on purpose — rewriting JSON through a parser is
# structurally sound and is how config edits are legitimately scripted.
SOURCE_SUFFIXES = (
    ".rs", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".py", ".rb", ".go",
    ".java", ".kt", ".swift", ".m", ".mm", ".c", ".h", ".cc", ".cpp", ".hpp",
    ".cs", ".php", ".ex", ".exs", ".sh", ".bash", ".zsh", ".ps1", ".sql",
    ".svelte", ".vue", ".astro", ".css", ".scss", ".html", ".md", ".toml",
    ".yaml", ".yml", ".dart",
)

# Bound the git query so a pathological command cannot spawn a huge argv.
_MAX_PATH_CANDIDATES = 40

# A pathspec we are willing to hand to `git ls-files`. Excludes whitespace and
# `:` (git's pathspec-magic prefix) so an odd token cannot change git's parse.
_PATHSPEC_SAFE = re.compile(r"^[A-Za-z0-9_./*+-]+$")

_OPEN_CALL = re.compile(r"\bopen\s*\(")
# `Path("x").write_text(` yields its literal; a bare `p.write_text(` does not.
_WRITE_TEXT = re.compile(
    r"""(?:Path\s*\(\s*(?P<q>['"])(?P<path>[^'"]+)(?P=q)\s*\)\s*)?\.write_(?:text|bytes)\s*\("""
)
_NODE_WRITE = re.compile(
    r"""writeFile(?:Sync)?\s*\(\s*(?:(?P<q>['"`])(?P<path>[^'"`]+)(?P=q))?"""
)
# `> path` / `>> path`, but not the fd forms (`2>&1`, `>&2`).
_SHELL_REDIRECT = re.compile(r"""(?<![0-9&])>>?\s*(?P<path>[^\s;|&<>()'"]+)""")
# Anything shaped like a path with an extension, wherever it appears. Matching
# the shape directly rather than tokenizing by quotes or whitespace is what
# makes the fallback survive nested quoting — a one-liner like
# `python3 -c "p = 'src/lib.rs'; …"` yields no clean quoted or whitespace token,
# because the inner quotes interleave with the outer ones.
_PATHLIKE = re.compile(r"/?[A-Za-z0-9_][A-Za-z0-9_./*+-]*\.[A-Za-z0-9]+")
# An in-place flag for sed/perl: `-i`, `-i.bak`, `-pi`, `--in-place`. The
# pre-`i` letter class excludes `e`/`E`/`I` so perl's `-Ilib` (a library path,
# not an in-place edit) does not false-match.
_INPLACE_FLAG = re.compile(r"^(?:--in-place(?:=.*)?|-[a-df-hj-zA-DF-HJ-Z0-9]*i.*)$")
# Unquoted characters that end one command and begin another. `||` and `&&` are
# runs of these, so splitting per-character yields an empty middle segment that
# is simply dropped. `(`/`)`/backtick are boundaries too, so a subshell or a
# command substitution is scanned as its own command rather than as an argument.
_COMMAND_SEPARATORS = ";|&\n()`"
# Tokens that may precede a program without changing which program runs, so an
# in-place edit reached through one is still an in-place edit. `find … -exec sed
# -i … {} \;` and `xargs sed -i …` are the most natural ways to rewrite a tree
# in bulk; requiring `sed` to be literally first would have unblocked them.
_COMMAND_PREFIXES = frozenset(
    (
        "sudo", "env", "xargs", "time", "nohup", "command", "exec", "nice",
        "ionice", "stdbuf", "-exec", "-execdir", "then", "do", "else", "{",
        # `npx vitest run` runs `vitest` — the launcher resolves the binary
        # without changing which program it is.
        "npx",
    )
)
# `LC_ALL=C sed -i …` — a leading assignment is a prefix, not the program.
_ASSIGNMENT = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*=")
# grep short options that consume the rest of their cluster as a value, so a
# `P` following one is that value (`grep -eP` searches for the text "P") rather
# than the PCRE flag.
_GREP_VALUE_FLAGS = frozenset("efmABCDd")

# The `codeyam-editor editor` subcommands that may not be piped into a filter.
# Keep in sync with the CLAUDE.md "CLI error conventions" section, under "Do not
# pipe gating or long-running `codeyam-editor` commands through `tail` / `grep`
# / `head`".
#
# Deliberately NOT every subcommand. The rule's rationale is about what a pipe
# destroys, so it covers the commands that have something to lose. Three of the
# four are properties of the command's own output — a meaningful exit code, a
# liveness heartbeat, and a tail-safe completion trailer — which is what the
# gates whose exit code is a verdict and the long ones that heartbeat while they
# run all carry. Piping a small read-only query (`registry-query … | jq .`)
# loses nothing, and refusing it would make the rule feel arbitrary rather than
# earned.
#
# The fourth is stronger and is why the `preview` family is listed: a SIDE
# EFFECT A LATER GATE DEPENDS ON. `preview`, `preview-flow`, `preview-html`,
# `preview-interact`, `preview-native`, `preview-verify`, and `show-results` each write the
# preview-shown marker
# (`.codeyam/preview-shown.json`) that `present-interactive` reads before it will
# allow an `AskUserQuestion`. A downstream `head -1` closes the pipe and SIGPIPEs
# the process mid-command, so the loss is invisible: the capture succeeds, the
# screenshots are correct, the body reports `success=true`, and only the gate
# stays shut. That cost five VM-13 sessions a wall each. The marker write now
# precedes every stdout write in those commands, which makes the loss
# unreachable — this entry is defense in depth, not the fix. `preview-nav`
# writes no marker; it rides along so the rule is "don't pipe the preview
# family" rather than an exception nobody will remember. `preview-show` writes
# none either, and that one is deliberate rather than incidental: it is
# read-only on the live pane (it broadcasts no nav and captures nothing), so it
# reports where a preview WOULD render without ever rendering one — marking off
# it would open the gate on a frame no user ever saw.
# `preview_gate::marker_writing_command_sources()` is the enforced twin of this
# enumeration; a new writer must join both.
_GATING_SUBCOMMANDS = frozenset(
    (
        "advance",
        "analyze-imports",
        "audit",
        # An `--scope impacted` sweep runs ~10 minutes and is routinely
        # backgrounded and piped; unwrapped, it left no status document.
        "client-errors",
        # The two terminal steps. Neither is slow in the ordinary case, and that
        # is exactly why they belong here: each POSTs to a handler that shells
        # out to git, so each CAN block, and each is the LAST command of its
        # flow — so a block strands the whole cycle with nothing left to report
        # it. Unwrapped, `feature-complete` hung for ten minutes emitting no
        # heartbeat and no status document, which is indistinguishable from
        # working. Membership here is what buys the liveness signal.
        "feature-complete",
        # Sizes the merge wall with the same strict gather Phase 2 runs, so it
        # takes minutes on a large project — long enough that an unwrapped run
        # read as wedged with no status document to say otherwise.
        "finalize-preview",
        "plan-complete",
        "pre-commit-sync",
        "preview",
        "preview-flow",
        "preview-html",
        "preview-interact",
        # Launches the native build (a cold `cargo run` compiles for minutes).
        "preview-native",
        "preview-nav",
        "preview-verify",
        # Runs the suite twice — the most reliably long command a build session
        # issues, so it gets backgrounded and piped like the rest.
        "prove-red",
        "push",
        "reconcile-registry",
        "refresh-tests",
        "scenario-matrix",
        "scenario-taxonomy",
        "session-checkpoint",
        "session-finalize",
        "show-results",
        "test-on-base",
        "verify-build",
        "verify-full-finalize",
        "verify-merge-consistency",
        "verify-test-cache",
    )
)
# A `codeyam-editor editor <subcommand>` invocation with its subcommand
# captured. Used only as the fail-closed fallback for a stage `shlex` cannot
# tokenize; the tokenizing path in `_gating_subcommand` is position-aware and
# is what runs normally.
_GATING_INVOCATION = re.compile(
    r"\bcodeyam-editor(?:-dev)?\s+editor\s+([a-z][a-z0-9-]*)"
)
# `--help` / `-h` as a standalone argument. A help text has no exit code to
# lose, no heartbeat, and no completion trailer, so piping one is harmless.
_HELP_FLAG = re.compile(r"(?:^|\s)(?:--help|-h)(?=\s|$)")


def _string_literal(expr):
    """The inner text of `expr` when it is a single quoted string literal."""
    expr = expr.strip()
    if len(expr) >= 2 and expr[0] == expr[-1] and expr[0] in "'\"`":
        inner = expr[1:-1]
        if expr[0] not in inner:
            return inner
    return None


def _call_args(text, paren_index):
    """Top-level, comma-separated argument expressions of the call whose `(`
    sits at `paren_index`. Quote-aware so a comma or paren inside a string
    literal does not split an argument. Returns [] if the parens never close."""
    return _call_span(text, paren_index)[0]


def _call_span(text, paren_index):
    """`(args, end)` for the call whose `(` sits at `paren_index`: its
    top-level argument expressions (`_call_args`) and the index just past its
    closing bracket — `([], -1)` when it never closes."""
    depth = 0
    quote = ""
    args = []
    current = []
    for i in range(paren_index, len(text)):
        ch = text[i]
        if quote:
            if ch == quote:
                quote = ""
            current.append(ch)
            continue
        if ch in "'\"`":
            quote = ch
            current.append(ch)
            continue
        if ch in "([{":
            depth += 1
            if depth == 1:
                continue
        elif ch in ")]}":
            depth -= 1
            if depth == 0:
                args.append("".join(current))
                return args, i + 1
        if depth == 1 and ch == ",":
            args.append("".join(current))
            current = []
        else:
            current.append(ch)
    return [], -1


def _is_redirection_ampersand(chars, index):
    """True when the `&` at `chars[index]` is part of a REDIRECTION rather than
    a command boundary — `2>&1`, `>&2`, `&>out`.

    `&` is a separator character, so without this the single most common way to
    capture a command's stderr splits it in two: `… --auto-apply 2>&1 | tail`
    tokenizes as `… 2>` and `1 | tail`, putting the command and its filter in
    different pipelines. That is exactly the shape of every observed violation
    of the no-piping rule, so it is the shape the rule most has to see."""
    if chars[index] != "&":
        return False
    if index > 0 and chars[index - 1] in "><":
        return True
    return index + 1 < len(chars) and chars[index + 1] == ">"


# Programs whose heredoc body is DATA — a message, a document, a patch — and
# never a program. Only these have their bodies elided.
#
# An allowlist, not a denylist, because the two directions fail differently. A
# body fed to `python3 - <<'EOF'` IS the program: eliding it hides the exact
# incidents the scripted-rewrite guard was built from (a heredoc that read a
# tracked `.rs` file, ran `str.replace`, and wrote it back). A body fed to
# `git commit -F -` is prose the shell never lexes. Guessing wrong about an
# unknown program costs a false positive one way and an evasion path the
# other, so the unknown program keeps its body.
_HEREDOC_DATA_CONSUMERS = frozenset(
    (
        "cat", "tee", "git", "mail", "mailx", "sendmail", "wc", "sort", "uniq",
        "head", "tail", "column", "tr", "jq", "less", "more", "diff", "patch",
        "md5sum", "sha256sum", "base64", "gpg", "curl", "wget",
    )
)


def _heredoc_consumer(prefix):
    """The program that will consume the heredoc opened at the end of `prefix`
    — `git` in `git commit -F - <<'EOF'`, `python3` in `python3 - <<'EOF'`.

    Scans back to the last unquoted separator so only the CURRENT command is
    considered, then skips the wrappers and leading assignments that do not
    change which program runs. Deliberately does not reuse `_split_commands`:
    that routes through `elide_heredoc_bodies`, and calling it from inside the
    elision would be mutual recursion."""
    boundary = -1
    quote = ""
    escaped = False
    for index, ch in enumerate(prefix):
        if escaped:
            escaped = False
        elif ch == "\\" and quote != "'":
            escaped = True
        elif quote:
            if ch == quote:
                quote = ""
        elif ch in "'\"":
            quote = ch
        elif ch in _COMMAND_SEPARATORS:
            boundary = index
    for tok in prefix[boundary + 1:].split():
        if tok in _COMMAND_PREFIXES or _ASSIGNMENT.match(tok):
            continue
        return _program_name(tok)
    return ""


# Programs whose heredoc body is code in a language that is NOT shell. The body
# is still the program — the scripted-rewrite guard reads it whole — but the
# shell never lexes it, so it is no input to the shell TOKENIZER either. Fed to
# `shlex`, an apostrophe in a comment (`# the brief's names`) or a feet-inch
# literal (`12'6"`) read as an unclosed quote and every guard failed closed.
# An allowlist for the same reason `_HEREDOC_DATA_CONSUMERS` is one: a shell
# (`bash <<'EOF'`) or an unknown program may be running shell text, and hiding
# that from the tokenizer would hide a `sed -i` or `cargo test` inside it.
_NON_SHELL_INTERPRETERS = frozenset(("perl", "ruby", "php", "lua", "osascript", "Rscript"))


def _runs_non_shell_code(consumer):
    """True when a heredoc fed to `consumer` is a program in a non-shell
    language — `python3`, `node`, `perl` — rather than shell text or data."""
    return (
        bool(_PYTHON_PROGRAM.match(consumer))
        or consumer in _JS_INTERPRETERS
        or consumer in _NON_SHELL_INTERPRETERS
    )


def _heredoc_openers(line):
    """The heredocs `line` opens, as `(delimiter, strip_tabs, consumer)` triples
    in the order the shell will consume their bodies.

    `consumer` is the program the body is fed to (see `_heredoc_consumer`); the
    caller decides from it whether the body is elided. Every body is tracked
    here, kept or not, because the hook must know where the heredoc ends to
    resume scanning correctly on the line after it.

    Quote-aware, so a literal `<<` inside a string is not an opener. `<<<` is a
    here-STRING — its operand is the data itself, on the same line, with no body
    to elide — so it is skipped rather than mistaken for a heredoc."""
    openers = []
    quote = ""
    escaped = False
    index = 0
    while index < len(line):
        ch = line[index]
        if escaped:
            escaped = False
        elif ch == "\\" and quote != "'":
            escaped = True
        elif quote:
            if ch == quote:
                quote = ""
        elif ch in "'\"":
            quote = ch
        elif ch == "<" and line[index + 1:index + 2] == "<":
            if line[index + 2:index + 3] == "<":
                index += 3
                continue
            cursor = index + 2
            strip_tabs = line[cursor:cursor + 1] == "-"
            if strip_tabs:
                cursor += 1
            while cursor < len(line) and line[cursor] in " \t":
                cursor += 1
            if line[cursor:cursor + 1] == "\\":
                cursor += 1
            delimiter, cursor = _heredoc_delimiter(line, cursor)
            if delimiter:
                openers.append((delimiter, strip_tabs, _heredoc_consumer(line[:index])))
            index = cursor
            continue
        index += 1
    return openers


def _heredoc_delimiter(line, cursor):
    """The delimiter word starting at `cursor`, plus the index just past it.

    Handles the three spellings the shell accepts — `'EOF'`, `"EOF"`, and a
    bare `EOF`. The quoting only controls whether the BODY is expanded, which
    is irrelevant here: either way the body is data the shell never lexes as
    commands, which is the whole reason it is elided."""
    opener = line[cursor:cursor + 1]
    if opener in "'\"":
        end = line.find(opener, cursor + 1)
        if end == -1:
            return ("", len(line))
        return (line[cursor + 1:end], end + 1)
    end = cursor
    while end < len(line) and (line[end].isalnum() or line[end] in "_-."):
        end += 1
    return (line[cursor:end], end)


def elide_heredoc_bodies(command, keep_programs=True):
    """`command` with every heredoc BODY removed, leaving the line that opens it
    — redirects and all — intact.

    A heredoc body is data by shell semantics, exactly as a quoted argument is,
    and this hook already honours the latter. Without this, a commit message
    piped through `git commit -F - <<'EOF'` was lexed as shell: a backticked
    code span in the prose became a command (`` `sed -i` `` read as a scripted
    rewrite, `` `grep -P` `` as a portability violation, `` `cargo test` `` as a
    test run), and a single apostrophe opened an unterminated quote that failed
    four guards closed at once — refusing a commit whose message merely NAMED a
    source file as a machine-rewrite of it.

    Eliding the body rather than relaxing the tokenizer is the point: the
    fail-closed contract on a malformed quote stays exactly as strict, because
    a body the shell never lexes was never the tokenizer's input to begin with.
    The opening line SURVIVES, so `cat <<'EOF' > src/lib.rs` still trips the
    scripted-rewrite guard on its redirect, and `git commit -F - <<'EOF'` is
    still a `git commit`.

    And only a DATA consumer's body is elided. `python3 - <<'EOF'` executes its
    body, so that body is a program and is kept — eliding it would have blinded
    the scripted-rewrite guard to the very incidents it was built from.

    `keep_programs=False` is the SHELL-TOKENIZING view: it also elides a body
    that is code in a non-shell language (`_runs_non_shell_code`), because the
    shell never lexes `python3 - <<'EOF'`'s body and neither may `shlex`. It is
    what `_split_commands_with_separators` uses. Readers that inspect the
    program itself — the scripted-rewrite and state-read guards — use the
    default, which keeps it. One function, so the two views cannot drift on
    where a body ends."""
    if "<<" not in command:
        return command
    kept = []
    pending = []
    for line in command.split("\n"):
        if pending:
            delimiter, strip_tabs, consumer = pending[0]
            candidate = line.lstrip("\t") if strip_tabs else line
            if candidate.rstrip() == delimiter:
                pending.pop(0)
            elide = consumer in _HEREDOC_DATA_CONSUMERS or (
                not keep_programs and _runs_non_shell_code(consumer)
            )
            if not elide:
                kept.append(line)
            continue
        kept.append(line)
        pending.extend(_heredoc_openers(line))
    return "\n".join(kept)


def _split_commands_with_separators(command):
    """`command` split at unquoted shell separators, as `(segment, separator)`
    pairs — the separator being the character that ENDED the segment, or `""`
    for the final one.

    Heredoc bodies are elided first (`elide_heredoc_bodies`) — this is the one
    seam every command-scanning guard passes through, so eliding here is what
    makes the whole hook heredoc-aware rather than each predicate separately.
    It takes the shell-tokenizing view (`keep_programs=False`): a python or
    node body is not shell, so its segments would only ever feed `shlex` text
    the shell itself never lexes.

    Quote-aware: a separator inside `'…'` or `"…"` is data — a grep pattern, not
    a boundary — and a backslash escapes the next character outside single
    quotes, so `find … {} \\;` does not split at its terminator. Every character
    is preserved verbatim within its segment, including the quotes, so an
    unterminated quote survives into the segment and is caught downstream.

    Empty segments are KEPT here, unlike in `_split_commands`. `||` and `&&`
    are runs of separator characters, so they yield an empty middle segment,
    and that emptiness is exactly what distinguishes `a || b` from the pipe
    `a | b` for `_pipelines`. Callers that only want the commands use
    `_split_commands`, which drops them."""
    pairs = []
    current = []
    quote = ""
    escaped = False
    chars = list(elide_heredoc_bodies(command, keep_programs=False))
    for index, ch in enumerate(chars):
        if escaped:
            current.append(ch)
            escaped = False
        elif ch == "\\" and quote != "'":
            current.append(ch)
            escaped = True
        elif quote:
            current.append(ch)
            if ch == quote:
                quote = ""
        elif ch in "'\"":
            current.append(ch)
            quote = ch
        elif ch in _COMMAND_SEPARATORS and not _is_redirection_ampersand(chars, index):
            pairs.append(("".join(current), ch))
            current = []
        else:
            current.append(ch)
    pairs.append(("".join(current), ""))
    return pairs


def _split_commands(command):
    """`command` split into individual commands at unquoted shell separators.

    The non-empty segments of `_split_commands_with_separators` — one scanner
    serves both, so the quote handling that keeps `grep -rn "grep -P"` from
    self-matching cannot drift between the two."""
    return [segment for segment, _ in _split_commands_with_separators(command)
            if segment.strip()]


def _substitution_end(text, start):
    """The index of the `)` closing the `$(` whose body begins at `start`, or
    None when it is never closed. The body is a fresh quoting context — inside
    `"…$( … )…"` an inner `"` or `'` opens a new quote rather than closing the
    outer one — and nested `$(` / `(` deepen the count."""
    depth = 1
    quote = ""
    escaped = False
    for index in range(start, len(text)):
        ch = text[index]
        if escaped:
            escaped = False
        elif ch == "\\" and quote != "'":
            escaped = True
        elif quote:
            if ch == quote:
                quote = ""
        elif ch in "'\"":
            quote = ch
        elif ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
            if depth == 0:
                return index
    return None


def _lift_command_substitutions(segment):
    """`(outer, bodies)`: `segment` with every `$( … )` replaced by a
    `__CY_SUBST_<n>__` placeholder word, and the bodies it removed — nested
    substitutions lifted out of their bodies too, so no body holds a `$(`.
    None when a substitution is never closed. Pure.

    `shlex` reads `x="$(cmd | sed -n 's/"a"/b/p')"` as unbalanced quotes,
    because it does not know a `$(` inside double quotes starts a new quoting
    context. Lifting the bodies out leaves pieces it can tokenize, so a valid
    command is judged on what it runs instead of failing closed."""
    outer = []
    bodies = []
    quote = ""
    escaped = False
    index = 0
    while index < len(segment):
        ch = segment[index]
        if escaped:
            outer.append(ch)
            escaped = False
        elif ch == "\\" and quote != "'":
            outer.append(ch)
            escaped = True
        elif quote != "'" and segment.startswith("$(", index):
            end = _substitution_end(segment, index + 2)
            if end is None:
                return None
            lifted = _lift_command_substitutions(segment[index + 2:end])
            if lifted is None:
                return None
            body, nested = lifted
            bodies.append(body)
            bodies.extend(nested)
            outer.append("__CY_SUBST_%d__" % len(bodies))
            index = end
        elif quote:
            outer.append(ch)
            if ch == quote:
                quote = ""
        elif ch in "'\"":
            outer.append(ch)
            quote = ch
        else:
            outer.append(ch)
        index += 1
    return "".join(outer), bodies


def _lifted_token_lists(segment):
    """The tokens of each command in `segment` once its command substitutions
    are lifted out (`_lift_command_substitutions`): the outer text and every
    body, each split at its own separators. None when lifting fails or any
    piece still does not tokenize — a genuinely unbalanced quote stays
    untokenizable, so the callers' fail-closed rule still applies to it."""
    lifted = _lift_command_substitutions(segment)
    if lifted is None:
        return None
    outer, bodies = lifted
    pieces = _split_commands(outer)
    for body in bodies:
        pieces.extend(_split_commands(body))
    token_lists = []
    for piece in pieces:
        try:
            token_lists.append(shlex.split(piece, posix=True))
        except ValueError:
            return None
    return token_lists


def _segment_token_lists(segment):
    """The token lists of the commands `segment` runs, or None when it cannot be
    tokenized. A segment carrying a `$(` is read through `_lifted_token_lists`
    first, so the commands inside a substitution are judged as commands: shlex
    reads `y="$(sed -i … f.rs)"` as one word, which put the `sed -i` out of
    command position and let it through. When lifting fails the plain shlex
    reading still answers."""
    if "$(" in segment:
        lifted = _lifted_token_lists(segment)
        if lifted is not None:
            return lifted
    try:
        return [shlex.split(segment, posix=True)]
    except ValueError:
        return None


def _in_command_position(tokens, index):
    """True when `tokens[index]` is the program a command runs rather than one
    of its arguments — allowing for the wrappers and leading environment
    assignments that still run it (`sudo sed`, `find … -exec sed`, `LC_ALL=C
    sed`). This is what keeps `grep -rn sed -i crates/` — where `sed` is a
    search term — from reading as an in-place edit."""
    if index == 0:
        return True
    prior = tokens[index - 1]
    return prior in _COMMAND_PREFIXES or bool(_ASSIGNMENT.match(prior))


def _has_inplace_editor(command, script_file=False):
    """True iff `command` invokes `sed`/`perl` with an in-place flag.

    Scoped to one command and blind to quoted text. A `sed` in one command says
    nothing about a flag in the next, so the scan restarts at every separator;
    and quoted regions collapse into single tokens, so a `-i` inside a grep
    pattern is data. Fails closed: a command that cannot be tokenized counts as
    an in-place edit, so a malformed quote is never an evasion path. A segment
    carrying a `$( … )` is read with its substitutions lifted out
    (`_segment_token_lists`), so a quoted substitution shlex cannot tokenize is
    judged on what it runs, and a `sed -i` inside one is still found.

    `script_file` relaxes that for the text of a script file the command RUNS
    (`script_run_write_targets`): a file is not a command line, and an
    apostrophe in its prose (`echo it's done`) untokenizes it while editing
    nothing. There an untokenizable segment counts only when a whitespace split
    of it still shows `sed`/`perl` in command position with an in-place flag."""
    for segment in _split_commands(command):
        token_lists = _segment_token_lists(segment)
        if token_lists is None:
            if not script_file or _untokenizable_has_inplace_editor(segment):
                return True
            continue
        if any(_tokens_have_inplace_editor(tokens) for tokens in token_lists):
            return True
    return False


def _tokens_have_inplace_editor(tokens):
    """True when the tokens of one command run `sed`/`perl` in command position
    with an in-place flag."""
    for index, tok in enumerate(tokens):
        if tok.rsplit("/", 1)[-1] not in ("sed", "perl"):
            continue
        if not _in_command_position(tokens, index):
            continue
        if any(_INPLACE_FLAG.match(t) for t in tokens[index + 1:]):
            return True
    return False


def _untokenizable_has_inplace_editor(segment):
    """The lenient reading of a script-file segment shlex cannot tokenize: each
    line (and each `;`/`&`/`|`-separated piece of one) split on whitespace,
    then checked as `_tokens_have_inplace_editor` checks real tokens. Quotes are
    ignored, so an unbalanced one cannot hide a `sed -i` on the next line."""
    for piece in re.split(r"[\n;&|()]", segment):
        if _tokens_have_inplace_editor(piece.split()):
            return True
    return False


def _is_pcre_flag(token):
    """True when `token` is grep's PCRE flag in any spelling GNU accepts: `-P`,
    a short cluster containing it (`-Pn`, `-rP`, `-Pio`), or `--perl-regexp`
    and the unambiguous abbreviations of it (`--perl`, `--perl-reg`). A cluster
    stops at the first value-taking letter, so `-eP` is a search for "P"."""
    if token.startswith("--"):
        return len(token) >= len("--perl") and "--perl-regexp".startswith(token)
    if not token.startswith("-") or token == "-":
        return False
    for ch in token[1:]:
        if ch == "P":
            return True
        if ch in _GREP_VALUE_FLAGS:
            return False
    return False


def _uses_pcre_grep(command):
    """True when `command` invokes `grep` with a PCRE flag, False when it
    provably does not, and None when it cannot be tokenized — undecidable.

    Scoped to one command and blind to quoted text, for the same reason as
    `_has_inplace_editor`: the flag is only a flag when it is an argument of an
    actual `grep` invocation. That keeps `grep -rn "grep -P" .claude/` — where
    the flag is the search term — and `echo 'do not use grep -P'` from reading
    as PCRE use. `git grep -P` is excluded because `grep` is not in command
    position there, and git's own PCRE support is portable across both hosts.

    The caller still fails closed on None, so a malformed quote is never an
    evasion path. None is kept apart from True because the two refusals make
    different claims: collapsing them told agents a PCRE flag had been FOUND in
    commands containing no `grep` at all — an apostrophe in a heredoc comment
    (`brief's`) was enough — and pointed them at a rewrite that could not
    address a phantom. See `unparseable_command_refusal`.

    Every segment is scanned before settling on None, so a decidable `grep -P`
    beside an untokenizable stage still gets the refusal that fits it."""
    undecidable = False
    for segment in _split_commands(command):
        try:
            tokens = shlex.split(segment, posix=True)
        except ValueError:
            undecidable = True
            continue
        for index, tok in enumerate(tokens):
            if tok.rsplit("/", 1)[-1] != "grep":
                continue
            if not _in_command_position(tokens, index):
                continue
            if any(_is_pcre_flag(t) for t in tokens[index + 1:]):
                return True
    return None if undecidable else False


# git's own options that CONSUME the next argument, so the token after one is a
# value rather than the subcommand. Without this, `git -C /path commit` reads
# `/path` as the subcommand and the commit gate never fires.
_GIT_VALUE_OPTIONS = frozenset(
    (
        "-C", "-c", "--git-dir", "--work-tree", "--namespace", "--exec-path",
        "--super-prefix", "--config-env",
    )
)


def _git_subcommand(rest):
    """The subcommand of a `git` invocation — `commit` in `git -C /repo commit
    -m x`. None when the invocation names no subcommand."""
    skip = False
    for tok in rest:
        if skip:
            skip = False
            continue
        if tok in _GIT_VALUE_OPTIONS:
            skip = True
            continue
        if tok.startswith("-"):
            continue
        return tok
    return None


def git_subcommand_verdict(command, subcommand):
    """`(verdict, segment)` for whether `command` RUNS `git <subcommand>`.

    `verdict` is `"runs"` (a `git <subcommand>` is in command position),
    `"absent"` (every stage tokenized and none runs it) or `"untokenizable"`
    (no stage was seen running it, but at least one stage could not be
    tokenized, so it cannot be ruled out). `segment` is the first stage that
    failed to tokenize, else None.

    An untokenizable stage does not end the scan: `echo it's; git pull` still
    answers `runs`, because the stage that really pulls tokenizes fine. The
    tri-state exists so each guard can choose its own contract — the step
    gates fail closed on `untokenizable` (via `invokes_git_subcommand`), the
    raw-pull guard does not."""
    unlexable = None
    for segment in _split_commands(command):
        try:
            tokens = shlex.split(segment, posix=True)
        except ValueError:
            if unlexable is None:
                unlexable = segment
            continue
        for index, tok in enumerate(tokens):
            if _program_name(tok) != "git" or not _in_command_position(tokens, index):
                continue
            if _git_subcommand(tokens[index + 1:]) == subcommand:
                return ("runs", None)
        payload = _shell_c_payload(tokens)
        if payload is not None:
            inner, inner_segment = git_subcommand_verdict(payload, subcommand)
            if inner == "runs":
                return ("runs", None)
            if inner == "untokenizable" and unlexable is None:
                unlexable = inner_segment
    if unlexable is not None:
        return ("untokenizable", unlexable)
    return ("absent", None)


def invokes_git_subcommand(command, subcommand):
    """True iff `command` actually RUNS `git <subcommand>`.

    Replaces a bare `"git commit" in command` substring test, which read any
    MENTION of the verb as an invocation: `echo "remember to git commit later"`
    was refused, and so was a commit whose own message discussed committing.
    Position-aware for the same reason `_uses_pcre_grep` is — the name is only
    an invocation when it is the program being run, and `shlex` has already
    collapsed every quoted region into one token, so a verb inside a message can
    never be it.

    A shell payload is re-scanned as a command in its own right, so
    `bash -c "git commit -m x"` is still a commit. Fails closed: a stage that
    cannot be tokenized counts as a match, the same contract every other guard
    here carries."""
    return git_subcommand_verdict(command, subcommand)[0] != "absent"


def git_verb_evidence(command, verb):
    """The evidence clause a fail-closed git gate cites for `verb`.

    "`git <verb>` is in command position" only when the scan actually saw one;
    a refusal that rests on an untokenizable stage names that stage instead,
    rather than claiming a `git <verb>` it never saw."""
    verdict, segment = git_subcommand_verdict(command, verb)
    if verdict != "untokenizable":
        return f"`git {verb}` is in command position"
    shown = " ".join(segment.split())
    if len(shown) > 80:
        shown = shown[:77] + "..."
    return (
        f"the command could not be tokenized (unbalanced quote in: `{shown}`), "
        f"so a `git {verb}` cannot be ruled out"
    )


# The `codeyam-editor:editor` spelling reaches the same CLI through the plugin
# invocation form, so it is one token rather than a program plus a subcommand.
# Derived from _CODEYAM_CLIS rather than spelled out. commands::apply_cli_name
# rewrites the canonical plugin-form token into the dev-wrapper one at install
# time, so a hardcoded pair collapses to a single element on a -dev install and
# recognition of the canonical spelling is silently lost. Deriving the set keeps
# the CLI-name list single-sourced, survives that rewrite, and leaves no
# non-canonical literal for the SHIPPED_AGENT_FILE_NONCANONICAL_CLI_NAME audit
# invariant to flag — which is why this file needs no allowlist entry.
_CODEYAM_EDITOR_TOKENS = frozenset(f"{cli}:editor" for cli in _CODEYAM_CLIS)


def invokes_codeyam_editor(command):
    """True iff `command` actually RUNS a `codeyam-editor editor …` subcommand.

    This one gates an ALLOW, not a refusal, which is why it had to change: the
    substring test it replaces short-circuited the commit, push, code-change and
    PCRE gates for any command whose TEXT contained the CLI name anywhere —
    including inside a quoted commit message. `git commit -m "chore: document
    codeyam-editor editor advance"` was allowed at every slug. Closing that is
    the same substring-versus-structure fix as `invokes_git_subcommand`, applied
    in the opposite direction.

    Fails closed the way an allow must: a stage that cannot be tokenized does
    NOT earn the bypass, so a malformed quote can never buy one."""
    for segment in _split_commands(command):
        try:
            tokens = shlex.split(segment, posix=True)
        except ValueError:
            continue
        for index, tok in enumerate(tokens):
            if not _in_command_position(tokens, index):
                continue
            if _program_name(tok) in _CODEYAM_EDITOR_TOKENS:
                return True
            if _program_name(tok) not in _CODEYAM_CLIS:
                continue
            rest = tokens[index + 1:]
            if rest and rest[0] == "editor":
                return True
    return False


def _pipelines(command):
    """`command` grouped into pipelines — each a list of the stages joined by
    unquoted `|`, in order.

    A lone command is a one-stage pipeline, so `len(stages) > 1` is exactly the
    "this was piped" test. `||` is NOT a pipe: it is two separator characters,
    so it yields an empty middle segment, and an empty segment ends the current
    pipeline rather than extending it. That empty-segment check is the whole
    difference between `audit || echo failed` (allowed — two pipelines) and
    `audit | tail` (one two-stage pipeline)."""
    pairs = _split_commands_with_separators(command)
    return [[pairs[index][0] for index in span] for span in _pipeline_spans(pairs)]


def _pipeline_spans(pairs):
    """The pipelines of a `_split_commands_with_separators` result, as lists of
    indices into `pairs` rather than stage text — what a caller that rebuilds
    the command needs, since an index carries the separator with it.

    The single grouping rule `_pipelines` is defined by, so the rewrite in
    `dewindowed_live_handoff` cannot see different pipelines from the guards
    that judged the call."""
    spans = []
    current = []
    for index, (segment, separator) in enumerate(pairs):
        if not segment.strip():
            if current:
                spans.append(current)
                current = []
            continue
        current.append(index)
        piped_into_next = (
            separator == "|"
            and index + 1 < len(pairs)
            and pairs[index + 1][0].strip()
        )
        if not piped_into_next:
            spans.append(current)
            current = []
    if current:
        spans.append(current)
    return spans


def _gating_subcommand(stage):
    """The gating `codeyam-editor editor <subcommand>` that `stage` RUNS, or
    None.

    Position-aware for the same reason `_uses_pcre_grep` is: the name is only
    an invocation when it is the program the stage runs, so
    `grep "codeyam-editor editor audit" notes.md | head` — where it is a search
    term — does not trip the rule. Fails closed: a stage that cannot be
    tokenized falls back to the position-blind regex, so a malformed quote is
    never an evasion path."""
    try:
        tokens = shlex.split(stage, posix=True)
    except ValueError:
        match = _GATING_INVOCATION.search(stage)
        return match.group(1) if match else None
    for index, tok in enumerate(tokens):
        if tok.rsplit("/", 1)[-1] not in ("codeyam-editor", "codeyam-editor-dev"):
            continue
        if not _in_command_position(tokens, index):
            continue
        rest = tokens[index + 1:]
        if len(rest) >= 2 and rest[0] == "editor" and rest[1] in _GATING_SUBCOMMANDS:
            return rest[1]
    return None


def _is_tee_stage(stage):
    """True when `stage` is a `tee` — the one downstream stage that preserves
    what a pipe would otherwise destroy. `tee` copies stdout to a file and
    passes it through unchanged, and a pipeline ending in `tee` reports `tee`'s
    status, which fails only on a write error. So the exit code, the heartbeat,
    and the completion trailer all survive."""
    try:
        tokens = shlex.split(stage, posix=True)
    except ValueError:
        return False
    return bool(tokens) and tokens[0].rsplit("/", 1)[-1] == "tee"


def _capture_available():
    """True when the liveness bracket's stream capture is available on this
    host, which is what makes piping a gating command lossless.

    The capture is Unix descriptor surgery (`stream_capture.rs`, `#[cfg(unix)]`).
    Elsewhere `TranscriptGuard::install` returns `None`, so a piped command
    writes straight to the caller's pipe: its `println!` sites see EPIPE, panic,
    and the run dies mid-flight with no transcript and no status document to
    recover from. On those hosts the old refusal is still the right answer."""
    return os.name == "posix"


def piped_gating_command(command):
    """The gating subcommand `command` pipes into a filter, or None.

    This is the mechanical form of the CLAUDE.md "do not pipe gating or
    long-running commands" rule. The rule is documented at length and violated
    anyway, on the very commands it names — so it is enforced here rather than
    left to prose.

    Three properties of a wrapped gating command die at a pipe. The shell
    reports the LAST stage's status, so `verify-build | tail` exits 0 when the
    build failed — a false green that advances the workflow past a failing
    gate. `tail`/`grep` block-buffer to EOF, so a still-running command's output
    and its `CODEYAM_CMD_RUNNING` heartbeat never surface and the read looks
    empty. And the tail-safe completion trailer — the `EXACT_TASK_TITLE`
    hand-off and the `CODEYAM_CMD_COMPLETE` sentinel — gets sliced off.

    Only `tee` is exempt, because only `tee` rescues all three: it copies stdout
    to a file and passes it through unchanged, so the exit code, the heartbeat,
    and the trailer all survive. `set -o pipefail` and `${PIPESTATUS[0]}` rescue
    the exit code ALONE and were previously honoured as full exemptions — which
    let a `reconcile-registry … 2>&1 | tail -30` through on the strength of a
    `PIPESTATUS` echo and cost the session ten minutes staring at a
    block-buffered pipe. `--help` is exempt because a help text has no exit code
    to lose, no heartbeat, and no trailer."""
    for stages in _pipelines(command):
        for index, stage in enumerate(stages[:-1]):
            subcommand = _gating_subcommand(stage)
            if subcommand is None or _HELP_FLAG.search(stage):
                continue
            if all(_is_tee_stage(later) for later in stages[index + 1:]):
                continue
            return subcommand
    return None


def piped_gating_notice(subcommand):
    """The advisory text for a piped gating command — allowed, not refused.

    The pipe used to be refused because it destroyed four things. Three are now
    recovered from disk and the fourth cannot happen: every subcommand in
    `_GATING_SUBCOMMANDS` runs inside the liveness bracket, where stdout is a
    pipe the command's own process owns, so a departed filter can no longer
    SIGPIPE it mid-run. What a pipe still costs is the terminal DISPLAY, the
    shell-level exit code, and — when the run is auto-backgrounded — the
    COMPLETION NOTIFICATION. This names where each was written instead.

    That third cost is the one this notice used to get wrong, by claiming a
    pipe cost "exactly two things". A filter that outlives the command holds the
    pipeline open, so the harness task never exits and no notification is ever
    going to fire; the command meanwhile finished and wrote its verdict.
    Observed 2026-08-23 on a `session-checkpoint` piped through `grep | tail`:
    verdict on disk in 343s, agent still waiting hours later, because "no
    notification yet" is indistinguishable from "still running" unless something
    says otherwise. The root leak that produced it is fixed, but any long-lived
    process the command leaves behind can hold a pipe open, so the agent still
    needs to know the verdict does not depend on the notification.

    Saying it at all — rather than allowing silently — is the point. The
    pipeline's `$?` is the filter's, and an agent that reads it will believe a
    failed gate passed. The notice has to arrive BEFORE the command runs,
    because afterwards the misleading exit code is already in hand."""
    return (
        f"NOTE: `{cli_command()} editor {subcommand}` is piped into a filter. "
        f"That is allowed — the command runs to completion and every side "
        f"effect lands — but your shell reports the FILTER's exit code, not the "
        f"command's, so do not read `$?` as the verdict.\n"
        f"  Real verdict: .codeyam/state/command-output/{subcommand}.status.json "
        f"(the `status` field — the same document the "
        f"`CODEYAM_CMD_COMPLETE` line carries). Authoritative the moment the "
        f"command finishes, whether or not a notification ever arrives.\n"
        f"  Full output:  .codeyam/state/command-output/{subcommand}.txt "
        f"(complete stdout + stderr, unsliced).\n"
        f"  Still alive?  a backgrounded run's one-line `.heartbeat` sidecar.\n"
        f"  If backgrounded: a filter that outlives the command holds the task "
        f"open, so the completion notification may NEVER fire. Do not read "
        f"\"no notification yet\" as \"still running\" — check the status "
        f"document above.\n"
        f"`| tee out.txt` remains the filter that costs you nothing."
    )


def _pipe_notice_marker_path(session_id):
    """Where this session records which subcommands' pipe notice it has seen.

    Keyed on the session id and kept in the system temp dir rather than under
    `.codeyam/state/`: the record is about one conversation, not the project, so
    a new session (including one after `/clear`) starts with none, and nothing
    lands in the working tree for a commit to sweep up."""
    digest = hashlib.sha256(session_id.encode("utf-8")).hexdigest()[:16]
    return os.path.join(tempfile.gettempdir(), f"codeyam-pipe-notice-{digest}.json")


def claim_pipe_notice(session_id, subcommand):
    """True when the pipe notice for `subcommand` should be shown this session,
    recording that it was.

    The notice is ~950 characters and was injected 694 times across measured
    sessions, nearly all of them repeats an agent had already read. Once per
    subcommand per session keeps the first, which is the one that matters.

    Fails open: no session id, or a marker that cannot be read or written, means
    show it — the same rule `_tool_loading_already_injected` follows in the step
    hook. A missing notice is the costlier mistake, since the misleading `$?`
    is in hand the moment the command finishes."""
    if not session_id:
        return True
    path = _pipe_notice_marker_path(session_id)
    try:
        with open(path, "r") as f:
            shown = json.load(f).get("shown", [])
    except (IOError, ValueError, AttributeError):
        shown = []
    if not isinstance(shown, list):
        shown = []
    if subcommand in shown:
        return False
    try:
        with open(path, "w") as f:
            json.dump({"shown": shown + [subcommand]}, f)
    except Exception:
        pass
    return True


def compound_gating_command(command):
    """`(subcommand, stage, pipeline_count)` when `command` chains a gating
    subcommand so the compound's exit status cannot be attributed, else None.

    Two shapes qualify: a gating command anywhere but the LAST pipeline of a
    `;`/`&&`/`||` compound, or more than one gating command in it. In both the
    shell reports one status for several commands, and the agent cannot tell
    which one produced it. Measured: eleven exit-`2` results in one day under
    `fast-commit-stop; track-step completed && advance`, read as noise — and
    `2` is `Blocked` in this repo's taxonomy, so learning to ignore it is how a
    real blocked precondition gets missed.

    A single gating command in the LAST position is fine and the common case
    (`track-step completed && advance`): the status is that command's. The
    stage returned is the first offending one — the non-final gating command,
    or the second gating command — so the notice points at the right part."""
    pipelines = _pipelines(command)
    if len(pipelines) < 2:
        return None
    gating = []
    for index, stages in enumerate(pipelines):
        for stage in stages:
            subcommand = _gating_subcommand(stage)
            if subcommand is not None and not _HELP_FLAG.search(stage):
                gating.append((index, subcommand, stage.strip()))
                break
    if not gating:
        return None
    if len(gating) > 1:
        _, subcommand, stage = gating[1]
        return (subcommand, stage, len(pipelines))
    index, subcommand, stage = gating[0]
    if index != len(pipelines) - 1:
        return (subcommand, stage, len(pipelines))
    return None


def compound_gating_notice(subcommand, stage, pipeline_count):
    """The advisory text for a compound whose status cannot be attributed —
    allowed, not refused, matching the piped-gating notice's severity.

    It names the offending stage and the one-shot read that DOES attribute the
    verdict, because the alternative the agent otherwise reaches for — reading
    the compound's exit code — is the thing that is wrong."""
    return (
        f"NOTE: this {pipeline_count}-part compound runs "
        f"`{cli_command()} editor {subcommand}` in stage `{stage}`, and the "
        f"shell will report ONE exit code for all of it — so that code cannot "
        f"tell you which command produced it. Allowed, but do not read it as "
        f"`{subcommand}`'s verdict.\n"
        f"  Its verdict: `{cli_command()} editor command-status {subcommand}` "
        f"(joined on the run, so a previous run cannot answer for it).\n"
        f"  Next time: run the gating command as its own call, or LAST in the "
        f"compound, so the exit code is its own."
    )


# `pgrep` flags that consume the NEXT argv element. Without these the value
# would be mistaken for the pattern operand — `pgrep -f -u root foo` would
# report `root`, and the self-match test would then run against the wrong text.
_PGREP_VALUE_FLAGS = frozenset("dPuUgGstF")
_PGREP_LONG_VALUE_FLAGS = frozenset(
    (
        "--delimiter",
        "--parent",
        "--euid",
        "--uid",
        "--group",
        "--session",
        "--terminal",
        "--pgroup",
        "--pidfile",
        "--ns",
        "--nslist",
    )
)

# Where a `pgrep` invocation starts within one command. Where it ENDS is the end
# of that command, as `_split_commands` cuts it.
_PGREP_WORD = re.compile(r"\bpgrep\b")


# The `codeyam-editor editor` subcommands that write a Demo capture frame. One
# of these chained with `demo-attest` in a single command writes the
# attestation before the frame exists, so the "observation" cannot be one.
_CAPTURE_SUBCOMMANDS = frozenset(
    ("preview-verify", "preview", "preview-interact", "preview-flow", "capture")
)


def _editor_subcommands(command):
    """Every `codeyam-editor editor <subcommand>` that `command` RUNS, in
    order. Position-aware like `_gating_subcommand`, so the name inside a
    quoted message or a `grep` pattern is not an invocation. A stage that
    cannot be tokenized contributes nothing."""
    found = []
    for segment in _split_commands(command):
        try:
            tokens = shlex.split(segment, posix=True)
        except ValueError:
            continue
        for index, tok in enumerate(tokens):
            if not _in_command_position(tokens, index):
                continue
            if _program_name(tok) not in _CODEYAM_CLIS:
                continue
            rest = tokens[index + 1:]
            if len(rest) >= 2 and rest[0] == "editor":
                found.append(rest[1])
                break
    return found


# Where `advance` looks up the harness transcript of the session advancing, so
# it can read how large the conversation is before arming a phase-boundary
# reset (`advance_context_size.rs`). One file per `CODEYAM_EDITOR_SESSION_ID`.
_AGENT_TRANSCRIPT_DIR = os.path.join(".codeyam", "state", "agent-transcript")


def record_advance_transcript(project_dir, command, transcript_path, session_id):
    """Record `transcript_path` for `session_id` when `command` runs
    `editor advance`. Returns the sidecar path written, or None.

    Best-effort and verdict-neutral: any missing input or write failure is
    swallowed, because a reset that cannot see the conversation size simply
    fires as it always has. A session id that could escape the sidecar
    directory is refused."""
    try:
        session = (session_id or "").strip()
        path = (transcript_path or "").strip()
        if not session or not path or "/" in session or "\\" in session or ".." in session:
            return None
        if "advance" not in _editor_subcommands(command or ""):
            return None
        directory = os.path.join(project_dir, _AGENT_TRANSCRIPT_DIR)
        os.makedirs(directory, exist_ok=True)
        sidecar = os.path.join(directory, f"{session}.json")
        tmp = f"{sidecar}.tmp.{os.getpid()}"
        with open(tmp, "w", encoding="utf-8") as fh:
            json.dump(
                {
                    "transcriptPath": path,
                    "recordedAt": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
                },
                fh,
            )
        os.replace(tmp, sidecar)
        return sidecar
    except Exception:
        return None


def capture_and_attest_command(command):
    """The capture subcommand `command` runs alongside `demo-attest`, or None.

    Measured on VM-2's unattended Gemini run (2026-11-26):
    `preview-verify '{…}' && codeyam-editor editor demo-attest --observed "…"`
    in ONE shell command recorded what the capture "showed" before the capture
    existed, and the attestation described a view that was not on screen.
    Whatever order the two appear in, the agent cannot have looked at the
    frame in between, so the shape is refused outright."""
    subcommands = _editor_subcommands(command)
    if "demo-attest" not in subcommands:
        return None
    for subcommand in subcommands:
        if subcommand in _CAPTURE_SUBCOMMANDS:
            return subcommand
    return None


def _pgrep_calls(command):
    """The argument text of every `pgrep` invocation in `command`, each cut at
    the next UNQUOTED command boundary.

    `|` is a boundary so a `| grep -v $$` filter is not swallowed into the flag
    scan — but only outside quotes. A character-class regex cannot tell the
    two apart, and cut `pgrep -f "cargo-clippy|clippy-driver"` at the `|`
    inside the pattern; the truncated text then failed to tokenize and the
    loop went unflagged. Observed 2026-10-24 on VM 8: that loop matched itself
    and the session sat idle for 2h50m. So the cut is `_split_commands`'s, the
    one quote-aware scanner every other guard already shares."""
    return [
        segment[match.end():]
        for segment in _split_commands(command)
        for match in _PGREP_WORD.finditer(segment)
    ]

# A wait loop, in the two halves that have to BOTH be present. The keyword
# alone matches `for f in *.rs` on one line of a longer command; the body alone
# matches a `do`/`done` belonging to something else.
_LOOP_KEYWORD = re.compile(r"\b(?:while|until|for)\b")
_LOOP_BODY = re.compile(r"\bdo\b.*\bdone\b", re.DOTALL)


def _pgrep_full_pattern(segment):
    """Return the pattern operand of a `pgrep` call that scans FULL argv.

    `None` when the call does not scan argv at all (no `-f`/`--full`), when it
    is anchored to the program name (`-x`/`--exact`, which cannot match a
    shell's long command line and is therefore already one of the fixes), or
    when there is no pattern to read."""
    try:
        tokens = shlex.split(segment, posix=True)
    except ValueError:
        return None
    full = False
    exact = False
    index = 0
    while index < len(tokens):
        token = tokens[index]
        if token == "--":
            index += 1
            break
        if token[:1] in (">", "<") or (token[:1].isdigit() and ">" in token):
            index += 1
            continue
        if token.startswith("--"):
            name = token.split("=", 1)[0]
            if name == "--full":
                full = True
            elif name == "--exact":
                exact = True
            elif name in _PGREP_LONG_VALUE_FLAGS and "=" not in token:
                index += 1
            index += 1
            continue
        if token.startswith("-") and len(token) > 1:
            letters = token[1:]
            if "f" in letters:
                full = True
            if "x" in letters:
                exact = True
            if letters[-1] in _PGREP_VALUE_FLAGS:
                index += 1
            index += 1
            continue
        break
    if not full or exact or index >= len(tokens):
        return None
    return tokens[index]


def self_matching_pgrep_loop(command):
    """Return the pattern of a wait loop whose `pgrep -f` will match itself.

    `pgrep -f` scans every process's FULL command line, and the polling loop is
    itself a process whose command line contains the pattern — because the
    pattern is written inside it. So the loop finds itself, the condition never
    goes false, and it never exits. Observed 2026-08-25: a session sat in
    `until ! pgrep -f 'codeyam-editor editor commit'; do sleep 20; done`
    waiting on a commit that had already finished, because the only process
    still matching was the waiter.

    Three conditions, and each one earns its place:

    - A LOOP. A one-shot `pgrep -f` self-matches too, but it returns a wrong
      answer once; a loop never terminates. Only the second is worth a notice.
    - `-f` WITHOUT `-x`. `-x` matches the program name, which a shell's long
      command line can never equal — that is one of the fixes, not the hazard.
    - THE PATTERN ACTUALLY MATCHES THE COMMAND TEXT. This is what makes the
      rule discriminating rather than a blanket ban on `pgrep -f` in a loop: it
      lets the classic bracket trick through. `pgrep -f '[c]odeyam-editor'`
      contains no literal `codeyam-editor` run for its own regex to find, so it
      does not self-match, and it is correctly not flagged.

    A command that already excludes its own pid (`$$`) is likewise left alone —
    the author has seen this problem and handled it."""
    if not command or "pgrep" not in command:
        return None
    if not _LOOP_KEYWORD.search(command) or not _LOOP_BODY.search(command):
        return None
    if "$$" in command:
        return None
    for call in _pgrep_calls(command):
        pattern = _pgrep_full_pattern(call)
        if not pattern:
            continue
        try:
            if re.search(pattern, command):
                return pattern
        except re.error:
            # Not a valid regex to Python. `pgrep` would reject it too, but the
            # substring test still answers the question that matters.
            if pattern in command:
                return pattern
    return None


def self_matching_pgrep_notice(pattern):
    """The advisory text for a self-matching wait loop — allowed, not refused.

    A notice rather than a block because nothing is destroyed and nothing needs
    recovering: the command is safe, it simply will not finish. It has to
    arrive BEFORE the command runs, because afterwards the agent is inside a
    loop that never returns and has no turn left in which to read anything.

    `wait-for` leads because it is this repo's sanctioned answer — it blocks to
    completion in one call and its exit code is trustworthy. The two `pgrep`
    repairs follow for the case where polling is genuinely what you want."""
    return (
        f"NOTE: this loop polls with `pgrep -f {pattern!r}`, and `pgrep -f` "
        f"matches against each process's FULL command line — including this "
        f"loop's own. The pattern is written inside the loop, so `pgrep` finds "
        f"the loop itself, the condition never goes false, and it never "
        f"exits.\n"
        f"  Best:  do not poll at all. `{cli_command()} editor wait-for "
        f"<task-id>` blocks to completion in ONE call and returns the real "
        f"verdict — or just keep working and let the harness completion "
        f"notification re-invoke you.\n"
        f"  Or:    match the program NAME instead of the argv: `pgrep -x "
        f"<name>`.\n"
        f"  Or:    exclude yourself: `pgrep -f {pattern!r} | grep -v $$`.\n"
        f"Observed 2026-08-25: a session waited on a commit that had already "
        f"finished, because the only process still matching was the waiter."
    )


# The pieces of the unbounded-poll rule. Mirrored, regex for regex, by
# `crates/codeyam-editor/src/commands/editor/unbounded_poll.rs`; both sides are
# tested against `tests/fixtures/unbounded-poll-commands.txt`. `for` is absent
# from the head on purpose: a `for` loop iterates a finite list, and
# `for i in $(seq N)` is the bound this rule recommends.
_POLL_LOOP_HEAD = re.compile(r"\b(?:while|until)\b")
_POLL_LOOP_BODY = re.compile(r"\bdo\b(.*)\bdone\b", re.DOTALL)
_POLL_SLEEP = re.compile(r"\bsleep\b")
_POLL_BOUND = re.compile(
    r"\bg?timeout\s+(?:-\S+\s+)*\d|\bseq\s|\$\(\(|\(\(|\blet\s|\$\{?SECONDS\b"
)
# The loop as `<pre> while|until <cond>; do <body>; done <post>`, for rendering
# the bounded rewrite of the agent's own command.
_POLL_LOOP_PARTS = re.compile(
    r"^(?P<pre>.*?)\b(?P<kw>while|until)\s+(?P<cond>.+?)\s*;\s*do\b\s*"
    r"(?P<body>.*?)\s*;?\s*\bdone\b(?P<post>.*)$",
    re.DOTALL,
)
_POLL_SLEEP_SECS = re.compile(r"\bsleep\s+(\d+(?:\.\d+)?)")
_QUOTED = re.compile(r"'[^']*'|\"(?:[^\"\\]|\\.)*\"")
_RUNS_ITS_ARGUMENT = re.compile(r"(?:\s-c|\beval)\s*$")
# A bounded loop should give up after about this long.
_POLL_BOUND_SECS = 1200


def _without_inert_quotes(command):
    """`command` with every quoted string blanked unless the shell RUNS it.

    A loop inside quotes runs only when the string is handed to `sh -c` /
    `bash -c` / `eval`; anywhere else (a `printf` payload, a JSON event, a
    commit message) it is data. Blanked to `''` so the surrounding shell keeps
    its shape."""
    def keep_or_blank(match):
        before = command[: match.start()]
        return match.group(0) if _RUNS_ITS_ARGUMENT.search(before) else "''"

    return _QUOTED.sub(keep_or_blank, command)


def unbounded_background_poll(command):
    """True for a `while`/`until` loop whose body sleeps and that has no bound.

    Such a loop exits only when its condition comes true. Backgrounded, it is
    the one wait whose completion notification can never arrive: VM 7
    `2000458a` (2026-11-09) ended two turns on
    `until ls …_bg.wasm | grep -qv …; do sleep 3; done`, the dev server never
    rebuilt, and the agent idled 79 minutes until the user asked.

    A `timeout <n>` / `gtimeout <n>` wrapper, a `seq` counter, a shell
    arithmetic counter, or a `$SECONDS` deadline is a bound. A process watcher
    (`while kill -0 <pid>`) is not: a hung build never ends."""
    if not command:
        return False
    # The shell-tokenizing heredoc view: a data body (`cat <<EOF`) and a
    # non-shell program's body (`python3 - <<'EOF'`) are both another
    # program's input, so a loop written in them is not a shell wait loop.
    shell = _without_inert_quotes(elide_heredoc_bodies(command, keep_programs=False))
    if not _POLL_LOOP_HEAD.search(shell):
        return False
    body = _POLL_LOOP_BODY.search(shell)
    if not body or not _POLL_SLEEP.search(body.group(1)):
        return False
    # The bound is read off the WHOLE command: `timeout 900 sh -c '…'` bounds
    # the loop inside its quotes.
    return not _POLL_BOUND.search(command)


def bounded_poll_rewrite(command):
    """The agent's own loop rewritten with a portable counter bound.

    `for i in $(seq N); do <cond> && break; <body>; done; <follow-up>`, with
    N × the loop's sleep near 20 minutes. A counter rather than `timeout`,
    because `timeout` is GNU coreutils and a stock macOS has none. `None` when
    the loop is not in a shape this can take apart; the caller then shows the
    template instead."""
    parts = _POLL_LOOP_PARTS.match(command.strip())
    if not parts:
        return None
    cond = parts.group("cond").strip()
    # `until C` loops while C is false, so it stops when C succeeds: `C && break`.
    # `while C` stops when C fails: `C || break`. A leading `!` flips either.
    stop_on_success = parts.group("kw") == "until"
    if cond.startswith("! "):
        cond = cond[2:].strip()
        stop_on_success = not stop_on_success
    joiner = "&&" if stop_on_success else "||"
    sleep = _POLL_SLEEP_SECS.search(parts.group("body"))
    secs = float(sleep.group(1)) if sleep else 5.0
    count = max(1, round(_POLL_BOUND_SECS / secs)) if secs > 0 else 240
    return (
        f"{parts.group('pre')}for i in $(seq {count}); do {cond} {joiner} break; "
        f"{parts.group('body').strip()}; done{parts.group('post')}"
    )


def unbounded_background_poll_text(command, backgrounded):
    """The reason and next action for an unbounded poll loop.

    One text for the refusal and the notice, so the two forms cannot describe
    the hazard differently."""
    rewrite = bounded_poll_rewrite(command) or (
        "for i in $(seq 240); do <condition> && break; sleep 5; done; <follow-up>"
    )
    where = (
        "backgrounded, so if its condition never comes true it never exits, its "
        "completion notification never fires, and nothing re-invokes you"
        if backgrounded
        else "if its condition never comes true it runs until this call's timeout"
    )
    reason = (
        f"this is a wait loop with no time limit — {where}. VM 7 idled 79 minutes "
        f"on exactly this shape (2026-11-09)."
    )
    next_action = (
        f"relaunch it with a bound, which exits within ~20 minutes either way:\n"
        f"    {rewrite}\n"
        f"  Waiting on a codeyam command? Use `{cli_command()} editor wait-for "
        f"<task-id>` instead of a loop."
    )
    pid = _kill_zero_pid(command)
    if pid:
        next_action += (
            f"\n  `kill -0` also succeeds on a finished-but-unreaped (zombie) "
            f"process, so this loop can run its whole bound. Use "
            f"`{cli_command()} editor wait-for --command <cmd>` for a codeyam "
            f"command, or `{cli_command()} editor pid-status {pid}`."
        )
    return reason, next_action


_KILL_ZERO = re.compile(r"\bkill\s+-0\s+(\S+)")


def _kill_zero_pid(command):
    """The pid a `while kill -0 <pid>` / `until ! kill -0 <pid>` loop watches,
    or `None` when the loop's condition is not a `kill -0` probe.

    `kill -0` reports a zombie as alive, so a bounded loop over a finished but
    unreaped sync ran its full ~20 minutes (VM18 `192e8d90`, 2026-12-03)."""
    parts = _POLL_LOOP_PARTS.match((command or "").strip())
    if not parts:
        return None
    probe = _KILL_ZERO.search(parts.group("cond"))
    return probe.group(1) if probe else None


def _workflow_in_flight(project_dir):
    """True when the editor is active and a workflow step is recorded — the
    state in which nobody is watching the pane between agent turns."""
    return bool(os.environ.get("CODEYAM_EDITOR_ACTIVE")) and os.path.exists(
        os.path.join(project_dir, ".codeyam", "editor-step.json")
    )


def _unbounded_poll_guard(project_dir, tool_input, call):
    """Refuse or flag a Bash call that is a wait loop with no time limit.

    Refused only when it can strand an unattended session: backgrounded (a
    foreground loop is bounded by the call's own timeout) AND inside a
    workflow. Anywhere else it is a notice, and a bounded loop passes."""
    command = tool_input.get("command", "")
    if not unbounded_background_poll(command):
        return
    backgrounded = bool(tool_input.get("run_in_background"))
    reason, next_action = unbounded_background_poll_text(command, backgrounded)
    if backgrounded and _workflow_in_flight(project_dir):
        block(
            project_dir,
            "unbounded-background-poll",
            reason,
            next_action,
            evidence=(
                "run_in_background is true, a workflow step is in flight, and "
                "the loop carries no timeout, seq/arithmetic counter, or $SECONDS bound"
            ),
            call=call,
        )
    notice("unbounded-poll", f"NOTE: {reason}\n  Next: {next_action}")


# `pkill` in command position. It shares `pgrep`'s flag set, so its operand is
# read by `_pgrep_full_pattern` too.
_PKILL_CALL = re.compile(r"(?:\A|[\n;|&(`]|\$\()\s*(?:sudo\s+)?pkill\b([^;|&\n()`]*)")

# A `kill` in command position, whatever its arguments.
_KILL_VERB = re.compile(r"(?:\A|[\n;|&(`]|\$\(|\bdo\b|\bthen\b)\s*(?:sudo\s+)?kill\b")

# The two pid-list producers that scan full argv when piped through a filter:
# `ps` (whose `grep PAT` / `awk '/PAT/'` stage is the matcher) and `pgrep -f`.
_PS_CALL = re.compile(r"(?:\A|[\n;|&(`]|\$\()\s*ps\b")
_GREP_PATTERN_STAGE = re.compile(r"^\s*(?:grep|egrep)\b(?P<args>.*)$", re.DOTALL)
_AWK_REGEX = re.compile(r"/((?:[^/\\]|\\.)+)/")


def _substitutions(command):
    """`(start, inner)` for every `$(…)` and backtick substitution in
    `command`, outermost first. Paren-depth counted, so a nested `$(…)` stays
    inside its parent's text."""
    found = []
    index = 0
    while index < len(command):
        if command.startswith("$(", index):
            depth = 0
            for end in range(index + 1, len(command)):
                depth += (command[end] == "(") - (command[end] == ")")
                if depth == 0:
                    found.append((index, command[index + 2:end]))
                    break
            index += 2
            continue
        if command[index] == "`":
            end = command.find("`", index + 1)
            if end == -1:
                break
            found.append((index, command[index + 1:end]))
            index = end + 1
            continue
        index += 1
    return found


def _source_patterns(source):
    """The full-argv patterns a pid-list producer `source` matches against:
    every `pgrep -f` operand, and — when it runs `ps` — every `grep PAT` /
    `awk '/PAT/'` filter. `grep -v` stages exclude rather than match."""
    patterns = [_pgrep_full_pattern(call) for call in _pgrep_calls(source)]
    patterns = [p for p in patterns if p]
    if _PS_CALL.search(source):
        for stage in source.split("|"):
            grep = _grep_stage_pattern(stage)
            if grep:
                patterns.append(grep)
            elif re.match(r"^\s*awk\b", stage):
                patterns.extend(_AWK_REGEX.findall(stage))
    return patterns


def _grep_stage_pattern(stage):
    """The pattern a `grep PAT` pipeline stage selects lines by, or None — for
    a stage that is not a grep, an inverted one (`grep -v`, which EXCLUDES),
    one with no operand, or one that does not tokenize."""
    grep = _GREP_PATTERN_STAGE.match(stage)
    if not grep:
        return None
    try:
        tokens = shlex.split(grep.group("args"), posix=True)
    except ValueError:
        return None
    flags = [t for t in tokens if t.startswith("-")]
    if "--invert-match" in flags or any("v" in f for f in flags if not f.startswith("--")):
        return None
    operands = [t for t in tokens if not t.startswith("-")]
    return operands[0] if operands else None


def _kill_fed_sources(command):
    """The pid-producing text whose output `command` hands to a kill.

    Three shapes: a substitution that is an argument of `kill` (`kill
    $(pgrep -f X)`) or the list of a `for` loop whose body kills; and a
    pipeline that ends in `xargs … kill`, whose earlier stages are the
    source."""
    sources = []
    for start, inner in _substitutions(command):
        prefix = command[:start]
        stage = re.split(r"[\n;|&]", prefix)[-1]
        if _KILL_VERB.search(stage):
            sources.append(inner)
            continue
        if re.search(r"\bfor\s+\w+\s+in\s*$", prefix):
            body = re.search(r"\bdo\b(.*?)\bdone\b", command[start:], re.DOTALL)
            if body and _KILL_VERB.search(body.group(0)):
                sources.append(inner)
    for pipeline in _pipelines(command):
        if len(pipeline) > 1 and re.match(r"^\s*(?:sudo\s+)?xargs\b.*\bkill\b", pipeline[-1]):
            sources.append("|".join(pipeline[:-1]))
    return sources


def self_matching_kill(command):
    """Return the pattern of a process kill that will match its own shell.

    `pkill -f PAT` and every `pgrep -f`/`ps | grep` pid list fed to `kill`
    match each process's FULL argv — and the `bash -c` running this command
    carries PAT in its argv, because PAT is written in it. So the kill takes
    the agent's own shell, mid-command, along with the rest of the call.
    Observed four times on one VM (exit 144): `pkill -f 'debug/cadyam' ; …`.

    The exemptions are `self_matching_pgrep_loop`'s, for the same reasons:
    `-x` (a name, never a long command line), a pattern that does not match
    its own text (the bracket trick `[d]ebug/cadyam`), and a command that
    already excludes its own pid (`$$`)."""
    if not command or "kill" not in command or "$$" in command:
        return None
    shell = elide_heredoc_bodies(command, keep_programs=False)
    candidates = [_pgrep_full_pattern(m.group(1)) for m in _PKILL_CALL.finditer(shell)]
    candidates = [p for p in candidates if p]
    for source in _kill_fed_sources(shell):
        candidates.extend(_source_patterns(source))
    for pattern in candidates:
        try:
            if re.search(pattern, command):
                return pattern
        except re.error:
            if pattern in command:
                return pattern
    return None


def self_matching_kill_refusal(pattern):
    """`(reason, next_action)` for a self-matching kill — a refusal, not the
    loop guard's notice. A notice travels beside an ALLOWED call, and this
    call's first act is to kill the shell that would have read it: the
    evidence is the notice arriving and the shell dying anyway."""
    reason = (
        f"guardrail, not a breakage — this command kills processes whose FULL "
        f"command line matches {pattern!r}, and the shell running this command "
        f"has that text in its own command line, so it would kill itself "
        f"mid-command (exit 144) and take the rest of the call with it."
    )
    next_action = (
        f"match the program NAME instead (`pkill -x <name>` / `pgrep -x "
        f"<name>`), or use the bracket form so the pattern cannot match its own "
        f"text (`pkill -f '[d]ebug/cadyam'` for `debug/cadyam`), or kill a PID "
        f"you already have (`kill <pid>`)."
    )
    return reason, next_action


# ── write-target resolution ────────────────────────────────────────────
#
# The scripted-rewrite guard falls back to "every tracked path the command
# MENTIONS" whenever a write target is opaque. That fallback is right for a
# target that genuinely cannot be known, and wrong for the two shapes that
# used to reach it needlessly (four refusals in one session, 2026-09-18):
#
#   - a target held in a variable bound to a string literal in the same
#     command — `p = '.codeyam/tmp/batch.json'` … `open(p, 'w')`, or
#     `P=/tmp/notes.md` … `sed -i '' 's#a.rs#b.rs#' "$P"`. Resolving the
#     binding makes the target explicit, so the write is judged on what it
#     actually writes rather than on the tracked paths it merely mentions;
#   - a write construct that is itself DATA — inside a Python/JS string
#     literal or comment, or inside a quoted argument or heredoc handed to a
#     program that does not execute it. Quoting `open(p, 'w')` in order to
#     test, log or describe the guard is not a write.
#
# Both narrow only what counts as a target. Every case this cannot settle
# still falls through to the mention scan, so the failure direction stays a
# refusal, never an unguarded rewrite.

# Interpreters whose code this guard can read string literals in.
_JS_INTERPRETERS = frozenset(("node", "nodejs", "bun", "deno", "tsx", "ts-node"))
# Programs that may execute text the lexer below sees only as a quoted word
# (`bash -c "…"`, `ssh host "…"`, `ruby -e '…'`). Their presence anywhere in a
# command means a quoted word can no longer be assumed to be data.
_EXECUTING_PROGRAMS = frozenset(
    (
        "bash", "sh", "zsh", "ksh", "dash", "fish", "eval", "source", "exec",
        "ssh", "su", "watch", "parallel", "docker", "podman", "kubectl",
        "script", "tmux", "screen", "ruby", "perl", "php", "lua", "osascript",
    )
)
# Code that can run a string as code. A literal in such a program may be the
# program, so its literals are not treated as data.
_DYNAMIC_EXECUTION = re.compile(
    r"\b(?:exec|eval|compile|Function|system|popen|subprocess|child_process|"
    r"execSync|execFile|spawn|spawnSync|runpy)\b"
)
# Python string prefixes that do not interpolate. `f` does, so an f-string is
# never data.
_PY_LITERAL_PREFIXES = frozenset(("", "r", "u", "b", "br", "rb"))
# A shell redirection token, which is never a script operand.
_REDIRECT_TOKEN = re.compile(r"^[0-9&]*[<>]")
_BARE_IDENTIFIER = re.compile(r"^[A-Za-z_$][A-Za-z0-9_$]*$")
# An interpreter's own positional argument — `sys.argv[1]`, `process.argv[2]`.
_ARGV_REFERENCE = re.compile(r"(?P<module>sys|process)\.argv\s*\[\s*(?P<index>\d+)\s*\]")
_PYTHON_PROGRAM = re.compile(r"^python(?:\d+(?:\.\d+)?)?$")
# Python flags that take no argument, so a script operand can still be found
# past them. Anything else makes the argv layout unknowable.
_PYTHON_BARE_FLAGS = frozenset("bBdEiIOqsSuv")
# A redirection operator with its target in the NEXT token (`<< 'PY'`, `2> f`).
_BARE_REDIRECT = re.compile(r"^[0-9&]*(?:<<-?|<<<|<|>>|>|&>)$")
# The end of a statement right after an assignment's literal — so `p = 'a' + x`
# is not read as binding `p` to `'a'`.
_STATEMENT_END = re.compile(r"""[ \t]*(?:$|[;\n#]|//|["'`][ \t]*(?:$|[;\n|&)]))""")
_MAX_RESOLVED_TARGETS = 16


def _lex_shell_words(command):
    """Position-aware shell lexing: `(commands, heredocs)`, or None for a
    command this lexer does not model (`$'…'` quoting, an unterminated quote).

    `commands` is a list of word lists, split where `_split_commands` splits.
    Each word is `(text, start, end, quoted)`: `text` is the unquoted value
    and `quoted` lists the `(inner_start, inner_end, quote_char)` raw ranges
    of its quoted parts. `heredocs` lists `(command_index, body_start,
    body_end)` for every heredoc body, attributed to the command that opened
    it. Unlike `_split_commands`, nothing is elided — positions index the raw
    command, which is what a construct match is reported against."""
    if "$'" in command:
        return None
    commands = [[]]
    heredocs = []
    pending = []
    chars = []
    quoted = []
    start = None
    i = 0
    n = len(command)

    def end_word(end):
        nonlocal chars, quoted, start
        if start is not None:
            commands[-1].append(("".join(chars), start, end, quoted))
        chars, quoted, start = [], [], None

    while i < n:
        ch = command[i]
        if ch in "'\"":
            if start is None:
                start = i
            j = i + 1
            while j < n and command[j] != ch:
                if ch == '"' and command[j] == "\\" and j + 1 < n:
                    j += 1
                    if command[j] not in '"\\$`\n':
                        chars.append("\\")
                chars.append(command[j])
                j += 1
            if j >= n:
                return None
            quoted.append((i + 1, j, ch))
            i = j + 1
            continue
        if ch == "\\":
            if command[i + 1:i + 2] == "\n":
                i += 2
                continue
            if start is None:
                start = i
            if i + 1 < n:
                chars.append(command[i + 1])
            i += 2
            continue
        if command.startswith("<<", i) and not command.startswith("<<<", i):
            end_word(i)
            cursor = i + 2
            strip_tabs = command[cursor:cursor + 1] == "-"
            if strip_tabs:
                cursor += 1
            while cursor < n and command[cursor] in " \t":
                cursor += 1
            if command[cursor:cursor + 1] == "\\":
                cursor += 1
            delimiter, cursor = _heredoc_delimiter(command, cursor)
            if delimiter:
                pending.append((delimiter, strip_tabs, len(commands) - 1))
            i = max(cursor, i + 2)
            continue
        if ch == "\n":
            end_word(i)
            i += 1
            for delimiter, strip_tabs, owner in pending:
                body_start = i
                while True:
                    line_end = command.find("\n", i)
                    if line_end == -1:
                        line_end = n
                    line = command[i:line_end]
                    candidate = line.lstrip("\t") if strip_tabs else line
                    if candidate.rstrip() == delimiter or line_end >= n:
                        body_end = i if candidate.rstrip() == delimiter else n
                        heredocs.append((owner, body_start, body_end))
                        i = line_end + 1
                        break
                    i = line_end + 1
            pending = []
            commands.append([])
            continue
        if ch in " \t":
            end_word(i)
            i += 1
            continue
        if ch in _COMMAND_SEPARATORS and not _is_redirection_ampersand(command, i):
            end_word(i)
            commands.append([])
            i += 1
            continue
        if start is None:
            start = i
        chars.append(ch)
        i += 1
    end_word(n)
    for _, strip_tabs, owner in pending:
        heredocs.append((owner, n, n))
    return commands, heredocs


def _redirect_word_count(tok):
    """How many words the redirect `tok` occupies: 2 when its target is the
    next word (`> out`, `2>> log`), 1 when it is attached (`>out`, `2>&1`)."""
    return 2 if tok.rstrip("0123456789&<>") == "" and tok[-1] in "<>" else 1


def _interpreter_code_source(texts, index, lang):
    """Where the interpreter at `texts[index]` reads its program from:
    `("arg", word_index)` for `-c`/`-e` code, `("stdin", None)`,
    `("file", word_index)` for a script operand, or `("file", None)` for a
    module (`-m`) or an operand this cannot place."""
    j = index + 1
    while j < len(texts):
        tok = texts[j]
        if _REDIRECT_TOKEN.match(tok):
            j += _redirect_word_count(tok)
            continue
        if tok == "-":
            return ("stdin", None)
        if lang == "py":
            if not tok.startswith("--") and re.match(r"^-[A-Za-z]*c$", tok):
                return ("arg", j + 1) if j + 1 < len(texts) else ("file", None)
            if tok == "-m":
                return ("file", None)
            if tok in ("-W", "-X", "-Q"):
                j += 2
                continue
        elif tok in ("-e", "--eval", "-p", "--print", "-pe") or (
            tok == "eval" and texts[index] == "deno"
        ):
            return ("arg", j + 1) if j + 1 < len(texts) else ("file", None)
        if tok.startswith("-"):
            j += 1
            continue
        return ("file", j)
    return ("stdin", None)


def _shell_script_operand(texts, index):
    """The word index of the script a shell at `texts[index]` runs (`bash
    fix.sh`), or None when it runs `-c` code, reads stdin, or names none. The
    shell sibling of `_interpreter_code_source`, kept apart so the Python/JS
    rules stay unchanged."""
    j = index + 1
    while j < len(texts):
        tok = texts[j]
        if _REDIRECT_TOKEN.match(tok):
            j += _redirect_word_count(tok)
            continue
        if tok in ("-", "--") or (tok.startswith("-") and ("c" in tok or "s" in tok)):
            return None
        if tok in ("-o", "-O", "+o", "+O"):
            j += 2
            continue
        if tok.startswith(("-", "+")):
            j += 1
            continue
        return j
    return None


def _script_operand(texts):
    """`(word_index, lang)` of the script file the program in command position
    of a lexed command runs, or None when it runs none — `-c` code, stdin, a
    module, or a bare program name that is not an interpreter.

    Three spellings run a script without naming an interpreter, and each is a
    script run: sourcing it (`. x.sh`, `source x.sh`) and executing it by path
    (`./x.sh`, `scripts/x.sh`). A path-qualified program is read by its
    extension; a compiled binary is excluded later, by its content.

    A parse-only check (`node --check x.mjs`, `bash -n x.sh`) runs nothing, so
    it names no script either — see `_runs_parse_only`."""
    wi = _command_word_index(texts)
    if wi is None:
        return None
    lang = _interpreter_lang(_program_name(texts[wi]))
    if lang is None:
        found = _unnamed_interpreter_operand(texts, wi)
        if found is None:
            return None
        operand, lang = found
    elif _runs_parse_only(texts, wi):
        return None
    elif lang == "sh":
        operand = _shell_script_operand(texts, wi)
    else:
        kind, operand = _interpreter_code_source(texts, wi, lang)
        if kind != "file":
            return None
    if operand is None or not texts[operand]:
        return None
    return operand, lang


# Interpreters whose `--check` / `-c` parses the script and exits without running
# it. Bun and Deno spell their checks differently, so they are not listed.
_NODE_PROGRAMS = frozenset(("node", "nodejs"))


def _runs_parse_only(texts, wi):
    """True when the interpreter at `texts[wi]` is asked only to PARSE its
    script: `node --check` / `node -c`, or a shell option cluster carrying `n`
    (`bash -n`, `sh -nv`). Only the options before the operand are read, so a
    `-c` the script itself receives does not count. (`python -m py_compile` and
    `ruby -c` already name no script operand.)

    VM 29 8bf78016 ran `node --check scripts/issues.mjs && echo syntax-ok`; the
    guard read the script, found a write in it, and refused a command that
    executed none of it — so the agent dropped the syntax check."""
    program = _program_name(texts[wi])
    for tok in texts[wi + 1:]:
        if not tok.startswith("-") or tok in ("-", "--"):
            return False
        if program in _NODE_PROGRAMS and tok in ("--check", "-c"):
            return True
        if program in _SCRIPT_INTERPRETERS and re.match(r"^-[A-Za-z]*n[A-Za-z]*$", tok):
            return True
    return False


def _interpreter_lang(program):
    """The language `program` (a bare name, see `_program_name`) interprets —
    `"py"`, `"js"` or `"sh"` — or None when it is not a script interpreter."""
    if _PYTHON_INTERPRETER.match(program):
        return "py"
    if program in _JS_INTERPRETERS:
        return "js"
    if program in _SCRIPT_INTERPRETERS:
        return "sh"
    return None


def _unnamed_interpreter_operand(texts, wi):
    """`(operand_index, lang)` when the word at `wi` — not an interpreter — runs
    a script anyway: `.`/`source` run their operand as shell, and a
    path-qualified program (`./x.py`, `scripts/x.sh`) is itself the script, read
    in the language its extension names (shell when it names none). A bare
    program name (`grep`) runs no script, so None. `operand_index` is None for
    a `source` with nothing after it."""
    word = texts[wi]
    if word in _SOURCE_BUILTINS:
        return (wi + 1 if wi + 1 < len(texts) else None), "sh"
    if "/" in word:
        extension = os.path.splitext(_program_name(word))[1]
        return wi, _SCRIPT_EXTENSION_LANGS.get(extension, "sh")
    return None


def _script_operands(command):
    """`(path, position, lang)` for every script file an interpreter in
    `command` runs: `python3 [-I] x.py`, `node x.js`, `bash x.sh`. `path` is the
    operand as written, `position` its raw index (for `_cd_directory`), and
    `lang` `"py"`, `"js"` or `"sh"`. Only an interpreter in command position
    counts, so `grep python3 tool.py` names no script."""
    lexed = _lex_shell_words(command)
    if lexed is None:
        return []
    operands = []
    for words in lexed[0]:
        found = _script_operand([w[0] for w in words])
        if found:
            operand, lang = found
            operands.append((words[operand][0], words[operand][1], lang))
    return operands


def _same_file(a, b):
    """True when two shell paths, each already joined onto the directory it was
    written in, name the same file."""
    return os.path.normpath(a) == os.path.normpath(b)


def _redirect_target(texts):
    """The file a lexed command truncates or appends to with `>`/`>>`, or None."""
    for wi, tok in enumerate(texts):
        match = re.match(r"^[0-9&]*>>?(.*)$", tok)
        if not match:
            continue
        if match.group(1):
            return match.group(1)
        if wi + 1 < len(texts):
            return texts[wi + 1]
    return None


def _code_literal_spans(command, region, lang):
    """Raw `(start, end)` spans of the string literals and comments in the
    code `region` — a list of `(char, raw_index)` pairs, already shell-
    unescaped. None when the code runs strings as code, or when a literal
    does not terminate: either way nothing in it can be called data."""
    text = "".join(ch for ch, _ in region)
    if _DYNAMIC_EXECUTION.search(text):
        return None
    local = []
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        comment = (lang == "py" and ch == "#") or (lang == "js" and text.startswith("//", i))
        if comment:
            end = text.find("\n", i)
            end = n if end == -1 else end
            local.append((i, end))
            i = end
            continue
        if lang == "js" and text.startswith("/*", i):
            end = text.find("*/", i + 2)
            if end == -1:
                return None
            local.append((i, end + 2))
            i = end + 2
            continue
        if ch in "'\"" or (lang == "js" and ch == "`"):
            k = i
            while k > 0 and text[k - 1].isalpha():
                k -= 1
            prefix = text[k:i].lower()
            if lang != "py" or (k > 0 and (text[k - 1].isalnum() or text[k - 1] == "_")):
                prefix, k = "", i
            delimiter = ch * 3 if lang == "py" and text.startswith(ch * 3, i) else ch
            j = i + len(delimiter)
            while j < n and not text.startswith(delimiter, j):
                if text[j] == "\\":
                    j += 1
                elif text[j] == "\n" and len(delimiter) == 1 and ch != "`":
                    return None
                j += 1
            if j >= n:
                return None
            end = j + len(delimiter)
            interpolates = (
                prefix not in _PY_LITERAL_PREFIXES
                if lang == "py"
                else ch == "`" and "${" in text[i:end]
            )
            if not interpolates:
                local.append((k, end))
            i = end
            continue
        i += 1
    return [(region[s][1], region[e - 1][1] + 1) for s, e in local if e > s]


def _quoted_region(command, word):
    """The code inside `word` when it is ONE quoted string, as `(char,
    raw_index)` pairs with the shell's double-quote escapes undone. None for
    a word that is unquoted or pieced together from several parts."""
    _, start, end, quoted = word
    if len(quoted) != 1:
        return None
    inner_start, inner_end, quote = quoted[0]
    if inner_start != start + 1 or inner_end != end - 1:
        return None
    region = []
    i = inner_start
    while i < inner_end:
        if quote == '"' and command[i] == "\\" and i + 1 < inner_end and command[i + 1] in '"\\$`':
            i += 1
        region.append((command[i], i))
        i += 1
    return region


def _command_word_index(texts):
    """The index of the word a lexed command runs, past wrappers and
    assignments, or None when every word is one of those."""
    for wi, tok in enumerate(texts):
        if tok in _COMMAND_PREFIXES or _ASSIGNMENT.match(tok):
            continue
        return wi
    return None


def _command_program(texts):
    """The program a lexed command runs, past wrappers and assignments."""
    wi = _command_word_index(texts)
    return "" if wi is None else _program_name(texts[wi])


def _heredocs_run_as_scripts(command, commands, owners):
    """`{owner: lang}` for each heredoc owner in `owners` that redirects its
    body into a file a py/js interpreter elsewhere in `command` runs.

    `cat > x.py <<'EOF' … EOF` then `python3 x.py`: the body is the program the
    interpreter runs, so it is code, not the data a bare `cat` makes it. A
    shell-run body needs no entry — `bash` already fails the command closed."""
    run_as = {}
    scripts = _script_operands(command)
    for owner in owners:
        words = commands[owner]
        target = _redirect_target([w[0] for w in words]) if words else None
        if not target:
            continue
        written = _join_onto(_cd_directory(command, words[0][1]), [target])[0]
        for path, position, lang in scripts:
            if lang not in ("py", "js"):
                continue
            if words[0][1] <= position < words[-1][2]:
                continue
            ran = _join_onto(_cd_directory(command, position), [path])[0]
            if _same_file(written, ran):
                run_as[owner] = lang
    return run_as


def write_construct_data_spans(command):
    """Raw `(start, end)` spans of `command` in which a write construct is
    DATA rather than a write, so the scripted-rewrite guard can skip it.

    Two kinds, and each fails closed:

    - A string literal or comment inside code an interpreter runs — a
      `python3 -c` argument or a `python3 - <<'EOF'` body. Skipped when that
      code can run strings as code (`exec`, `subprocess`, …).
    - A quoted argument, or a heredoc body, handed to a program that does not
      execute it — a `git commit -m` message, an `echo`, a `cat` heredoc.
      Skipped entirely when ANY word of the command could execute text: a
      shell, `eval`, `ssh`, an interpreter reading code from its stdin, or a
      double-quoted string carrying a command substitution.

    Everything else stays in scope, exactly as before."""
    lexed = _lex_shell_words(command)
    if lexed is None:
        return []
    commands, heredocs = lexed
    heredoc_owners = {owner for owner, _, _ in heredocs}
    spans = []
    code_words = set()
    stdin_code = {}
    fail_closed = False
    for ci, words in enumerate(commands):
        texts = [w[0] for w in words]
        for wi, tok in enumerate(texts):
            program = _program_name(tok)
            if _PYTHON_INTERPRETER.match(program):
                lang = "py"
            elif program in _JS_INTERPRETERS:
                lang = "js"
            else:
                if program in _EXECUTING_PROGRAMS:
                    fail_closed = True
                continue
            kind, code_index = _interpreter_code_source(texts, wi, lang)
            if kind == "arg":
                code_words.add((ci, code_index))
                region = _quoted_region(command, words[code_index])
                literal = _code_literal_spans(command, region, lang) if region else None
                spans.extend(literal or [])
            elif kind == "stdin":
                if ci in heredoc_owners:
                    stdin_code[ci] = lang
                else:
                    fail_closed = True
    stdin_code.update(
        _heredocs_run_as_scripts(command, commands, heredoc_owners - set(stdin_code))
    )
    for owner, body_start, body_end in heredocs:
        if owner in stdin_code:
            region = [(command[i], i) for i in range(body_start, body_end)]
            spans.extend(_code_literal_spans(command, region, stdin_code[owner]) or [])
        elif not fail_closed:
            texts = [w[0] for w in commands[owner]]
            if _command_program(texts) in _HEREDOC_DATA_CONSUMERS:
                spans.append((body_start, body_end))
    if fail_closed:
        return spans
    for ci, words in enumerate(commands):
        for wi, word in enumerate(words):
            if (ci, wi) in code_words:
                continue
            for inner_start, inner_end, quote in word[3]:
                inner = command[inner_start:inner_end]
                if quote == '"' and ("$(" in inner or "`" in inner):
                    continue
                spans.append((inner_start, inner_end))
    return spans


def _in_spans(position, spans):
    return any(start <= position < end for start, end in spans)


def _literal_value(command, index):
    """The string literal starting at `command[index]` and the index past it,
    when it is a plain literal ending its statement — optionally wrapped as
    `Path("…")`. None for anything computed, escaped or interpolated."""
    wrapped = re.match(r"(?:pathlib\.)?Path\s*\(\s*", command[index:])
    if wrapped:
        index += wrapped.end()
    quote = command[index:index + 1]
    if quote not in ("'", '"'):
        return None
    end = command.find(quote, index + 1)
    if end == -1:
        return None
    value = command[index + 1:end]
    if not value or "\\" in value or "\n" in value:
        return None
    end += 1
    if wrapped:
        close = re.match(r"\s*\)", command[end:])
        if not close:
            return None
        end += close.end()
    if not _STATEMENT_END.match(command, end):
        return None
    return value


def _without_redirections(tokens):
    """`tokens` with every shell redirection and its target removed, so a
    heredoc opener (`<<'PY'`, `<< PY`) is never read as a positional argument."""
    kept = []
    skip = False
    for tok in tokens:
        if skip:
            skip = False
        elif _BARE_REDIRECT.match(tok):
            skip = True
        elif not _REDIRECT_TOKEN.match(tok):
            kept.append(tok)
    return kept


def _python_argv(args):
    """The `sys.argv` a `python` invoked with `args` sees, or None when an
    option is not understood well enough to lay it out."""
    for i, tok in enumerate(args):
        if tok == "-" or not tok.startswith("-"):
            return args[i:]
        flags = tok[1:]
        if flags.endswith("c") and set(flags[:-1]) <= _PYTHON_BARE_FLAGS:
            return ["-c"] + args[i + 2:] if i + 1 < len(args) else None
        if not flags or not set(flags) <= _PYTHON_BARE_FLAGS:
            return None
    return None


def _node_argv(args):
    """The `process.argv` a `node` invoked with `args` sees, or None when an
    option is not understood well enough to lay it out. `node -e CODE a` puts
    `a` at index 1; `node - a` and `node script a` put it at index 2."""
    for i, tok in enumerate(args):
        if tok in ("-e", "--eval", "-p", "--print"):
            return ["node"] + args[i + 2:] if i + 1 < len(args) else None
        if tok == "-" or not tok.startswith("-"):
            return ["node"] + args[i:]
        return None
    return None


def _argv_is_read_only(command):
    """True when every mention of `argv` in `command` is a read of one element
    (`sys.argv[1]`, `process.argv[2]`) that is not assigned to.

    A script that can CHANGE its argv before writing — `sys.argv[1] =
    "<tracked>"`, `from sys import argv`, `a = sys.argv` — makes the shell
    argument say nothing about the file it opens, so resolving through it
    would name the wrong file and could let a tracked write pass."""
    references = list(_ARGV_REFERENCE.finditer(command))
    if len(references) != len(re.findall(r"\bargv\b", command)):
        return False
    return not any(
        re.match(r"\s*(?://|\*\*|<<|>>|[-+*/%|&^@])?=(?!=)", command[ref.end():])
        for ref in references
    )


def _interpreter_invocations(command, module):
    """The arguments of every `python*` (module `sys`) or `node` (module
    `process`) invocation in `command`, redirections removed — or None when a
    segment that may hold one cannot be tokenized."""
    is_program = (
        _PYTHON_PROGRAM.match if module == "sys"
        else lambda name: name in ("node", "nodejs")
    )
    invocations = []
    for segment in _split_commands(command):
        try:
            tokens = shlex.split(segment, posix=True)
        except ValueError:
            if re.search(r"\b(?:python|node)", segment):
                return None
            continue
        for i, tok in enumerate(tokens):
            if is_program(tok.rsplit("/", 1)[-1]) and _in_command_position(tokens, i):
                invocations.append(_without_redirections(tokens[i + 1:]))
    return invocations


def interpreter_argument(command, module, index):
    """The literal paths `sys.argv[index]` (module `sys`) or
    `process.argv[index]` (module `process`) holds when `command` runs — or
    None when that cannot be proven.

    Proven only when argv is never mutated (`_argv_is_read_only`), `command`
    invokes exactly ONE interpreter of that family, its options are all
    understood, and the argument is a literal or a shell variable bound to
    literals in the same command. This is the hop that makes `F=<path>` …
    `python3 - "$F"` … `open(sys.argv[1], "w")` legible. Every doubt resolves
    to None — opaque — which keeps the conservative fallback: a wrong index
    would name the wrong file and could let a tracked write pass."""
    if index < 1 or not _argv_is_read_only(command):
        return None
    invocations = _interpreter_invocations(command, module)
    if not invocations or len(invocations) != 1:
        return None
    layout = _python_argv if module == "sys" else _node_argv
    argv = layout(invocations[0])
    if argv is None or index >= len(argv):
        return None
    return _expand_shell_operand(command, argv[index])


def _argv_value(command, index):
    """The paths an `sys.argv[N]` / `process.argv[N]` expression starting at
    `command[index]` resolves to, when it is the whole statement — else None."""
    match = _ARGV_REFERENCE.match(command, index)
    if not match or not _STATEMENT_END.match(command, match.end()):
        return None
    return interpreter_argument(command, match.group("module"), int(match.group("index")))


def resolve_identifier(command, name, _seen=frozenset()):
    """Every string literal `name` is bound to in `command` — a Python or JS
    variable (`p = "…"`) — or None when it cannot be resolved.

    Resolved only when EVERY binding of `name` is a plain literal assignment.
    Any other binding form — a computed value, a loop target, a parameter, an
    import, `as p`, tuple unpacking, an augmented assignment — makes it
    unresolvable. Several literal bindings resolve to all of their values,
    since a loop may reach any of them: an extra candidate can only add a
    refusal, never remove one."""
    if not _BARE_IDENTIFIER.match(name):
        return None
    ident = re.escape(name)
    bound = rf"(?<![\w.$]){ident}(?![\w$])"
    other_bindings = (
        rf"\bfor\b[^\n;:]*?{bound}[^\n;:]*?\b(?:in|of)\b",
        rf"\bas\s+{ident}(?![\w$])",
        rf"\b(?:def|class|function)\s+{ident}(?![\w$])",
        rf"\bdef\s+\w+\s*\([^)]*{bound}",
        rf"\bfunction\b[^(\n]*\([^)]*{bound}",
        rf"\blambda\b[^:\n]*{bound}[^:\n]*:",
        rf"\([^()\n]*{bound}[^()\n]*\)\s*=>",
        rf"{bound}\s*=>",
        rf"\b(?:import|global|nonlocal)\b[^\n;]*{bound}",
        # Unpacking: `p, q = …`, `a, p = …`, `[a, p] = …` — anchored at a
        # statement start so `open(p, mode="w")` is not read as one.
        rf"(?:^|[;\n\"'])\s*(?:(?:const|let|var)\s+)?[\[(]?\s*{ident}(?![\w$])\s*,[^=\n;]*=(?![=>])",
        rf"(?:^|[;\n\"'])\s*(?:(?:const|let|var)\s+)?[\[(]?\s*(?:[\w$*.]+\s*,\s*)+"
        rf"{ident}(?![\w$])[^=\n;]*=(?![=>])",
        rf"\{{[^}}\n]*{bound}[^}}\n]*\}}\s*=(?![=>])",
        rf"{bound}\s*(?:\*\*|//|>>|<<|\?\?|\|\||&&|[-+*/%|&^:@])=",
        rf"{bound}\s*:[^=\n]*=(?![=>])",
    )
    if any(re.search(pattern, command) for pattern in other_bindings):
        return None
    values = []
    assignment = re.compile(rf"(?<![\w.$])(?:(?:const|let|var)\s+)?{ident}\s*=(?![=>])\s*")
    seen = _seen | {name}
    for match in assignment.finditer(command):
        value = _literal_value(command, match.end())
        resolved = [value] if value is not None else _argv_value(command, match.end())
        if resolved is None:
            resolved = _concatenation_value(command, match.end(), seen)
        if resolved is None:
            return None
        values.extend(v for v in resolved if v not in values)
    return values or None


# `<ident> + "<literal>"`, and `os.path.join(<ident>, "<literal>", …)`.
_CONCATENATION = re.compile(r"(?P<ident>[A-Za-z_$][\w$]*)\s*\+\s*(?P<rest>.+)", re.DOTALL)
_PATH_JOIN = re.compile(r"(?:os\.)?path\.join\s*(?=\()")


def _concatenated_paths(command, expr, seen=frozenset()):
    """The paths `expr` names when it is `ident + "literal"` or
    `os.path.join(ident, "literal", …)` and `ident` resolves
    (`resolve_identifier`, which follows `= sys.argv[N]`) — else None.

    VM19 e1e05d73 wrote `p = w + '/crates/…/step.rs'` with `w = sys.argv[1]`
    bound to a scratch worktree, and was refused as rewriting the project's
    tracked `step.rs`. Resolving the concatenation lets the guard judge the
    real target; one that lands inside the project is still judged against
    git, so it is still refused. Any unresolved part answers None (opaque)."""
    expr = expr.strip()
    parts = _path_join_parts(expr) if _PATH_JOIN.match(expr) else _plus_concat_parts(expr)
    if parts is None:
        return None
    head, join, tail = parts
    if not _BARE_IDENTIFIER.match(head) or head in seen:
        return None
    bases = resolve_identifier(command, head, seen)
    if bases is None:
        return None
    return [join(base, tail) for base in bases]


def _path_join_parts(expr):
    """`(head, join, tail)` for `os.path.join(head, "lit", …)` spanning all of
    `expr`, every argument after the first a string literal — else None."""
    open_paren = _PATH_JOIN.match(expr).end()
    args, close = _call_span(expr, open_paren)
    if len(args) < 2 or close != len(expr):
        return None
    tail = [_string_literal(arg) for arg in args[1:]]
    if any(literal is None for literal in tail):
        return None
    return args[0].strip(), lambda base, rest: os.path.join(base, *rest), tail


def _plus_concat_parts(expr):
    """`(head, join, tail)` for `head + "lit"` — else None."""
    match = _CONCATENATION.fullmatch(expr)
    if not match:
        return None
    literal = _string_literal(match.group("rest"))
    if literal is None:
        return None
    return match.group("ident"), lambda base, rest: base + rest, literal


def _concatenation_value(command, index, seen=frozenset()):
    """`_concatenated_paths` for the assignment value starting at
    `command[index]`, read to the end of its line (a trailing `;` dropped)."""
    end = command.find("\n", index)
    expr = command[index:] if end == -1 else command[index:end]
    expr = expr.strip()
    if expr.endswith(";"):
        expr = expr[:-1]
    return _concatenated_paths(command, expr, seen)


def _shell_variable_values(command, name):
    """Every literal a shell variable is assigned in `command` (`P=/tmp/x`),
    or None when any binding of it is not a standalone literal assignment.

    An assignment PREFIXING a program (`P=x sed … "$P"`) does not count: the
    shell expands `"$P"` before that assignment takes effect."""
    ident = re.escape(name)
    if re.search(
        rf"\bfor\s+{ident}\b|\bread\b[^;\n|&]*\b{ident}\b|\b{ident}\+=|\$\{{{ident}:?[=?]",
        command,
    ):
        return None
    values = []
    for segment in _split_commands(command):
        try:
            tokens = shlex.split(segment, posix=True)
        except ValueError:
            return None
        if tokens and tokens[0] in ("export", "local", "declare", "readonly", "typeset"):
            tokens = [t for t in tokens[1:] if not t.startswith("-")]
        standalone = all(_ASSIGNMENT.match(t) for t in tokens)
        for tok in tokens:
            if not _ASSIGNMENT.match(tok):
                break
            key, _, value = tok.partition("=")
            if key != name:
                continue
            if not standalone or not value or re.search(r"[$`]", value):
                return None
            if value not in values:
                values.append(value)
    return values or None


def _expand_shell_operand(command, operand):
    """`operand` with its `$VAR`/`${VAR}` references replaced by their
    literal values, as a list of candidate paths — or None when a reference
    cannot be resolved or the operand is otherwise computed."""
    candidates = [operand]
    for match in re.finditer(r"\$\{?([A-Za-z_][A-Za-z0-9_]*)\}?", operand):
        values = _shell_variable_values(command, match.group(1))
        if values is None:
            return None
        candidates = [
            c.replace(match.group(0), v, 1) for c in candidates for v in values
        ][:_MAX_RESOLVED_TARGETS]
    if any(re.search(r"[$`{}]", c) for c in candidates):
        return None
    return candidates


_SED_LONG_FLAGS = frozenset(
    (
        "--quiet", "--silent", "--in-place", "--regexp-extended", "--separate",
        "--null-data", "--unbuffered", "--posix", "--debug", "--sandbox",
        "--follow-symlinks", "--binary", "--expression", "--file",
    )
)


def _sed_operands(tokens):
    """The file operands of the `sed` whose arguments are `tokens`, or None
    when an option is not understood well enough to tell a file from the
    script."""
    script_given = False
    operands = []
    i = 0
    while i < len(tokens):
        tok = tokens[i]
        if tok == "--":
            operands.extend(tokens[i + 1:])
            break
        if tok.startswith("--"):
            name = tok.split("=", 1)[0]
            if name not in _SED_LONG_FLAGS:
                return None
            if name in ("--expression", "--file"):
                script_given = True
                if "=" not in tok:
                    i += 1
            i += 1
            continue
        if tok.startswith("-") and len(tok) > 1:
            for j, flag in enumerate(tok[1:], start=1):
                if flag in "ef":
                    script_given = True
                    if j == len(tok) - 1:
                        i += 1
                    break
                if flag in "iI":
                    # BSD spells an empty backup suffix as its own `''` argument.
                    if j == len(tok) - 1 and i + 1 < len(tokens) and tokens[i + 1] == "":
                        i += 1
                    break
                if flag not in "nErszuab":
                    return None
            i += 1
            continue
        operands.append(tok)
        i += 1
    if not script_given:
        if not operands:
            return None
        operands = operands[1:]
    return operands


def _perl_operands(tokens):
    """The file operands of the `perl` whose arguments are `tokens`, or None
    when an option is not understood well enough to tell a file from the
    program."""
    code_given = False
    operands = []
    i = 0
    while i < len(tokens):
        tok = tokens[i]
        if tok == "--":
            operands.extend(tokens[i + 1:])
            break
        if tok.startswith("-") and len(tok) > 1 and not tok.startswith("--"):
            j = 1
            while j < len(tok):
                flag = tok[j]
                if flag in "eE":
                    code_given = True
                    if j == len(tok) - 1:
                        i += 1
                    break
                if flag == "i" or (flag in "IMmxCdDF" and j < len(tok) - 1):
                    break
                if flag in "0l":
                    j += 1
                    digits = "01234567"
                    if flag == "0" and tok[j:j + 1] == "x":
                        j += 1
                        digits = "0123456789abcdefABCDEF"
                    while j < len(tok) and tok[j] in digits:
                        j += 1
                    continue
                if flag not in "acnpstTuUvwWXh":
                    return None
                j += 1
            i += 1
            continue
        if tok.startswith("--"):
            return None
        operands.append(tok)
        i += 1
    if not code_given:
        if not operands:
            return None
        operands = operands[1:]
    return operands


def inplace_edit_targets(command, script_file=False):
    """`(found, paths)` for the in-place `sed`/`perl` edits in `command`:
    `found` is True when there is one, and `paths` lists every file they
    rewrite — or is None when any of them cannot be resolved (a positional
    list fed by `xargs`/`find -exec`, an unknown option, an unresolvable
    variable, an untokenizable command). Fails closed exactly as
    `_has_inplace_editor` does, `script_file` included: an untokenizable
    script-file segment is unresolvable only when it carries an in-place edit,
    and a segment carrying a `$( … )` is judged on its lifted pieces
    (`_segment_token_lists`), so a `sed -i` inside the body still names its
    file."""
    if not _has_inplace_editor(command, script_file):
        return False, []
    paths = []
    for segment in _split_commands(command):
        token_lists = _segment_token_lists(segment)
        if token_lists is None:
            if script_file and not _untokenizable_has_inplace_editor(segment):
                continue
            return True, None
        for tokens in token_lists:
            for index, tok in enumerate(tokens):
                program = tok.rsplit("/", 1)[-1]
                if program not in ("sed", "perl") or not _in_command_position(tokens, index):
                    continue
                rest = tokens[index + 1:]
                if not any(_INPLACE_FLAG.match(t) for t in rest):
                    continue
                if any(t in ("xargs", "-exec", "-execdir", "parallel") for t in tokens[:index]):
                    return True, None
                rest = [t for t in rest if not _REDIRECT_TOKEN.match(t)]
                operands = _sed_operands(rest) if program == "sed" else _perl_operands(rest)
                if not operands:
                    return True, None
                for operand in operands:
                    expanded = _expand_shell_operand(command, operand)
                    if expanded is None:
                        return True, None
                    paths.extend(expanded)
    return True, paths or None


def _tee_stage_operands(args):
    """`(appends, operands)` for the arguments that follow one `tee`: `appends`
    is True when `-a` / `--append` (alone or in a short-flag cluster such as
    `-ai`) is given, and `operands` are the file names it writes. Reading stops
    at the first redirect token, which ends `tee`'s own argument list; a `--`
    makes every later argument an operand. Pure."""
    appends = False
    operands = []
    options_done = False
    for arg in args:
        if _REDIRECT_TOKEN.match(arg):
            break
        if not options_done and arg == "--":
            options_done = True
        elif not options_done and arg.startswith("-") and len(arg) > 1:
            if arg == "--append" or (not arg.startswith("--") and "a" in arg[1:]):
                appends = True
        else:
            operands.append(arg)
    return appends, operands


def tee_write_targets(command):
    """`(found, appending, paths)` for the `tee` stages in `command`: `found`
    is True when one runs, `appending` when every one of them is `tee -a`, and
    `paths` lists the files they write — or is None when an operand cannot be
    resolved (an unbound variable, an untokenizable stage).

    `tee` writes its file operands exactly as `>` / `>>` does, but carries no
    redirect token, so `_SHELL_REDIRECT` never saw `cat <<'EOF' | tee -a
    crates/…/a.rs` and the guard waved the append through (2026-11-15 fleet
    review). A heredoc body is elided by `_split_commands`, and scanning stops
    at the first redirect token, so `tee -a f.rs <<'EOF'` names only `f.rs`."""
    found = False
    appending = True
    paths = []
    for segment in _split_commands(command):
        try:
            tokens = shlex.split(segment, posix=True)
        except ValueError:
            if re.search(r"(?:^|[\s/])tee\b", segment):
                return True, False, None
            continue
        for index, tok in enumerate(tokens):
            if tok.rsplit("/", 1)[-1] != "tee" or not _in_command_position(tokens, index):
                continue
            found = True
            stage_appends, operands = _tee_stage_operands(tokens[index + 1:])
            appending = appending and stage_appends
            for operand in operands:
                expanded = _expand_shell_operand(command, operand)
                if expanded is None:
                    return True, False, None
                paths.extend(expanded)
    return found, appending and found, paths


def _resolved_expression(command, expr):
    """The literal paths a write construct's target expression names — the
    literal itself, the values of a bare variable bound to literals, or the
    interpreter argument a `sys.argv[N]` / `process.argv[N]` holds, or a
    concatenation onto a resolvable variable (`_concatenated_paths`) — or None
    when it cannot be resolved."""
    literal = _string_literal(expr)
    if literal:
        return [literal]
    expr = expr.strip()
    skeleton = _template_skeleton(expr)
    if skeleton:
        return [skeleton]
    if _BARE_IDENTIFIER.match(expr):
        return resolve_identifier(command, expr)
    argv = _ARGV_REFERENCE.fullmatch(expr)
    if argv:
        return interpreter_argument(command, argv.group("module"), int(argv.group("index")))
    return _concatenated_paths(command, expr)


# A Python f-string (`f'…'`, `rf"…"`) or a JS template literal (`` `…` ``),
# captured as its inner text. Only the text before the first interpolation is
# static, so that prefix is all `_template_skeleton` may reason about.
_TEMPLATE_LITERAL = re.compile(r"""(?:[rR]?[fF]|[fF][rR])(['"])(?P<f>.*)\1|`(?P<js>.*)`""", re.DOTALL)


def _template_skeleton(expr):
    """The inner text of a template-literal write target whose STATIC directory
    prefix provably lands outside authored source, or None.

    "Outside" means a prefix directory under `_INTERNAL_DIRS`, or an absolute /
    `~` prefix that escapes the project. One session's heredoc wrote
    `f'.codeyam/tmp/register-assembled-retry-{i}.json'`; with the target opaque,
    the guard fell back to every tracked path the command MENTIONED and cited
    a source file that appeared only as a JSON value in the payload. A prefix
    inside source (`f'src/{name}.rs'`) proves nothing about the file, so it
    stays opaque and that fallback still guards it."""
    match = _TEMPLATE_LITERAL.fullmatch(expr)
    if not match:
        return None
    body = match.group("f") if match.group("f") is not None else match.group("js")
    cut = body.find("${") if match.group("js") is not None else body.find("{")
    prefix = body if cut == -1 else body[:cut]
    if "/" not in prefix:
        return None
    directory = os.path.normpath(prefix[: prefix.rindex("/") + 1] or "/")
    if set(directory.split(os.sep)) & _INTERNAL_DIRS:
        return body
    if directory.startswith("~"):
        return body
    if os.path.isabs(directory):
        root = os.environ.get("CLAUDE_PROJECT_DIR", os.getcwd())
        if _repo_relative(directory + os.sep + "x", root) is None:
            return body
    return None


# A `cd` in command position, with the rest of its simple command.
_CD_CALL = re.compile(r"(?:\A|[\n;&|(]|\bthen\b|\bdo\b)\s*cd(?=[\s;&|)]|\Z)(?P<rest>[^\n;&|)]*)")


def _cd_operand(command, rest):
    """The directory a `cd` whose arguments are `rest` moves to, or None when
    it cannot be resolved statically. A bare `cd` goes home (`~`)."""
    try:
        tokens = [t for t in shlex.split(rest, posix=True) if t not in ("-P", "-L", "--")]
    except ValueError:
        return None
    if not tokens:
        return "~"
    if len(tokens) != 1 or tokens[0] == "-" or re.search(r"[*?`]", tokens[0]):
        return None
    values = _expand_shell_operand(command, tokens[0])
    if not values or len(set(values)) != 1:
        return None
    return values[0]


def _cd_scope_closed(shell, end):
    """True when the subshell or `$(…)` enclosing offset `end` of `shell`
    closes before the text runs out — a `cd` there no longer applies after it.
    Paren depth is counted crudely, ignoring quotes, so a quoted paren can
    miscount it — an accepted blind spot for a shape no incident has shown."""
    depth = shell[:end].count("(") - shell[:end].count(")")
    running = depth
    for ch in shell[end:]:
        running += (ch == "(") - (ch == ")")
        if running < depth:
            return True
    return False


def _join_onto(directory, paths):
    """`paths` with each relative entry joined onto `directory`; absolute and
    `~` paths, and every path when `directory` is falsy, pass through."""
    if not directory:
        return list(paths)
    return [
        p if os.path.isabs(p) or p.startswith("~") else os.path.join(directory, p)
        for p in paths
    ]


def session_start_directory(cwd, project_dir):
    """The directory a command starts in, as `_cd_directory` composes it: `""`
    for the project root (or no `cwd` at all), a project-relative prefix for a
    `cwd` inside the project, and the absolute `cwd` for one outside it.

    `cwd` is the PreToolUse payload's field — the Bash tool's working directory,
    which persists between calls. VM23 ced4fbc0 ran `cd crates/cad-core/src` in
    one call and `python3 - <<'EOF'` with `p='domains/landscape/takeoff.rs'` in a
    later one; read against the repo root, that path named nothing git tracks,
    and the rewrite of tracked source went through unrefused. Pure."""
    if not isinstance(cwd, str) or not os.path.isabs(cwd):
        return ""
    cwd = os.path.normpath(cwd)
    if cwd == os.path.normpath(project_dir):
        return ""
    try:
        rel = os.path.relpath(cwd, project_dir)
    except ValueError:
        return cwd
    return cwd if rel.startswith("..") else rel


def _cd_directory(command, position, start=""):
    """The directory the shell is in at `position`, as set by the `cd`s that
    precede it — `start` when none did, None when one could not be resolved.
    `start` is `session_start_directory`'s answer; `""` is the project root.

    A `cd` inside a subshell or `$(…)` that has closed before `position` no
    longer applies and is skipped. An unresolvable `cd` makes the answer
    unknown until a later absolute `cd` re-anchors it, which keeps the
    caller's repo-relative reading — the fail-closed direction."""
    shell = elide_heredoc_bodies(command[:position], keep_programs=False)
    directory = start
    for match in _CD_CALL.finditer(shell):
        if _cd_scope_closed(shell, match.end()):
            continue
        operand = _cd_operand(command, match.group("rest"))
        if operand is None:
            directory = None
        elif operand.startswith("~") or os.path.isabs(operand):
            directory = operand
        elif directory is not None:
            directory = os.path.join(directory, operand)
    return directory


def _common_cd_directory(command, positions, start=""):
    """The directory every one of `positions` runs in (see `_cd_directory`),
    or `start` when they disagree or there are none.

    A write construct whose operands carry no position of their own (an
    in-place `sed -i`, a `tee`) is rebased only when every occurrence of its
    program runs in the SAME directory; otherwise the operands keep the reading
    from the directory the command started in."""
    directories = {_cd_directory(command, position, start) for position in positions}
    return directories.pop() if len(directories) == 1 else start


def _rebased_on_cd(command, position, paths, start=""):
    """`paths` with each relative entry joined onto the directory a preceding
    `cd` moved the shell to (see `_cd_directory`).

    One session ran `cd <scratchpad> && cat > Cargo.toml <<'EOF'` and was
    refused for rewriting the project's own `Cargo.toml`: the relative name was
    read against the repo root, as if the `cd` had not happened."""
    return _join_onto(_cd_directory(command, position, start), paths)


# A git context override. Any of them can point an invocation back at THIS
# project's repository whatever directory it runs in, so their presence keeps
# the commit-slug gate on (fail closed).
_GIT_CONTEXT_OVERRIDE = re.compile(r"\bGIT_(?:DIR|WORK_TREE|INDEX_FILE|COMMON_DIR)\b")


def git_invocation_directories(command, subcommand, start=""):
    """The working directory of every `git <subcommand>` in `command`, or None
    when any one cannot be resolved statically.

    A directory is the `-C` operand (joined onto the `cd` directory when
    relative), otherwise the directory a preceding `cd` moved the shell to
    (`_cd_directory`), read from `start`. A `--git-dir` / `--work-tree` option
    or a `GIT_DIR`-style variable anywhere in the command answers None, and so
    does a command the lexer cannot model, or a `git` it cannot see (inside a
    `bash -c` payload): each can aim the invocation back at the project.

    VM15 94952b93 ran `cd $S/repo` (S = the scratchpad), `git init` and
    `git add f`, and was refused by the commit-slug gate — which exists to
    protect THIS project's index, not a throwaway fixture repo."""
    if _GIT_CONTEXT_OVERRIDE.search(command):
        return None
    lexed = _lex_shell_words(command)
    if lexed is None:
        return None
    directories = []
    for words in lexed[0]:
        texts = [w[0] for w in words]
        payload = _shell_c_payload(texts)
        if payload is not None and invokes_git_subcommand(payload, subcommand):
            return None
        wi = _command_word_index(texts)
        if wi is None or _program_name(texts[wi]) != "git":
            continue
        rest = texts[wi + 1:]
        if _git_subcommand(rest) != subcommand:
            continue
        directory = _git_option_directory(
            command, rest, _cd_directory(command, words[wi][1], start)
        )
        if directory is None:
            return None
        directories.append(directory)
    if not directories:
        return None
    return directories


def _git_option_directory(command, rest, directory):
    """The directory a git invocation runs in once its global options (`rest`,
    the words after `git`) are applied to `directory` — the `cd` directory, or
    None when that was unresolvable — or None (fail closed) when an option can
    aim it elsewhere: `--git-dir` / `--work-tree`, `-c core.worktree=…`, or a
    `-C` operand that does not expand to exactly one literal."""
    skip = False
    for index, tok in enumerate(rest):
        if skip:
            skip = False
            continue
        if tok.split("=", 1)[0] in ("--git-dir", "--work-tree"):
            return None
        if not tok.startswith("-"):
            break
        if tok not in _GIT_VALUE_OPTIONS:
            continue
        skip = True
        value = rest[index + 1] if index + 1 < len(rest) else ""
        if tok == "-c" and value.lower().startswith("core.worktree"):
            return None
        if tok == "-C":
            values = _expand_shell_operand(command, value) if value else None
            if directory is None or not values or len(set(values)) != 1:
                return None
            directory = _join_onto(directory, values)[0] if directory else values[0]
    return directory


# `_git_common_dir`'s answer for a `.git` it could not read: never equal to a
# real path, and `_shares_project_repository` treats it as the project's.
_UNREADABLE_GIT_DIR = object()


def _git_dir(directory):
    """The real path of the per-worktree git dir of `directory`'s OWN `.git`
    (no walk up), or None when that `.git` is missing or unreadable.

    A `.git` directory is its own git dir. A `.git` FILE (a linked worktree or
    submodule) names it on a `gitdir:` line, relative to `directory` unless
    absolute. Read without spawning git: the hook runs on every tool call."""
    dot_git = os.path.join(directory, ".git")
    if os.path.isdir(dot_git):
        return os.path.realpath(dot_git)
    try:
        with open(dot_git, encoding="utf-8") as handle:
            first = handle.readline().strip()
    except (OSError, UnicodeDecodeError):
        return None
    if not first.startswith("gitdir:"):
        return None
    return os.path.realpath(os.path.join(directory, first[len("gitdir:"):].strip()))


def _git_common_dir(directory):
    """The real path of the git common dir — the object store and refs —
    that `directory` belongs to, found by walking up to the first `.git`, or
    None when no `.git` exists above it (a directory not yet `git init`ed).

    A `.git` directory is its own common dir. A `.git` FILE is a linked
    worktree (or submodule): its `gitdir:` line names a per-worktree directory,
    whose `commondir` file, when present, names the shared one. A `.git` that
    exists but cannot be read answers `_UNREADABLE_GIT_DIR`."""
    current = os.path.realpath(directory)
    while True:
        if os.path.lexists(os.path.join(current, ".git")):
            gitdir = _git_dir(current)
            if gitdir is None:
                return _UNREADABLE_GIT_DIR
            try:
                commondir_file = os.path.join(gitdir, "commondir")
                if not os.path.exists(commondir_file):
                    return os.path.realpath(gitdir)
                with open(commondir_file, encoding="utf-8") as handle:
                    common = handle.readline().strip()
                return os.path.realpath(os.path.join(gitdir, common))
            except (OSError, UnicodeDecodeError):
                return _UNREADABLE_GIT_DIR
        parent = os.path.dirname(current)
        if parent == current:
            return None
        current = parent


def _shares_project_repository(directory, project_dir):
    """True when `directory` sits in a checkout of `project_dir`'s own
    repository — a linked worktree of it, wherever on disk — rather than in an
    independent repository or none. A `.git` that cannot be read answers True
    (fail closed: the gate stays on).

    1e29-2 c8a52877 ran `cd <agy subagent worktree> && git commit` at
    live-preview-loop; the worktree path is outside the project, so the
    commit-slug gate let it through, and a `git merge` then fast-forwarded the
    feature branch onto that ungated commit."""
    candidate = _git_common_dir(directory)
    if candidate is None:
        return False
    if candidate is _UNREADABLE_GIT_DIR:
        return True
    project = _git_common_dir(project_dir)
    return isinstance(project, str) and candidate == project


def _is_independent_nested_repository(directory, project_dir):
    """True when `directory`, though under `project_dir`, belongs to a separate
    repository with its own object store — a clone of another project, not a
    folder of this one — so git there writes nothing of this project's.

    Fail closed everywhere else: no `.git` of its own (`ui/`, `.codeyam/`), an
    unreadable `.git`, an unresolvable project, or a common dir inside the
    project's own (a submodule's `.git/modules/…`, whose commits ship in this
    project's tree) all answer False and keep the gate on.

    webyam-5 2026-12-20: `git -C /workspace/.codeyam/tmp/boa-work push` at
    backend-prototype was refused because the Boa fork's clone sat under the
    project root; the plan held for two days and the stranded commit was lost."""
    candidate = _git_common_dir(directory)
    project = _git_common_dir(project_dir)
    if not isinstance(candidate, str) or not isinstance(project, str):
        return False
    if candidate == project:
        return False
    try:
        return os.path.commonpath([candidate, project]) != project
    except ValueError:
        return True


# The verbs that write or publish this repository's history. A linked worktree
# shares that history, so for these a worktree counts as the project; `add`
# only touches the worktree's own index and keeps the path-only answer.
_HISTORY_VERBS = ("commit", "push")


def _resolved_git_directories(command, subcommand, project_dir, start):
    """The real path of every `git <subcommand>` directory in `command`, or
    None when any is unresolvable (see `git_invocation_directories`)."""
    directories = git_invocation_directories(command, subcommand, start)
    if not directories:
        return None
    resolved = []
    for directory in directories:
        expanded = os.path.expanduser(directory)
        if not os.path.isabs(expanded):
            expanded = os.path.join(project_dir, expanded)
        resolved.append(os.path.realpath(expanded))
    return resolved


def project_worktree_directory(command, subcommand, project_dir, start=""):
    """The first directory outside `project_dir` in which a `git <subcommand>`
    of `command` runs inside a linked worktree of this project's repository, or
    None. Only the history verbs (`_HISTORY_VERBS`) are judged this way."""
    if subcommand not in _HISTORY_VERBS:
        return None
    root = os.path.realpath(project_dir)
    for resolved in _resolved_git_directories(command, subcommand, project_dir, start) or []:
        try:
            if os.path.commonpath([resolved, root]) == root:
                continue
        except ValueError:
            pass
        if _shares_project_repository(resolved, project_dir):
            return resolved
    return None


def linked_worktree_evidence(command, subcommand, project_dir, start=""):
    """The evidence suffix a history-verb refusal adds when the verb runs in a
    linked worktree of this project outside `project_dir` — naming that
    worktree, so the agent sees why a path outside the project was gated —
    else `""`."""
    worktree = project_worktree_directory(command, subcommand, project_dir, start)
    if worktree is None:
        return ""
    return (
        f"; `{worktree}` is a linked worktree of this project's repository, so a "
        f"`git {subcommand}` there writes this project's history"
    )


def runs_git_outside_project(command, subcommand, project_dir, start=""):
    """True when every `git <subcommand>` in `command` provably runs in a
    directory outside `project_dir` — so the commit-slug gate, which guards
    this project's index, has nothing to guard. Anything unresolved is False.

    For a history verb (`commit`, `push`) a directory in a linked worktree of
    this project's repository is not outside: the commit it makes is this
    project's commit as soon as anything merges it.

    The converse also holds: an independent repository cloned UNDER the project
    root (`.codeyam/tmp/<clone>`, `.codeyam/state/external-checkouts/<clone>`)
    is outside by repository even though it is inside by path — see
    `_is_independent_nested_repository`."""
    resolved_directories = _resolved_git_directories(command, subcommand, project_dir, start)
    if not resolved_directories:
        return False
    root = os.path.realpath(project_dir)
    for resolved in resolved_directories:
        try:
            if os.path.commonpath([resolved, root]) == root:
                if _is_independent_nested_repository(resolved, project_dir):
                    continue
                return False
        except ValueError:
            continue
    return project_worktree_directory(command, subcommand, project_dir, start) is None


# Where an in-place `sed`/`perl` sits, so its operands can be rebased too.
_INPLACE_PROGRAM = re.compile(r"\b(?:sed|perl)\b")


_WRITE_CONSTRUCTS = ("open", "write_", "writeFile", ">")


def _write_data_spans(command, lang="sh"):
    """The spans of `command` that are DATA, not code, for the write scan:
    none when no write construct appears at all, string/comment literals for
    Python or JS source (`lang` `"py"` / `"js"`), and heredoc bodies plus
    quoted literals for a shell command line."""
    if not any(c in command for c in _WRITE_CONSTRUCTS):
        return []
    if lang in ("py", "js"):
        return _code_literal_spans(command, [(ch, i) for i, ch in enumerate(command)], lang) or []
    return write_construct_data_spans(command)


def write_targets(command, start="", lang="sh", script_file=False):
    """Parse `command` for in-process file-write constructs. Relative targets
    are rebased onto the directory the command runs in — `start` (see
    `session_start_directory`) composed with any `cd` before the write.

    `lang` is the language `command` is written in: `"sh"` (the default, a
    Bash command line) or `"py"` / `"js"` for the text of a script file an
    interpreter runs (`script_run_write_targets`). Code is scanned for its own
    write constructs only — shell redirects and in-place `sed` are skipped,
    and the caller rebases the paths onto the interpreter's directory.
    `script_file` marks shell text read from a script file rather than typed as
    a command line; see `_has_inplace_editor`.

    Returns `(explicit, opaque, append_only)`: `explicit` lists the paths the
    command writes to — literal, or resolved from a variable bound to a
    literal (`p = "…"` … `open(p, "w")`, `P=…` … `sed -i … "$P"`), or from an
    interpreter argument (`F=…` … `python3 - "$F"` … `open(sys.argv[1], "w")`,
    see `interpreter_argument`); `opaque`
    is True when at least one write construct targets a path that cannot be
    resolved statically. A construct that is data rather than code — see
    `write_construct_data_spans` — is not a write construct at all.

    `append_only` is True when every construct found EXTENDS its target
    (`>>`, `open(p, "a")`) rather than replacing it. Appending is still a
    write and is still refused, but the refusal owes an accurate account of
    what the command did, so the distinction has to survive the parse instead
    of being discarded here. Mixed commands report False — of "this appends"
    and "this rewrites", the stronger claim is the true one."""
    explicit, opaque, append_only, _ = _scan_writes(command, start, lang, script_file)
    return explicit, opaque, append_only


def append_targets(command, start="", lang="sh", script_file=False):
    """The resolved paths `command` APPENDS to (`>>`, `tee -a`, `open(p, "a")`),
    rebased exactly as `write_targets` rebases them.

    `write_targets` folds a whole command into one `append_only` flag, so an
    unrelated truncating write anywhere in it — VM-23 bca321fd's trailing
    `> .codeyam/tmp/rt4.txt` — made `cat >> src/new.rs` read as "not an
    append" and the untracked-append guard never judged it. This answers per
    target instead. An unresolved append target is simply absent: the guard
    built on it fails open, as before."""
    return _scan_writes(command, start, lang, script_file)[3]


def _scan_writes(command, start, lang, script_file):
    """`write_targets`' triple plus the list of resolved paths written by an
    appending construct. One scan serves both, so the two cannot disagree on
    what a write construct is."""
    explicit = []
    appended = []
    opaque = False
    appending = False
    truncating = False
    # `>` is a construct too: without it a `cat >> f <<'EOF'` body was scanned
    # raw, so an arrow function's `=>` read as a truncating redirect.
    # A script file is scanned in ITS language. Python and JS source has no
    # shell redirects, no `cd`, and no in-place `sed`; reading it as shell made
    # VM17 61083ec4's `len(words) >= 4` and `(?P<hashes>#*)` into "write
    # targets" `=` and `#*`. Its own write constructs still count.
    code = lang in ("py", "js")
    data = _write_data_spans(command, lang)

    def add(resolved, position, append=False):
        nonlocal opaque
        if resolved is None:
            opaque = True
            return
        paths = list(resolved) if code else _rebased_on_cd(command, position, resolved, start)
        explicit.extend(paths)
        if append:
            appended.extend(paths)

    for match in _OPEN_CALL.finditer(command):
        if _in_spans(match.start(), data):
            continue
        args = _call_args(command, match.end() - 1)
        if len(args) < 2:
            continue
        mode = _string_literal(re.sub(r"^\s*mode\s*=", "", args[1]))
        if mode is None or not set(mode) & set("wax+"):
            continue
        if "a" in mode:
            appending = True
        else:
            truncating = True
        add(_resolved_expression(command, args[0]), match.start(), append="a" in mode)

    for pattern in (_WRITE_TEXT, _NODE_WRITE):
        for match in pattern.finditer(command):
            if _in_spans(match.start(), data):
                continue
            truncating = True
            if match.group("path"):
                add([match.group("path")], match.start())
            elif pattern is _NODE_WRITE:
                args = _call_args(command, command.index("(", match.start()))
                add(_resolved_expression(command, args[0]) if args else None, match.start())
            else:
                receiver = re.search(r"(?<![\w.)\]])([A-Za-z_]\w*)\s*$", command[:match.start()])
                add(
                    resolve_identifier(command, receiver.group(1)) if receiver else None,
                    match.start(),
                )

    if code:
        return explicit, opaque, appending and not truncating, appended

    for match in _SHELL_REDIRECT.finditer(command):
        if _in_spans(match.start(), data):
            continue
        redirect_appends = match.group(0).startswith(">>")
        if redirect_appends:
            appending = True
        else:
            truncating = True
        add([match.group("path")], match.start(), append=redirect_appends)

    found, paths = inplace_edit_targets(command, script_file)
    if found:
        truncating = True
        directory = _common_cd_directory(
            command, (m.start() for m in _INPLACE_PROGRAM.finditer(command)), start
        )
        if paths is None:
            add(None, 0)
        else:
            explicit.extend(_join_onto(directory, paths))

    found, tee_appends, paths = tee_write_targets(command)
    if found:
        if tee_appends:
            appending = True
        else:
            truncating = True
        directory = _common_cd_directory(
            command, (m.start() for m in re.finditer(r"\btee\b", command)), start
        )
        if paths is None:
            add(None, 0)
        else:
            joined = _join_onto(directory, paths)
            explicit.extend(joined)
            if tee_appends:
                appended.extend(joined)

    return explicit, opaque, appending and not truncating, appended


def _repo_relative(path, project_dir):
    """`path` expressed relative to `project_dir`, or None when it escapes the
    repo (an absolute path elsewhere, `~`, or a `../` climb)."""
    if not path or path.startswith("~"):
        return None
    if os.path.isabs(path):
        try:
            rel = os.path.relpath(path, project_dir)
        except ValueError:
            return None
    else:
        rel = path
    # A session-cwd prefix composed with an in-command `cd ..` reads
    # `crates/app/src/../x.rs`; git wants the collapsed `crates/app/x.rs`.
    rel = os.path.normpath(rel).replace(os.sep, "/")
    while rel.startswith("./"):
        rel = rel[2:]
    if not rel or rel.startswith(".."):
        return None
    return rel


def eligible_pathspecs(paths, project_dir):
    """The repo-relative, source-suffixed, pathspec-safe subset of `paths`,
    de-duplicated and capped at `_MAX_PATH_CANDIDATES`.

    Pure — no git, no filesystem. Split from `tracked_source_paths` so the
    normalize-and-filter half is testable without a git repository."""
    # Agrees with `on_disk_source_paths`: an internal cache directory never
    # holds authored source, so a `.codeyam/tmp` payload is no candidate.
    return _eligible_paths(paths, project_dir, SOURCE_SUFFIXES, _INTERNAL_DIRS)


def _eligible_paths(paths, project_dir, suffixes, excluded_dirs):
    """The repo-relative, pathspec-safe subset of `paths` ending in one of
    `suffixes` and outside every directory named in `excluded_dirs`,
    de-duplicated and capped at `_MAX_PATH_CANDIDATES`. Pure — the shared core
    of `eligible_pathspecs` and `eligible_json_pathspecs`."""
    candidates = []
    for path in paths:
        rel = _repo_relative(path, project_dir)
        if not rel or not rel.lower().endswith(suffixes):
            continue
        if set(rel.split("/")[:-1]) & excluded_dirs:
            continue
        if not _PATHSPEC_SAFE.match(rel) or rel in candidates:
            continue
        candidates.append(rel)
        if len(candidates) >= _MAX_PATH_CANDIDATES:
            break
    return candidates


def tracked_source_paths(paths, project_dir):
    """The subset of `paths` that git tracks and that carries a source suffix.
    The paths half of `tracked_source_lookup`."""
    return tracked_source_lookup(paths, project_dir)[0]


def tracked_source_lookup(paths, project_dir):
    """`(tracked, consulted)`: the subset of `paths` that git tracks and that
    carries a source suffix, plus a phrase naming how that was decided.

    Untracked files, temp/scratchpad paths, and generated artifacts all fall
    out here — they are not tracked, so they are never blocked.

    When git cannot answer (a timeout, a missing binary, a non-zero exit) this
    used to return `[]` — "nothing here is tracked" — so the guard waved the
    rewrite through, silently, exactly when the machine was busiest. A lookup
    that FAILED is not a lookup that found nothing; it now falls back to
    `on_disk_source_paths`, which over-approximates the tracked set, and says
    so in the evidence the refusal prints."""
    candidates = eligible_pathspecs(paths, project_dir)
    if not candidates:
        return [], "git ls-files"
    listed = _git_ls_files(candidates, project_dir)
    if listed is None:
        return on_disk_source_paths(candidates, project_dir), _DISK_FALLBACK_CONSULTED
    return listed, "git ls-files"


# Kept well under the hook's own registration timeout (5s in the installed
# settings). The harness kills a hook that overruns its budget and the call
# then proceeds unjudged; a git query allowed to consume the whole budget made
# that the common failure under load instead of the rare one.
_GIT_LOOKUP_TIMEOUT_SECS = 2

# The evidence phrase for a tracked-ness verdict git could not give, shared by
# `tracked_source_lookup` and `textual_json_rewrite_targets`.
_DISK_FALLBACK_CONSULTED = (
    f"files on disk (git ls-files did not answer within "
    f"{_GIT_LOOKUP_TIMEOUT_SECS}s, so existence stood in for tracked-ness)"
)


def _git_ls_files(candidates, project_dir):
    """The sorted subset of `candidates` git tracks, or None when git could not
    answer. None and `[]` mean different things and must stay distinct.

    A project that is not a git repository is an ANSWER, not a failure:
    nothing in it is tracked, so it is `[]`."""
    try:
        result = subprocess.run(
            ["git", "ls-files", "-z", "--"] + candidates,
            cwd=project_dir,
            capture_output=True,
            text=True,
            timeout=_GIT_LOOKUP_TIMEOUT_SECS,
            # Git localizes its messages; the not-a-repo match below is English.
            env={**os.environ, "LC_ALL": "C"},
        )
    except Exception:
        return None
    if result.returncode != 0:
        return [] if "not a git repository" in (result.stderr or "") else None
    return sorted(p for p in result.stdout.split("\0") if p)


def on_disk_source_paths(candidates, project_dir):
    """The `candidates` that exist as files in `project_dir` outside the
    internal cache directories — the fail-closed stand-in for `git ls-files`.

    It over-approximates (an untracked scratch `.rs` in the tree counts), which
    is the right direction for a guard: a spurious refusal is visible and
    names its cause, a missed one is neither."""
    return sorted(
        rel
        for rel in candidates
        if not set(rel.split("/")[:-1]) & _INTERNAL_DIRS
        and os.path.isfile(os.path.join(project_dir, rel))
    )


# Mirrors `ALWAYS_EXCLUDED_DIRS` in `crates/control-api/src/internal_paths.rs`
# — directory names that hold cache state at any depth, never authored source.
_INTERNAL_DIRS = frozenset(("node_modules", ".codeyam", ".git", "target"))


def _path_tokens(command):
    """Every path-shaped substring in `command` that could name a file.
    Suffix and tracked-ness filtering happen in `tracked_source_paths`."""
    return [m.group(0) for m in _PATHLIKE.finditer(command)]


def _offending_stage(stages):
    """The first of `stages` that itself carries a write construct, or `""`
    when none can be attributed.

    Best-effort by design, and it must stay that way. `_split_commands` splits
    on `(`/`)` among others, so an INTERPRETER heredoc — the shape the whole
    guard was built from — shreds into stages like `open`, `p, "w"`, `.write`,
    none of which carries a recognisable write on its own. That is fine here
    (an unattributable stage simply suppresses the compound sentence) and would
    be catastrophic in the detection itself, which is why detection stays
    whole-command."""
    for stage in stages:
        explicit, opaque, _ = write_targets(stage)
        if explicit or opaque:
            return stage.strip()
    return ""


def scripted_rewrite_stage(command, project_dir, cwd=None):
    """`(tracked_path, stage, stage_count, append_only, target_inferred)` when
    `command` writes tracked source off-transcript, else None. `stage` is `""`
    when the offending half cannot be attributed; `append_only` is
    `write_targets`' construct verdict, carried through so the refusal can
    describe an append as an append.

    `target_inferred` is True when `tracked_path` came from the opaque
    fallback below rather than from a resolved write target — the command
    MENTIONS it, and writes somewhere the parse could not see. The refusal owes
    that distinction: one session was told its heredoc "machine-rewrites"
    `step_handoff.rs`, a path that appeared only inside a replacement string,
    while the file it actually wrote was an untracked plan.

    Detection is WHOLE-COMMAND, unchanged: a command qualifies only when it
    BOTH carries a write construct AND that write lands on tracked source.
    When every write target resolves — a literal path, or a variable bound to
    literals in the same command, which is the shape the real incidents took
    (`p = "…/opencode.rs"` … `open(p, "w")`, with the assignment and the write
    on different lines) — only those paths are judged, so a write to a temp
    file is not refused for the tracked paths it merely mentions. When a
    target is still opaque, it falls back to every tracked source path the
    command mentions. Narrowing that fallback to a single stage silently
    disarms the guard on exactly the cases it covers.

    Stage ATTRIBUTION is layered on top so the refusal can name the offending
    half of a compound command. One session ran `cp <file> <backup> && perl
    -0pi …`; the whole call was refused, so the backup never happened and the
    agent lost its safety net without being told — the splitter knew both
    stages and the refusal named only a file.

    `cwd` is the session's working directory (see `session_start_directory`);
    None reads relative paths against the repo root, as before it existed."""
    return scripted_rewrite_verdict(command, project_dir, cwd)[0]


def scripted_rewrite_verdict(command, project_dir, cwd=None):
    """`(found, consulted)`: `scripted_rewrite_stage`'s tuple (or None) plus
    the phrase naming how tracked-ness was decided, which the refusal's
    evidence must state truthfully — "consulted git ls-files" on a verdict
    that git never answered would hide the very degradation it is reporting."""
    return scripted_rewrite_details(command, project_dir, cwd)[:2]


# A script larger than this is not read: the hook answers inside a ~5s budget,
# and an agent's scratch rewrite script is a few KiB.
_MAX_SCRIPT_BYTES = 256 * 1024
# Directories a run script is never read from: installed packages and build
# output are not agent-authored rewrites.
_UNREAD_SCRIPT_DIRS = frozenset(("node_modules", "target"))


def script_run_write_targets(command, project_dir, start=""):
    """The write targets inside every script file `command` runs, one
    `(script, explicit, opaque, append_only, mentions, text)` per script that
    has a write construct. `explicit` and `mentions` are rebased onto the
    directory the interpreter runs in — where `open('x.rs', 'w')` actually
    lands. `text` is the script as read (shell comments stripped).

    VM21 4405d5c1 wrote `split_list.py` to its scratchpad, with
    `open('/workspace/crates/app/src/mcp/tools.rs', 'w')` in it, then ran
    `python3 <scratchpad>/split_list.py`. The run command carries no write
    construct of its own, so the inline guard never saw the rewrite. A script
    that is missing, unreadable, oversized, or not a regular file is skipped —
    refusing every `python3 tool.py` the hook cannot read would block
    legitimate tooling.

    A script git TRACKS is skipped too. It is project tooling, reviewed as
    source in its own right, and an agent's scratch rewrite is untracked by
    definition. Without this, running 130 of this repo's own scripts
    (`bash scripts/check-*.sh`, `node npm/*.js`) was refused through the
    mentioned-path fallback. When git cannot answer, the script is skipped,
    the same fail-open as an unreadable file."""
    found = []
    for path, position, lang in _script_operands(command):
        directory = _cd_directory(command, position, start)
        if directory is None:
            continue
        on_disk = os.path.join(project_dir, directory, os.path.expanduser(path))
        text = _read_run_script(on_disk, project_dir)
        if text is None:
            continue
        if lang == "sh":
            # A script FILE is scanned as a file: its comments are prose, and
            # VM 15 08c64753's `# the previous push's run` and `<job>` made a
            # harmless script read as an opaque write of every path it named.
            text = _strip_shell_comments(text)
        explicit, opaque, append_only = write_targets(text, lang=lang, script_file=True)
        if explicit or opaque:
            found.append((
                path,
                _join_onto(directory, explicit),
                opaque,
                append_only,
                _join_onto(directory, _path_tokens(text)),
                text,
            ))
    return found


def _strip_shell_comments(text):
    """`text` with every shell `#` comment removed up to its end of line. A `#`
    opens a comment only at the start of a word and outside quotes, so `$#`,
    `${#arr}`, `a#b` and `"# not a comment"` survive. Quote state carries across
    lines, as the shell's does; a backslash escapes outside single quotes."""
    out = []
    quote = None
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        if quote is None and ch == "#" and (i == 0 or text[i - 1] in " \t\n;&|()"):
            end = text.find("\n", i)
            i = n if end == -1 else end
            continue
        if ch == "\\" and quote != "'":
            out.append(text[i:i + 2])
            i += 2
            continue
        if ch in "'\"":
            if quote is None:
                quote = ch
            elif quote == ch:
                quote = None
        out.append(ch)
        i += 1
    return "".join(out)


def _read_run_script(on_disk, project_dir):
    """The text of the script at `on_disk`, or None when the guard does not read
    it: under an unread directory, tracked by git (or git could not say),
    missing, not a regular file, oversized, or unreadable. Every None is the
    fail-open direction — see `script_run_write_targets`."""
    if set(os.path.normpath(on_disk).split(os.sep)) & _UNREAD_SCRIPT_DIRS:
        return None
    rel = _repo_relative(os.path.normpath(on_disk), project_dir)
    if rel and _git_ls_files([rel], project_dir) != []:
        return None
    try:
        if not os.path.isfile(on_disk) or os.path.getsize(on_disk) > _MAX_SCRIPT_BYTES:
            return None
        with open(on_disk, encoding="utf-8", errors="replace") as handle:
            text = handle.read()
    except OSError:
        return None
    # A program executed by path may be a compiled binary, not a script.
    return None if "\x00" in text else text


# One place a write was found: the command's own text (`script == ""`) or a
# script file it runs. `mentions` is filled only for an opaque write, whose
# candidates are every path the source mentions rather than `explicit`. `text`
# is the program the write lives in, which the tracked-JSON check reads for a
# textual transform (`textual_json_rewrite_targets`).
_WriteSource = collections.namedtuple(
    "_WriteSource", "explicit opaque append_only mentions script text", defaults=("",)
)


def _rewrite_sources(command, project_dir, start=""):
    """Every `_WriteSource` in `command`: its own text when that carries a write
    construct, then one per script file it runs that does. Relative paths are
    read from `start`, the directory the command begins in."""
    sources = []
    explicit, opaque, append_only = write_targets(command, start)
    if explicit or opaque:
        mentions = _join_onto(start, _path_tokens(command)) if opaque else []
        sources.append(_WriteSource(explicit, opaque, append_only, mentions, "", command))
    for script, s_explicit, s_opaque, s_append, mentions, text in script_run_write_targets(
        command, project_dir, start
    ):
        sources.append(
            _WriteSource(
                s_explicit, s_opaque, s_append, mentions if s_opaque else [], script, text
            )
        )
    return sources


def _script_carrying(sources, target, target_resolved, project_dir):
    """The `script` of the first source that names `target` — by an explicit
    write when the target was resolved, by a mention when it was inferred —
    or `""` when that is the command's own text."""
    for source in sources:
        paths = source.explicit if target_resolved else source.mentions
        if target in eligible_pathspecs(paths, project_dir):
            return source.script
    return ""


def scripted_rewrite_details(command, project_dir, cwd=None):
    """`(found, consulted, script)`: `scripted_rewrite_verdict`'s pair plus the
    script file, as the command names it, whose contents carry the write — or
    `""` when the command's own text does. The refusal names that script, so a
    one-word `python3 x.py` is not told it "contains `open(p, 'w')`"."""
    sources = _rewrite_sources(command, project_dir, session_start_directory(cwd, project_dir))
    if not sources:
        return None, "", ""
    candidates = []
    for source in sources:
        candidates.extend(source.mentions if source.opaque else source.explicit)
    tracked, consulted = tracked_source_lookup(candidates, project_dir)
    if not tracked:
        textual, json_consulted = textual_json_rewrite_targets(command, sources, project_dir)
        if not textual:
            return None, consulted, ""
        found, script = _textual_json_found(command, textual)
        return found, json_consulted, script
    resolved = eligible_pathspecs([p for s in sources for p in s.explicit], project_dir)
    target = next((path for path in tracked if path in resolved), tracked[0])
    script = _script_carrying(sources, target, target in resolved, project_dir)
    append_only = all(s.append_only for s in sources)
    stages = _split_commands(command)
    found = (target, _offending_stage(stages), len(stages), append_only, target not in resolved)
    return found, consulted, script


def untracked_source_append_target(command, project_dir, cwd=None):
    """The UNTRACKED source file `command` appends to when that file already
    exists and sits beside tracked source of the same suffix, else None.

    `scripted_rewrite_details` judges only tracked targets, so an append into
    a file this cycle created was waved through. VM 7 f5258afc created a `.rs`
    module, let a later `Write` drop its test module, and restored it with
    `cat >> … <<'EOF'` — new code in a tracked source directory, which CLAUDE.md
    treats as tracked source for the Edit-only rule. Only a RESOLVED append
    target already on disk qualifies: creating a new file and writing to /tmp,
    the scratchpad, or a directory with no tracked source of that suffix are
    all unaffected. When git cannot answer, this answers None — the tracked
    guard above is the fail-closed one; this widening fails open rather than
    refuse on a guess.

    Each append target is judged on its own (`append_targets`). Judging the
    command whole let VM-23 bca321fd's `cat >> new.rs …; … > rt4.txt` through:
    the unrelated log redirect made the command "not append-only". A script
    file the command runs is still judged whole, by its own source verdict."""
    start = session_start_directory(cwd, project_dir)
    appended = []
    for source in _rewrite_sources(command, project_dir, start):
        if not source.script:
            appended.extend(append_targets(command, start))
        elif source.append_only and not source.opaque:
            appended.extend(source.explicit)
    candidates = eligible_pathspecs(appended, project_dir)
    for path in on_disk_source_paths(candidates, project_dir):
        if _untracked_beside_tracked(path, project_dir):
            return path
    return None


def _untracked_beside_tracked(path, project_dir):
    """True when git does not track the project-relative `path` but does track
    a file of the same suffix in its directory. A repo-root file (no directory)
    is never judged, and an unanswered `git ls-files` answers False — the
    fail-open direction `untracked_source_append_target` documents."""
    directory = os.path.dirname(path)
    if not directory:
        return False
    suffix = os.path.splitext(path)[1]
    listed = _git_ls_files([path, f":(glob){directory}/*{suffix}"], project_dir)
    return bool(listed) and path not in listed


def untracked_source_append_refusal(path, harness=None):
    """The `(reason, next_action)` pair for an `untracked_source_append_target`
    match. Says why an untracked file is judged at all, so the refusal is not
    read as the tracked check misfiring. `harness` picks the edit vocabulary
    (`edit_vocab`). Pure."""
    vocab = edit_vocab(harness)
    return (
        f"this command appends to `{path}`, an untracked source file beside "
        f"tracked source of the same kind. Code written there is reviewed as "
        f"source once staged, so the Edit-only rule covers it: an append's diff "
        f"is computed at runtime, so the change never appears in the transcript "
        f"a reviewer reads, and it bypasses the file-state tracking that lets "
        f"Edit refuse a file that changed underneath it.",
        f"use {vocab['tool']} anchored on the file's existing final construct: "
        f"{vocab['anchor']} (Read the file first). Writing "
        f"to /tmp or to the scratchpad is unaffected.",
    )


# --- Textual rewrites of tracked JSON --------------------------------------
#
# `.json` is outside `SOURCE_SUFFIXES` because rewriting JSON THROUGH A PARSER
# is structurally sound. VM10 dbae0c51 rewrote the committed `testRunners` of
# `.codeyam/editor.json` with `s.replace(old, new)` — no parser anywhere — and
# every guard waved it through: this one for the suffix, the state-read guard
# because it exempts `.codeyam/` writes. A text transform of JSON has every
# defect the source rule names (wrong grammar, a runtime-computed diff, no
# file-state tracking), so a tracked `.json` target is judged here when the
# program transforms text and never parses.

# String surgery in python/node: `.replace(` / `.replaceAll(`, `re.sub(` /
# `re.subn(`. In-place `sed`/`perl` is detected by `_has_inplace_editor`.
_TEXTUAL_TRANSFORM = re.compile(r"\.replace(?:All)?\s*\(|\bre\.subn?\s*\(")

# Cache directories that never hold a reviewed `.json`. `.codeyam` is NOT here,
# unlike `_INTERNAL_DIRS`: its tracked JSON is exactly what dbae0c51 rewrote.
_UNJUDGED_JSON_DIRS = frozenset(("node_modules", ".git", "target"))


def is_textual_json_transform(text):
    """True when the program `text` edits by text surgery and never parses JSON.

    A parse anywhere (`json.load(s)`, `JSON.parse`, `jq`) makes it the
    sanctioned parse-and-dump shape, which stays allowed. A data heredoc body is
    elided first, so a commit message quoting `.replace(` is not a transform.
    The in-place check runs in its lenient `script_file` mode: its fail-closed
    default reads any untokenizable command — an apostrophe in a python heredoc
    — as `sed -i`, which would turn every `json.dumps` writer into a refusal."""
    program = elide_heredoc_bodies(text)
    if parses_json(program):
        return False
    return bool(_TEXTUAL_TRANSFORM.search(program)) or _has_inplace_editor(
        program, script_file=True
    )


def eligible_json_pathspecs(paths, project_dir):
    """The repo-relative, pathspec-safe `.json` subset of `paths` outside
    `_UNJUDGED_JSON_DIRS`, de-duplicated and capped. Pure — the JSON twin of
    `eligible_pathspecs`."""
    return _eligible_paths(paths, project_dir, ".json", _UNJUDGED_JSON_DIRS)


def _textual_json_found(command, textual):
    """`(found, script)` for the first of `textual`'s `(path, script)` pairs,
    `found` shaped as `scripted_rewrite_stage`'s tuple. A JSON target is never
    append-only (the transform reads the file whole) and never inferred (only
    resolved targets reach `textual`)."""
    target, script = textual[0]
    stages = _split_commands(command)
    return (target, _offending_stage(stages), len(stages), False, False), script


def textual_json_rewrite_targets(command, sources, project_dir):
    """`(found, consulted)`: `[(path, script)]` for every git-tracked `.json`
    file a source in `sources` writes by text surgery
    (`is_textual_json_transform`), plus the phrase naming how tracked-ness was
    decided — the same wording `tracked_source_lookup` uses. Only
    RESOLVED write targets are judged: an opaque one would fall back to every
    JSON path the program mentions, and a parse-free script that merely names
    `.codeyam/editor.json` beside its real output is not rewriting it.

    A write of the preview-origin keys is left to `preview_origin_hand_write_target`,
    whose refusal names the one verb that performs both coupled writes.

    When git cannot answer, existence on disk stands in for tracked-ness — the
    fail-closed direction `tracked_source_lookup` takes.

    A scenario file `register` wrote this session is judged too
    (`_registered_scenario_files`): it is untracked only until the commit that
    carries it. VM-4 12b0c76c `sed -i`'d one and went unrefused."""
    consulted = "git ls-files"
    if preview_origin_hand_write_target(command):
        return [], consulted
    found = []
    for source in sources:
        if not source.explicit or not is_textual_json_transform(source.text):
            continue
        candidates = eligible_json_pathspecs(source.explicit, project_dir)
        if not candidates:
            continue
        listed = _git_ls_files(candidates, project_dir)
        if listed is None:
            listed = [p for p in candidates if os.path.isfile(os.path.join(project_dir, p))]
            consulted = _DISK_FALLBACK_CONSULTED
        else:
            registered = _registered_scenario_files(
                [p for p in candidates if p not in listed], project_dir
            )
            if registered:
                listed = sorted(listed + registered)
                consulted = _REGISTERED_SCENARIO_CONSULTED
        found.extend((path, source.script) for path in listed)
    return found, consulted


# Where `register` writes scenario files. An untracked, non-ignored file here
# is one the feature's commit will carry, not scratch output.
_SCENARIOS_DIR = ".codeyam/scenarios/"

# The evidence phrase when a judged target was a not-yet-committed scenario.
_REGISTERED_SCENARIO_CONSULTED = (
    "git ls-files, plus untracked non-ignored files under .codeyam/scenarios/ "
    "(register wrote them and the commit carries them)"
)


def _registered_scenario_files(untracked, project_dir):
    """The members of `untracked` (repo-relative, not listed by git) that sit
    under `.codeyam/scenarios/`, exist on disk, and are not git-ignored.

    Scoped to that one directory: the general untracked exemption (for /tmp,
    the scratchpad, fresh generator output) is unchanged everywhere else. When
    `git check-ignore` cannot answer, none count as ignored — the fail-closed
    direction."""
    present = [
        p
        for p in untracked
        if p.startswith(_SCENARIOS_DIR) and os.path.isfile(os.path.join(project_dir, p))
    ]
    if not present:
        return []
    ignored = _git_ignored_paths(present, project_dir)
    return [p for p in present if p not in ignored]


def _git_ignored_paths(paths, project_dir):
    """The set of `paths` (repo-relative) that `git check-ignore` reports as
    ignored in `project_dir`. Empty when none are, and empty when git cannot
    answer (not a repo, git missing, timeout) — callers treat an unanswered
    path as NOT ignored, the fail-closed direction for a guard."""
    if not paths:
        return set()
    try:
        # `-z` is only accepted with `--stdin`; without it git refuses and the
        # guard would silently treat every path as not ignored.
        result = subprocess.run(
            ["git", "check-ignore", "--stdin", "-z"],
            cwd=project_dir,
            input="\0".join(paths) + "\0",
            capture_output=True,
            text=True,
            timeout=_GIT_LOOKUP_TIMEOUT_SECS,
        )
    except Exception:
        return set()
    if result.returncode != 0:
        return set()
    return {p for p in result.stdout.split("\0") if p}


def scripted_source_rewrite_target(command, project_dir, cwd=None):
    """The git-tracked source file a scripted in-process rewrite would clobber,
    or None when `command` is not one. The verdict half of
    `scripted_rewrite_stage`, for callers that need only the path."""
    found = scripted_rewrite_stage(command, project_dir, cwd)
    return found[0] if found else None


# --- Split-by-script notice ------------------------------------------------
#
# The scripted-rewrite guard judges only TRACKED write targets, so a script that
# reads a tracked source file and writes its content out into NEW files passes
# it: the new files stay untracked until staged. Two file splits on 2026-10-24/25
# were done exactly that way (VM 10 `wait_for/`, VM 18 `branch_queue/`), and VM
# 10's awk mis-counted a function's end mid-split. Content moved out of a
# tracked file is tracked source in every way that matters, since a reviewer
# reads it as a diff. So this WARNS rather than refuses: a generator that writes
# fresh output beside its input has the same shape, and the hook cannot tell
# the two apart. The one exception is a split carved out by line range or marker
# search (`line_range_split`), which no generator does and which produced both
# measured broken splits — that shape is refused.


def is_split_destination(source, written):
    """True when `written` sits where content split out of `source` would land:
    same suffix, and either inside `source`'s directory (`src/a.rs` →
    `src/a/b.rs`, `src/b.rs`) or, for a file at the repo root, under a
    directory named for it (`setup.py` → `setup/x.py`). Pure."""
    stem, suffix = os.path.splitext(source)
    if written == source or os.path.splitext(written)[1].lower() != suffix.lower():
        return False
    parent = os.path.dirname(source)
    return written.startswith(f"{parent}/" if parent else f"{stem}/")


def _has_brace_group(command):
    """True when `command` holds a `{ …; }` group, whose shared redirect writes
    what every member printed — so no member's output is its own."""
    return any(
        segment.strip()[:1] in ("{", "}")
        for segment, _ in _split_commands_with_separators(command)
    )


def _nested_segments(command):
    """The segments of `command` that run inside a `$( … )` / backtick capture
    or a `( … )` subshell, whose output can feed a write in another statement
    (`X=$(sed -n 1,9p a.rs); echo "$X" > b.rs`). A segment at the top level
    prints to the terminal unless its own pipeline redirects."""
    nested = []
    depth, in_backtick = 0, False
    for segment, separator in _split_commands_with_separators(command):
        if depth > 0 or in_backtick:
            nested.append(segment)
        if separator == "(":
            depth += 1
        elif separator == ")":
            depth = max(0, depth - 1)
        elif separator == "`":
            in_backtick = not in_backtick
    return nested


def terminal_only_paths(command, project_dir):
    """The eligible paths `command` names ONLY in top-level pipelines that write
    nothing, so their content cannot flow into a write — `sed -n 1,10p a.rs`
    run as its own statement prints to the terminal. A path named inside a
    capture or subshell (`_nested_segments`) is never quiet, and a `{ …; } > f`
    group anywhere makes every path count (empty result).

    A capture elsewhere in the command does not disqualify a top-level read.
    VM 20 cfa9ac3d's `rustfmt highlight_due.rs post.rs` stood beside a `$( … )`
    in another statement, and the whole command was judged a split of
    `highlight_due.rs` because of it.

    A path that appears in no shell pipeline at all — named inside an
    interpreter heredoc body, which the splitter elides — is never returned:
    that program may read it and write the new file in one process.

    VM 19 1e3b8969 appended to a new `scenario_data_file.rs` with `cat >>` and,
    as a separate statement, printed `sed -n 388,400p preview_kind.rs`; the
    split guard refused a command that moved nothing."""
    if _has_brace_group(command):
        return set()
    flowing, quiet = set(), set()
    for segment in _nested_segments(command):
        flowing.update(eligible_pathspecs(_path_tokens(segment), project_dir))
    for stages in _pipelines(command):
        text = " | ".join(stages)
        explicit, opaque, _ = write_targets(text)
        paths = eligible_pathspecs(_path_tokens(text), project_dir)
        (flowing if explicit or opaque else quiet).update(paths)
    return quiet - flowing


def split_by_script_target(command, project_dir):
    """`(source, written)` when `command` writes an UNTRACKED source file at a
    split destination (`is_split_destination`) of a tracked source file it also
    names, else None.

    Only RESOLVED write targets are judged. An opaque target already falls back
    to every tracked path the command mentions in `scripted_rewrite_verdict`,
    which refuses, so this notice would never be reached for it."""
    explicit, _, _ = write_targets(command)
    written = eligible_pathspecs(explicit, project_dir)
    if not written:
        return None
    already_tracked = set(tracked_source_paths(written, project_dir))
    new_files = [path for path in written if path not in already_tracked]
    if not new_files:
        return None
    terminal_only = terminal_only_paths(command, project_dir)
    mentioned = [
        path
        for path in eligible_pathspecs(_path_tokens(command), project_dir)
        if path not in written and path not in terminal_only
    ]
    sources = tracked_source_paths(mentioned, project_dir)
    for new_file in new_files:
        for source in sources:
            if is_split_destination(source, new_file):
                return source, new_file
    return None


def split_by_script_notice(source, written):
    """The non-blocking warning for a `split_by_script_target` match. Names
    both paths and the Edit-based way to move code. Pure."""
    return (
        f"WARNING (split-by-script): this command reads the tracked source file "
        f"`{source}` and writes the new file `{written}` beside it, which is the "
        f"shape of splitting a file by script. Content moved out of a tracked file "
        f"counts as tracked source for this project's Edit-tool rule, even though the "
        f"new file stays untracked until it is staged. A script's diff is computed "
        f"at runtime, so a reviewer never sees what moved. And a script that counts "
        f"braces or function ends parses the language with the wrong grammar: an "
        f"awk split once cut a function in half. Instead, create the new file with "
        f"Write, holding the moved items verbatim. Delete them from `{source}` with "
        f"Edit, and let the compiler's errors list the imports to fix. "
        f"`{cli_command()} editor rename-symbol` renames an identifier across "
        f"source, glossary and registry. This command is NOT blocked: if it is a "
        f"generator writing fresh output, carry on."
    )


# The `split-by-script` shapes that are REFUSED rather than warned about: the
# command carves the new file out of the source by line number or by a marker
# search. Both broken splits measured (an awk that cut a function in half, a
# python marker search that "matched in the wrong place") had this shape, and a
# generator writing fresh output never does. Every other match stays a warning.
_LINE_RANGE_SPLIT_SHAPES = (
    # python: `lines = f.readlines()` / `.splitlines()` / `.split('\n')`, then a
    # slice such as `L[316:443]` or `lines[start:end]`.
    (
        re.compile(r"\.(?:readlines|splitlines)\(|\.split\(\s*['\"]\\n['\"]\s*\)"),
        re.compile(r"\[[^\[\]\n]*:[^\[\]\n]*\]"),
        "a python line slice",
    ),
    # `sed -n '120,240p'`, `sed -n '/^fn a/,/^}/p'`
    (
        re.compile(
            r"\bsed\b[^|;&\n]*['\"]?(?:\d+|/[^/\n]+/)\s*,\s*(?:\d+|\$|/[^/\n]+/)\s*p"
        ),
        None,
        "a `sed` line range",
    ),
    # `awk 'NR>=120 && NR<=240'`
    (re.compile(r"\bawk\b[^\n]*\bNR\s*(?:[<>]=?|==)\s*\d+"), None, "an `awk` NR range"),
)

# `head -n 240 src | tail -n +120 > new`. Judged per pipeline, unlike the shapes
# above (see `_pipeline_carves_by_line_count`).
_HEAD_TAIL_LINE_COUNT = re.compile(
    r"\b(?:head|tail)\s+(?:-n\s*\+?\d+|-\+?\d+|--lines(?:=|\s+)\+?\d+)"
)


def _pipeline_carves_by_line_count(command, split=None, project_dir=None):
    """True when ONE pipeline of `command` holds a `head`/`tail` line count and
    redirects into a file. Given `split` — `(source, written)` from
    `split_by_script_target` — that same pipeline must also name `source` (as an
    argument, or behind `cat`/`<`) and write `written`. Pure.

    A head/tail count is the most common output filter there is: VM 20
    cfa9ac3d's `refresh-tests … | tail -60` and VM 29 a3c90d29's
    `grep -n … units.rs | head -3` each carved nothing, but matching the count
    anywhere in the command called both a split "by a head/tail line count"."""
    for stages in _pipelines(command):
        text = " | ".join(stages)
        if not _HEAD_TAIL_LINE_COUNT.search(text):
            continue
        explicit, _, _ = write_targets(text)
        if not explicit:
            continue
        if split is None:
            return True
        source, written = split
        if written in eligible_pathspecs(explicit, project_dir) and source in eligible_pathspecs(
            _path_tokens(text), project_dir
        ):
            return True
    return False


def line_range_split(command, split=None, project_dir=None):
    """A short phrase naming the line-range or marker-search shape `command`
    uses to carve out a file, else None. Pure.

    Judged only alongside `split_by_script_target`, which has already proven
    the command reads a tracked source and writes a new sibling of it; pass its
    `split` (and `project_dir`) so a head/tail count is credited only to the
    pipeline that carries that move."""
    for primary, secondary, label in _LINE_RANGE_SPLIT_SHAPES:
        if primary.search(command) and (secondary is None or secondary.search(command)):
            return label
    if _pipeline_carves_by_line_count(command, split, project_dir):
        return "a `head`/`tail` line count"
    return None


def line_range_split_refusal(source, written, shape):
    """The `(reason, next_action, evidence)` triple for a split done by line
    range. Pure."""
    return (
        f"this command reads the tracked source file `{source}` and writes the new "
        f"file `{written}` beside it by {shape}, which is splitting a file by "
        f"script. A line count or a marker search parses the language with the "
        f"wrong grammar: one such split cut a function in half, another matched "
        f"its markers in the wrong place. Content moved out of a tracked file "
        f"counts as tracked source for this project's Edit-tool rule, even though "
        f"the new file stays untracked until it is staged.",
        f"create `{written}` with Write holding the moved items verbatim, then "
        f"delete them from `{source}` with Edit (several Edits in one message run "
        f"in parallel), then fix the imports the move breaks.",
        f"`{source}` is git-tracked; `{written}` is an untracked write target at "
        f"its split destination; carved out by {shape}",
    )


def recent_scripted_refusal_age(project_dir, rel_path, now=None):
    """Seconds since the newest `scripted-rewrite` refusal that protected
    `rel_path`, when it is younger than `_REPEAT_WINDOW_SEC`, else None.

    Reads the same log `_record_refusal` writes; an entry with no `path` (one
    written before paths were recorded) never matches. Best-effort: an
    unreadable log reads as no refusal."""
    now = time.time() if now is None else now
    entries, _ = _load_refusal_log(os.path.join(project_dir, _REFUSAL_LOG), now)
    ages = [
        now - e["at"]
        for e in entries
        if e.get("path") == rel_path
        and str(e.get("fingerprint", "")).startswith("scripted-rewrite\x00")
    ]
    return min(ages) if ages else None


def write_after_scripted_refusal_target(tool_input, project_dir):
    """`(rel_path, age_secs)` when this Write replaces an existing tracked file
    whose scripted rewrite was refused within `_REPEAT_WINDOW_SEC`, else None.

    A path outside the project, a file that does not exist yet (a new file is
    the split recipe, not a substitute for Edit), or an untracked file never
    match."""
    rel = _repo_relative(tool_input.get("file_path", ""), project_dir)
    if not rel:
        return None
    age = recent_scripted_refusal_age(project_dir, rel)
    if age is None or not os.path.isfile(os.path.join(project_dir, rel)):
        return None
    if not tracked_source_paths([rel], project_dir):
        return None
    return rel, age


def write_after_scripted_refusal_notice(rel_path, age_secs, harness=None):
    """The notice for a whole-file Write over a tracked file shortly after a
    scripted rewrite of that same file was refused. `harness` picks the edit
    vocabulary (`edit_vocab`). Pure.

    A notice, not a block: a whole-file Write is sometimes right (a generated
    file, a rewrite the user asked for). But every measured case came minutes
    after the refusal on the same path — the agent swapping one way around the
    Edit rule for another."""
    vocab = edit_vocab(harness)
    minutes = round(age_secs / 60)
    when = "under a minute ago" if minutes < 1 else f"about {minutes} minute(s) ago"
    return (
        f"NOTICE (write-after-scripted-refusal): a scripted rewrite of `{rel_path}` "
        f"was refused {when}, and this Write replaces the "
        f"whole tracked file. A whole-file Write shows the reviewer no old/new text, "
        f"which is what the refusal protected. The move the refusal named is "
        f"{vocab['tool']}: {vocab['batch']}, and for a true replace-everywhere "
        f"{vocab['replace']}. If a full rewrite is genuinely intended (the user "
        f"asked for one, or the file is generated), carry on."
    )


# ── line-budget guard ──────────────────────────────────────────────────
#
# A codeyam-editor project caps `.claude/skills/codeyam-editor/SKILL.md` at a
# line count enforced by a Rust test (`skill_md_is_lean`). Nothing used to say
# so until that test went red — long after the content was written, and under
# Fast Commit possibly not until finalize. One session appended three bullets to
# a file already sitting at exactly 100 lines, discovered the wall from a red
# full-suite run, reverted its own work, and re-authored it as a step-library
# fragment. The content ended up in the right place; the detour was pure waste.
#
# These helpers mirror `commands::editor::line_budget`'s parsing so an edit that
# would exceed the budget is refused BEFORE it lands. They mirror the *parsing*,
# never the *number* — the cap is read from the test that declares it, so raising
# or lowering it stays a one-line edit there.

# Directories never worth walking for the contract test. Mirrors
# `control-api`'s `ALWAYS_EXCLUDED_DIRS`.
_BUDGET_SCAN_EXCLUDED_DIRS = frozenset(("node_modules", ".codeyam", ".git", "target"))

# Upper bound on Rust files examined while looking for the contract. The real
# marker sits in a test file near the top of the walk; the cap only stops a
# pathological tree from making a PreToolUse hook slow.
_BUDGET_SCAN_MAX_FILES = 4000

# The "approaching the cap" gradient lives in `line_budget::WARN_MARGIN` and is
# reported by `classify-constrained-files` at plan time. It is deliberately NOT
# mirrored here: this hook can only speak by refusing (exit 2), and a refusal is
# the wrong response to an edit that still fits. What this guard owes is the
# hard stop, worded so the author never has to discover the wall by test.


def _is_rust_comment(line):
    """True for a Rust comment line. Comments DISCUSS the contract; they never
    declare it. Load-bearing: `line_budget.rs`'s own doc comment names the parsed
    construct, and a parser that read comments latched onto that placeholder and
    reported a guarded path of `…SKILL.md` — a lookup matching no real file, which
    silently disabled this guard."""
    return line.lstrip().startswith("//")


def read_rel_skill_path(line):
    """The guarded SKILL.md argument of a `read_rel("…")` call, or None."""
    if _is_rust_comment(line):
        return None
    parts = line.split('read_rel("')
    if len(parts) < 2:
        return None
    literal = parts[1].split('"')[0]
    return literal if literal.endswith("SKILL.md") else None


def line_count_limit(line):
    """The integer N from a `line_count <= N` assertion on `line`, or None."""
    if _is_rust_comment(line):
        return None
    parts = line.split("line_count <=")
    if len(parts) < 2:
        return None
    digits = ""
    for ch in parts[1].lstrip():
        if not ch.isdigit():
            break
        digits += ch
    return int(digits) if digits else None


def parse_lean_contract(test_src):
    """`(guarded repo-relative path, max line count)` from the contract test
    source, or None when either literal is absent."""
    path = None
    limit = None
    for line in test_src.splitlines():
        if path is None:
            path = read_rel_skill_path(line)
        if limit is None:
            limit = line_count_limit(line)
        if path is not None and limit is not None:
            return (path, limit)
    return None


def _is_integration_test_path(path):
    """True when `path` sits under a `tests/` directory.

    The enforced contract is an integration test. A `src/` file carrying the
    marker is documentation about the contract or a test *fixture* imitating it —
    `line_budget.rs` and `classify_constrained_files.rs` both hold one — and
    parsing a fixture yields a cap that belongs to nobody."""
    return "tests" in path.replace("\\", "/").split("/")


def discover_lean_contract(project_dir):
    """Scan the project's Rust integration tests for the `skill_md_is_lean`
    marker and parse the contract out of it. None when the project enforces no
    cap — the correct degradation, and what makes this guard silent on every
    project that is not codeyam-editor itself."""
    examined = 0
    for root, dirs, files in os.walk(project_dir):
        dirs[:] = [d for d in dirs if d not in _BUDGET_SCAN_EXCLUDED_DIRS]
        if not _is_integration_test_path(os.path.relpath(root, project_dir)):
            continue
        for name in files:
            if not name.endswith(".rs"):
                continue
            examined += 1
            if examined > _BUDGET_SCAN_MAX_FILES:
                return None
            try:
                with open(os.path.join(root, name), "r", encoding="utf-8") as f:
                    src = f.read()
            except Exception:
                continue
            if "skill_md_is_lean" in src:
                parsed = parse_lean_contract(src)
                if parsed:
                    return parsed
    return None


def projected_line_count(tool_name, tool_input, current_body):
    """The line count `file_path` would have AFTER this Write/Edit, or None when
    it cannot be determined.

    Write replaces the whole file, so its `content` is the answer outright. Edit
    is computed by performing the same substring replacement in memory — exact,
    rather than a line-delta estimate that drifts on a multi-line old_string. An
    Edit whose `old_string` is not present changes nothing, so it is left to the
    Edit tool's own error rather than judged here."""
    if tool_name == "Write":
        content = tool_input.get("content")
        return None if content is None else len(content.splitlines())
    old = tool_input.get("old_string")
    new = tool_input.get("new_string")
    if current_body is None or old is None or new is None or old not in current_body:
        return None
    if tool_input.get("replace_all"):
        return len(current_body.replace(old, new).splitlines())
    return len(current_body.replace(old, new, 1).splitlines())


def line_budget_refusal(rel_path, limit, current, projected):
    """The `(reason, next_action)` pair for an edit that would break a file's
    line budget.

    The reason states the arithmetic — an author who sees `100/100, this edit
    makes it 103` knows immediately that the target is wrong rather than that the
    file is off limits. The next action names the whole fragment mechanism: the
    command, the file it writes, the placeholder, the substitution site, and the
    leak test. Naming only the destination ("move it into step .txt files") is
    what left the four steps to be rediscovered by reading a sibling."""
    return (
        f"`{rel_path}` is at its enforced line budget: {current}/{limit} lines, and "
        f"this edit would make it {projected}. The `skill_md_is_lean` test would go "
        f"red — possibly not until finalize, long after this content is written. The "
        f"cap is not a bug to route around: hitting it is what moves operational "
        f"guidance into the step library, where a step body re-reads it every step "
        f"instead of once per session.",
        f"author a step-library fragment instead. Run "
        f"`{cli_command()} editor new-step-fragment <name> --slug <slug>`: it writes "
        f"crates/codeyam-editor/src/commands/editor/steps/library/fragments/<name>_block.txt, "
        f"adds the `include_str!` substitution for `{{<name>_block}}` in "
        f"crates/codeyam-editor/src/commands/editor/step_render_substitutions.rs, inserts the "
        f"placeholder into "
        f"each named slug's .txt, and prints the placeholder-leak test to add. Then put "
        f"this guidance in that fragment. To check any file's remaining headroom first: "
        f"`{cli_command()} editor classify-constrained-files {rel_path}`.",
    )


def line_budget_violation(tool_name, tool_input, project_dir):
    """`(rel_path, limit, current, projected)` when this Write/Edit would push a
    line-budgeted file past its cap, else None.

    Cheap in the common case: the contract scan is skipped entirely unless the
    target is named `SKILL.md`, so an ordinary source edit pays one basename
    comparison."""
    file_path = tool_input.get("file_path", "")
    if os.path.basename(file_path) != "SKILL.md":
        return None
    rel = _repo_relative(file_path, project_dir)
    if not rel:
        return None
    contract = discover_lean_contract(project_dir)
    if not contract:
        return None
    guarded, limit = contract
    if rel.replace("\\", "/") != guarded:
        return None
    try:
        with open(os.path.join(project_dir, guarded), "r", encoding="utf-8") as f:
            body = f.read()
    except Exception:
        body = None
    projected = projected_line_count(tool_name, tool_input, body)
    if projected is None or projected <= limit:
        return None
    current = len(body.splitlines()) if body is not None else 0
    return (rel, limit, current, projected)


def compound_stage_evidence(stage, stage_count):
    """The sentence a refused COMPOUND command owes: which stage matched, and
    that nothing ran.

    A refusal is all-or-nothing — the hook returns exit 2 before the shell sees
    any of it — so the safe half of `cp <backup> && perl -0pi …` is lost too.
    Saying which half matched, and that the other did NOT run, is the difference
    between re-issuing the safe half and silently continuing without it.

    Silent when the stage cannot be attributed. An interpreter heredoc splits
    into many pseudo-stages that are fragments of one program, not commands, so
    claiming it is an "11-stage compound command" would be worse than saying
    nothing."""
    if not stage or stage_count < 2:
        return ""
    return (
        f"this is a {stage_count}-stage compound command and the match is in "
        f"stage `{stage}`; NOTHING ran — the other stage(s) were refused with "
        f"it, so re-issue any safe half (a `cp` backup, a `mkdir`) on its own"
    )


def prefix_assigned_interpreter_operand(command):
    """`(name, program)` when an interpreter in `command` is handed `"$name"`
    as an argument and `name`'s only binding is an assignment PREFIXING that
    same command (`OUT=x.json python3 - "$OUT"`) — else None.

    The shell expands `"$OUT"` before a prefix assignment takes effect, so the
    script really receives an empty argument, and `_shell_variable_values`
    rightly declines to resolve it. VM15 e04c941c followed the refusal's own
    `F=path` … `python3 - "$F"` hint in exactly this shape and was refused
    again with nothing saying why."""
    lexed = _lex_shell_words(command)
    if lexed is None:
        return None
    for words in lexed[0]:
        texts = [w[0] for w in words]
        wi = _command_word_index(texts)
        if wi is None:
            continue
        program = _program_name(texts[wi])
        if not (_PYTHON_INTERPRETER.match(program) or program in _JS_INTERPRETERS):
            continue
        prefixed = {
            tok.split("=", 1)[0] for tok in texts[:wi] if _ASSIGNMENT.match(tok)
        }
        for tok in texts[wi + 1:]:
            for match in re.finditer(r"\$\{?([A-Za-z_][A-Za-z0-9_]*)\}?", tok):
                name = match.group(1)
                if name in prefixed and _shell_variable_values(command, name) is None:
                    return name, program
    return None


def _prefix_trap_lead(command):
    """The sentence a refusal leads with when `command` hands an interpreter a
    prefix-assigned variable (`prefix_assigned_interpreter_operand`), naming
    the corrected `NAME=…; python3 - "$NAME"` form — else ""."""
    trap = prefix_assigned_interpreter_operand(command) if command else None
    if not trap:
        return ""
    name, program = trap
    return (
        f"`{name}=… {program} - \"${name}\"` passes an EMPTY argument: the "
        f"shell expands `\"${name}\"` before a prefix assignment applies, so "
        f"the hook cannot resolve it either. Write `{name}=…; {program} - "
        f"\"${name}\"` (note the `;`) to bind it first. "
    )


def _inferred_target_refusal(path, append_only, command="", harness=None):
    """The `(reason, next_action)` pair when the write's destination could not
    be resolved and `path` is only a tracked file the command MENTIONS.

    It must not claim the command writes `path` — that is an inference, and an
    agent told its command rewrites a file it demonstrably never opens learns to
    read the next refusal as a false positive. The block itself stays: erring
    safe on an unresolvable target is what makes the guard worth having.

    When `command` hands an interpreter a prefix-assigned variable
    (`prefix_assigned_interpreter_operand`), that is very likely WHY the target
    did not resolve, so the reason leads with it and the corrected form."""
    construct = "an append" if append_only else "a scripted write"
    prefix = _prefix_trap_lead(command)
    vocab = edit_vocab(harness)
    return (
        f"{prefix}this command performs {construct} whose destination could not be "
        f"resolved statically, and `{path}` is a tracked source file the command "
        f"mentions — so it is refused as if it wrote that file. A scripted write "
        f"computes its diff at runtime, so the change never appears in the "
        f"transcript a reviewer reads, and it bypasses the file-state tracking "
        f"that lets Edit refuse a file that changed underneath it.",
        f"if the destination is NOT tracked source, make it legible and re-run: "
        f"bind it to a literal in the same command — `p = \"path\"` … "
        f"`open(p, \"w\")`, or `F=path; python3 - \"$F\"` (a separate "
        f"assignment, not a `F=path python3 …` prefix) reading "
        f"`sys.argv[1]` — and the hook judges that path instead of every path the "
        f"command mentions. If it IS tracked source, use {vocab['tool']}; "
        f"{vocab['batch']}, and for a replace-every-occurrence pass "
        f"{vocab['replace']}.",
    )


def _script_run_refusal(path, append_only, target_inferred, script, command="", harness=None):
    """`scripted_rewrite_refusal` for a write found inside the script file
    `script` rather than in the command. Its first sentence — the claim about
    what THIS command does — is replaced with one about running the script; the
    explanation and the recovery are the command-text variant's, unchanged."""
    reason, next_action = scripted_rewrite_refusal(
        path, append_only, target_inferred, harness=harness
    )
    lead = _prefix_trap_lead(command) if target_inferred else ""
    if target_inferred:
        construct = "an append" if append_only else "a scripted write"
        claim = (
            f"the script `{script}` this command runs performs {construct} "
            f"whose destination could not be resolved statically, and "
            f"`{path}` is a tracked source file the script mentions — so it "
            f"is refused as if it wrote that file"
        )
    else:
        verb = "would append to" if append_only else "would rewrite"
        claim = f"running `{script}` {verb} the tracked source file `{path}`"
    return (
        f"{lead}{claim}. The hook read the script: a script file is an inline "
        f"heredoc with one extra step. " + reason.split(". ", 1)[-1],
        next_action,
    )


def scripted_rewrite_refusal(
    path, append_only=False, target_inferred=False, script="", command="", harness=None
):
    """The `(reason, next_action)` pair for a refused scripted write. Names the
    path that matched and the sanctioned alternatives — batching is the reason
    agents reach for a script, so the refusal has to answer it.

    Branches on how the path was FOUND before anything else: a resolved target
    gets the definite wording below, an inferred one gets
    `_inferred_target_refusal`, which says what the hook could and could not
    see.

    Branches on the CONSTRUCT, not the file. `cat >> file` is refused for the
    same two reasons a rewrite is (the diff is computed at runtime so it never
    reaches the transcript, and it bypasses Edit's file-state tracking), but it
    does not parse the file or self-match generated code, and none of
    `replace_all` / `rename-symbol` answers "add 100 lines to the end". Calling
    it a rewrite and offering replace-shaped recoveries left the agent to
    re-read the file tail and synthesize an anchor by hand — the round trip
    that made this the most-hit block on the fleet.

    `script` names the file a run interpreter reads its program from when the
    write lives there rather than in the command (`python3 x.py`), so the
    reason says what running it would do.

    `command`, when given, is the Bash command refused; an inferred target's
    reason then names a prefix-assignment binding that left it unresolved.

    A `.json` path reaches here only through `textual_json_rewrite_targets` —
    the suffix is outside `SOURCE_SUFFIXES` — so it gets its own wording.

    `harness` (the payload's `harness` marker) picks the edit tool the recovery
    names — see `edit_vocab`; absent, the wording is Claude Code's."""
    if path.lower().endswith(".json"):
        return textual_json_rewrite_refusal(path, script, harness)
    if script:
        return _script_run_refusal(
            path, append_only, target_inferred, script, command, harness
        )
    if target_inferred:
        return _inferred_target_refusal(path, append_only, command, harness)
    vocab = edit_vocab(harness)
    if append_only:
        return (
            f"this command appends to the tracked source file `{path}`. "
            f"An append is still a write whose diff is computed at runtime, so "
            f"the change never appears in the transcript a reviewer reads; and "
            f"it bypasses the file-state tracking that lets Edit refuse a file "
            f"that changed underneath it.",
            f"use {vocab['tool']} anchored on the file's existing final construct: "
            f"{vocab['anchor']}. Batching is not a reason to "
            f"script — {vocab['batch']}. Writing "
            f"to an untracked file, to /tmp, or to the scratchpad is unaffected.",
        )
    return (
        f"this command machine-rewrites the tracked source file `{path}`. "
        f"A scripted in-process rewrite (`open(p, 'w')`, `.write_text(`, `sed -i`, "
        f"`perl -pi`) computes its diff at runtime, so the change never appears in "
        f"the transcript a reviewer reads; it parses the language with the wrong "
        f"grammar and self-matches the code it just generated; and it bypasses the "
        f"file-state tracking that lets Edit refuse a file that changed underneath "
        f"it.",
        f"use {vocab['tool']}. Batching is not a reason to script — "
        f"{vocab['batch']}. For a genuine "
        f"replace-every-occurrence pass {vocab['replace']}; to rename "
        f"an identifier across source + glossary + registry run "
        f"`{cli_command()} editor rename-symbol`. Writing to an untracked file, to "
        f"/tmp, or to the scratchpad is unaffected.",
    )


def textual_json_rewrite_refusal(path, script="", harness=None):
    """The `(reason, next_action)` pair for a text-surgery rewrite of the
    tracked JSON file `path`. Says why parse-and-dump is still fine, so the
    refusal is not read as "JSON may never be scripted"; for
    `.codeyam/editor.json` it names the editor's own writers, because a
    `testRunners` command or a per-machine override is what dbae0c51 was
    actually changing. `harness` picks the edit vocabulary (`edit_vocab`)."""
    vocab = edit_vocab(harness)
    actor = f"running `{script}`" if script else "this command"
    reason = (
        f"{actor} rewrites the tracked JSON file `{path}` by text surgery "
        f"(`.replace(`, `re.sub(`, `sed -i`/`perl -pi`) without ever parsing it. "
        f"That edits JSON with the wrong grammar, computes its diff at runtime so "
        f"the change never appears in the transcript a reviewer reads, and "
        f"bypasses the file-state tracking that lets Edit refuse a file that "
        f"changed underneath it. Rewriting JSON THROUGH a parser (load, change, "
        f"dump) is the sanctioned shape and is not refused."
    )
    if path == ".codeyam/editor.json" or path.endswith("/.codeyam/editor.json"):
        cli = cli_command()
        next_action = (
            f"for a `testRunners` entry run `{cli} editor configure-test-runner "
            f"'<json>'`; for a per-machine change run `{cli} editor "
            f"config-override <path> <value>` (it writes `editor.local.json`); "
            f"otherwise use {vocab['tool']} — {vocab['batch']}."
        )
    else:
        next_action = (
            f"use {vocab['tool']} — {vocab['batch']}, and for a "
            f"replace-every-occurrence pass {vocab['replace']} — or "
            f"rewrite it through a parser: load the JSON, change the value, dump it."
        )
    return reason, next_action


# --- Edits that would leave the editor config unparseable --------------------
#
# The textual-rewrite guard above judges HOW a file is changed; this one judges
# WHAT the change leaves behind. On VM-3 an Antigravity agent edited
# `.codeyam/editor.json` ~89 times with its Replace tool and one of those edits
# dropped the final `}`; every later CLI call and the broker failed on a file
# nothing had checked. Edit/Write are the sanctioned tools, so the refusal is
# not of the tool but of the result: the post-edit text is computed from the
# current file and refused only when `json.loads` rejects it. The step hook's
# PostToolUse backstop keeps its own copy of the file list: each hook is a
# self-contained script, so a shared module would be one more file every
# installer and copy-drift check must ship before either hook can import.
_EDITOR_CONFIG_FILES = (".codeyam/editor.json", ".codeyam/editor.local.json")


def editor_config_rel(project_dir, file_path):
    """The project-relative editor config path `file_path` names, or None.
    A relative `file_path` resolves against `project_dir`. Pure."""
    if not isinstance(file_path, str) or not file_path:
        return None
    if not os.path.isabs(file_path):
        file_path = os.path.join(project_dir, file_path)
    rel = os.path.relpath(os.path.normpath(file_path), os.path.normpath(project_dir))
    rel = rel.replace(os.sep, "/")
    return rel if rel in _EDITOR_CONFIG_FILES else None


def edited_text(current, tool_name, tool_input):
    """The text a Write/Edit/MultiEdit call would leave, applied to `current`,
    or None when it cannot be computed — an anchor missing from the file, or a
    payload shape this does not know. None is never a refusal: the tool itself
    rejects a missing anchor, and the PostToolUse backstop sees what it wrote.
    Edit replaces the first occurrence unless `replace_all`, as the tool does
    (a non-unique anchor is the tool's own refusal). Pure."""
    if tool_name == "Write":
        content = tool_input.get("content")
        return content if isinstance(content, str) else None
    if current is None:
        return None
    edits = tool_input.get("edits") if tool_name == "MultiEdit" else [tool_input]
    if not isinstance(edits, list) or not edits:
        return None
    text = current
    for edit in edits:
        if not isinstance(edit, dict):
            return None
        old, new = edit.get("old_string"), edit.get("new_string")
        if not isinstance(old, str) or not isinstance(new, str) or not old or old not in text:
            return None
        text = text.replace(old, new) if edit.get("replace_all") else text.replace(old, new, 1)
    return text


def json_parse_error(text):
    """`(error, line_text)` when `json.loads(text)` fails, else None.
    `line_text` is the line the parser stopped on, stripped — "" when the
    position is past the last line (a truncated file). Pure."""
    try:
        json.loads(text)
    except ValueError as error:
        lines = text.splitlines()
        lineno = getattr(error, "lineno", 0)
        line_text = lines[lineno - 1].strip() if 0 < lineno <= len(lines) else ""
        return error, line_text
    return None


def describe_json_error(error):
    """`"<msg> at line L column C"` for a `json.JSONDecodeError`, or just the
    message for any other error (a `UnicodeDecodeError` has no position). Pure."""
    msg = getattr(error, "msg", None) or str(error)
    if hasattr(error, "lineno") and hasattr(error, "colno"):
        return f"{msg} at line {error.lineno} column {error.colno}"
    return msg


def editor_config_edit_parse_error(project_dir, tool_name, tool_input):
    """`(rel_path, error, line_text)` when this Write/Edit/MultiEdit of an
    editor config file would leave text `json.loads` rejects, else None.
    Reads the current file for an Edit; an unreadable one is not judged."""
    if tool_name not in ("Write", "Edit", "MultiEdit"):
        return None
    rel = editor_config_rel(project_dir, tool_input.get("file_path"))
    if rel is None:
        return None
    current = None
    if tool_name != "Write":
        try:
            with open(os.path.join(project_dir, rel), encoding="utf-8") as f:
                current = f.read()
        except (OSError, UnicodeDecodeError):
            return None
    text = edited_text(current, tool_name, tool_input)
    found = json_parse_error(text) if text is not None else None
    if found is None:
        return None
    error, line_text = found
    return rel, error, line_text


def _without_glossary_skip(doc):
    """`doc` with `audit.glossarySkip` removed — and an `audit` block left
    empty by that removal dropped too, since the editor's writer drops a table
    it empties. A non-object `doc` or `audit` is returned unchanged. Pure."""
    if not isinstance(doc, dict):
        return doc
    audit = doc.get("audit")
    if not isinstance(audit, dict) or "glossarySkip" not in audit:
        return doc
    rest = {k: v for k, v in audit.items() if k != "glossarySkip"}
    out = {k: v for k, v in doc.items() if k != "audit"}
    if rest:
        out["audit"] = rest
    return out


def glossary_skip_hand_edit(project_dir, tool_name, tool_input):
    """True when this Write/Edit/MultiEdit of `.codeyam/editor.json` changes
    `audit.glossarySkip` and nothing else. A hand edit breaks editor.json's
    write-record chain, so `commit-state` holds the whole file — the cycle's
    own `glossary-skip-add` rows included — out of the feature commit as an
    outside edit; every skip-list change has an exact CLI equivalent. Compares
    PARSED documents, so an edit that also changes another key (many have no
    writer command) is not judged here, and an unparseable result is left to
    the `editor-json-would-not-parse` guard. The skip list lives only in
    `editor.json`, never `editor.local.json`."""
    if tool_name not in ("Write", "Edit", "MultiEdit"):
        return False
    if editor_config_rel(project_dir, tool_input.get("file_path")) != ".codeyam/editor.json":
        return False
    try:
        with open(os.path.join(project_dir, ".codeyam", "editor.json"), encoding="utf-8") as f:
            current = f.read()
    except (OSError, UnicodeDecodeError):
        return False
    text = edited_text(current, tool_name, tool_input)
    if text is None:
        return False
    try:
        before, after = json.loads(current), json.loads(text)
    except ValueError:
        return False
    return before != after and _without_glossary_skip(before) == _without_glossary_skip(after)


def glossary_skip_hand_edit_refusal(tool_name):
    """The `(reason, next_action)` for a skip-list-only hand edit of
    `editor.json`. Pure."""
    cli = cli_command()
    reason = (
        f"this {tool_name} changes only `audit.glossarySkip` in `.codeyam/editor.json`. "
        f"A hand edit breaks the file's write record, so `commit-state` holds the "
        f"WHOLE file — this cycle's own skip-adds included — out of the feature "
        f"commit as an edit made outside the editor (the VM-3 incident)."
    )
    next_action = (
        f"use the editor's writers: `{cli} editor glossary-skip-remove --missing-files` "
        f"drops every row whose file is gone; `{cli} editor glossary-skip-remove "
        f"--file <f> --name <n>` drops one row; `{cli} editor glossary-skip-add "
        f"--file <f> --name <n> --reason <r>` adds one (remove then add to change a reason)."
    )
    return reason, next_action


# A plan's `## Acceptance Values` table is the numbers the cycle's tests must
# pin, and the review gate checks the tests against it. On a client's
# unattended physics build the tests drifted to match code that was 2.5% off;
# the same drift is one Edit away on the table itself, which would turn the
# gate into a rubber stamp. Only `required` rows block a build, so only they
# are protected: once a cycle starts BUILDING a plan, an agent edit that moves
# a `required` row's value or bound, loosens its tolerance, lowers its level,
# or deletes it is refused. Everything else passes — formatting, `target` /
# `advisory` rows, raising a level — and any edit at or before Confirm Plan,
# when no code exists yet to drift toward. When a `required` value truly cannot
# be met, the agent asks the user about the requirement (measured vs planned),
# never hands them the edit to make.
_ACCEPTANCE_HEADING = "## acceptance values"

# Workflow slugs at or before the plan's Confirm step.
_ACCEPTANCE_PRE_BUILD_SLUGS = frozenset(
    (
        "assist-triage",
        "ui-plan",
        "backend-plan",
        "explore",
        "ui-confirm-plan",
        "backend-confirm-plan",
    )
)

# Mirrors `Bound::SPELLINGS` in plan_acceptance_values.rs, longest first.
_ACCEPTANCE_BOUNDS = (("<=", "le"), (">=", "ge"), ("≤", "le"), ("≥", "ge"), ("<", "lt"), (">", "gt"))
_ACCEPTANCE_NO_TOLERANCE = frozenset(("", "-", "—", "exact", "n/a", "none"))
# Mirrors `Level` in plan_acceptance_values.rs: rank orders "lowering".
_ACCEPTANCE_LEVELS = {"advisory": 0, "target": 1, "required": 2}


def _acceptance_level(cell):
    """The rank of a Level cell (empty → target), or None for an unknown word."""
    word = cell.strip().lower()
    return _ACCEPTANCE_LEVELS["target"] if word in ("", "-", "—") else _ACCEPTANCE_LEVELS.get(word)


def _acceptance_number(text):
    """The leading number of `text`, as the Rust `parse_number` reads it
    (`10 s` → 10.0, `−9.81` → -9.81); None when it does not start with one."""
    match = re.match(r"[0-9.eE+\-_]+", text.strip().replace("−", "-"))
    if not match:
        return None
    try:
        value = float(match.group(0).replace("_", ""))
    except ValueError:
        return None
    return value if value == value and abs(value) != float("inf") else None


def _acceptance_tolerance(text):
    """`("abs", v)` / `("rel", fraction)`, or `("raw", text)` when unreadable.
    A leading bound (`≤ 0.001`) reads as the same absolute width."""
    body = text.strip()
    for spelling, _ in _ACCEPTANCE_BOUNDS:
        if body.startswith(spelling):
            body = body[len(spelling):].strip()
            break
    body = body.lstrip("±")
    if body.startswith("+/-"):
        body = body[3:]
    body = body.strip()
    relative = body.endswith("%")
    value = _acceptance_number(body[:-1] if relative else body)
    if value is None:
        return ("raw", text.strip())
    return ("rel", value / 100.0) if relative else ("abs", value)


def _acceptance_row(cells, columns, raw):
    """One data row as `(test, expected, tolerance, bound, level)`, or
    `("raw", row)` when the Rust parser would call it malformed (mid-build
    such a row is advisory, so it is never protected)."""
    test_i, expected_i, tolerance_i, level_i = columns

    def cell(i):
        return cells[i] if i is not None and i < len(cells) else ""

    level = _acceptance_level(cell(level_i))
    if level is None:
        return ("raw", raw)
    test = cell(test_i)
    while test.endswith("()"):
        test = test[:-2]
    test = test.strip()
    expected = cell(expected_i)
    inline = None
    for marker in ("±", "+/-"):
        if marker in expected:
            expected, inline = (p.strip() for p in expected.split(marker, 1))
            break
    expected = expected.strip()
    bound = None
    for spelling, name in _ACCEPTANCE_BOUNDS:
        if expected.startswith(spelling):
            bound, expected = name, expected[len(spelling):].strip()
            break
    number = _acceptance_number(expected)
    if not test or number is None:
        return ("raw", raw)
    tolerance_text = cell(tolerance_i)
    if tolerance_text.lower() in _ACCEPTANCE_NO_TOLERANCE:
        tolerance_text = inline
    tolerance = _acceptance_tolerance(tolerance_text) if tolerance_text is not None else None
    return (test, number, tolerance, bound, level)


def acceptance_rows(section):
    """The parsed rows of an acceptance section: one tuple per data row (see
    `_acceptance_row`). A header without Test/Expected reads as one raw row.
    A small mirror of `parse_acceptance_values`. Pure."""
    rows = []
    columns = None
    for line in (section or "").splitlines()[1:]:
        trimmed = line.strip()
        if not trimmed.startswith("|"):
            continue
        cells = [c.replace("`", "").strip() for c in trimmed.strip("|").split("|")]
        if all(c.strip(":") and set(c.strip(":")) == {"-"} for c in cells):
            continue
        if columns is None:
            lower = [c.lower() for c in cells]
            if "test" not in lower or "expected" not in lower:
                return [("raw", trimmed)]
            tolerance = lower.index("tolerance") if "tolerance" in lower else None
            level = lower.index("level") if "level" in lower else None
            columns = (lower.index("test"), lower.index("expected"), tolerance, level)
            continue
        rows.append(_acceptance_row(cells, columns, trimmed))
    return rows


def _acceptance_width(tolerance, expected):
    """A tolerance as an absolute width: exact is 0, unreadable is loosest."""
    if tolerance is None:
        return 0.0
    kind, value = tolerance
    if kind == "abs":
        return value
    if kind == "rel":
        return value * abs(expected)
    return float("inf")


def _required_row_kept(row, after_rows):
    """True when `after_rows` holds a row for `row`'s test that is still
    `required`, with the same expected value and bound and a tolerance no
    looser. A tighter tolerance passes."""
    test, expected, tolerance, bound, _level = row
    width = _acceptance_width(tolerance, expected)
    return any(
        len(other) == 5
        and other[0] == test
        and other[1] == expected
        and other[3] == bound
        and other[4] == _ACCEPTANCE_LEVELS["required"]
        and _acceptance_width(other[2], other[1]) <= width
        for other in after_rows
    )


def acceptance_required_rows_preserved(before, after, approvals=()):
    """True when every `required` row of section `before` survives in section
    `after` (see `_required_row_kept`), or changes exactly as one of
    `approvals` — the user's recorded answers — allows (see
    `_acceptance_change_approved`). Rows below `required`, unparseable rows,
    formatting and added rows are not judged. Pure."""
    after_rows = acceptance_rows(after)
    return all(
        _required_row_kept(row, after_rows)
        or any(_acceptance_change_approved(a, row, after_rows) for a in approvals)
        for row in acceptance_rows(before)
        if len(row) == 5 and row[4] == _ACCEPTANCE_LEVELS["required"]
    )


# Where `acceptance-row-approval --record-answer` (the question hook's
# observer, fed only by a human answer) records the user's choice.
_ACCEPTANCE_APPROVALS_LOG = ".codeyam/logs/acceptance-row-approvals.jsonl"
_ACCEPTANCE_APPROVAL_VERB = re.compile(r"\beditor\s+acceptance-row-approval\b")


def acceptance_row_approvals(project_dir, selected_plan):
    """The recorded approvals for `selected_plan`, oldest first. A missing log
    or a malformed line is skipped, never an error."""
    try:
        with open(os.path.join(project_dir, _ACCEPTANCE_APPROVALS_LOG), encoding="utf-8") as f:
            lines = f.read().splitlines()
    except (OSError, UnicodeDecodeError):
        return []
    approvals = []
    for line in lines:
        try:
            entry = json.loads(line)
        except ValueError:
            continue
        if isinstance(entry, dict) and entry.get("plan") == selected_plan:
            approvals.append(entry)
    return approvals


_QUESTION_COPY_LOG = ".codeyam/logs/question-copy.jsonl"


def unrecorded_acceptance_answer(project_dir, selected_plan, approvals):
    """The Test of a `required` row whose `acceptance-row-question` the user
    answered (per the question log) without that answer reaching the
    recorder, else None.

    An answer that is not "Keep working toward …", or that was logged with no
    answer at all, should have produced an approval for that plan and Test; its
    absence means the harness's answer never reached the recorder (Antigravity,
    2026-12-08) — a defect to report, not something more asking can fix."""
    prefix = f"The plan `{selected_plan}` requires `"
    recorded = {a.get("test") for a in approvals}
    try:
        with open(os.path.join(project_dir, _QUESTION_COPY_LOG), encoding="utf-8") as f:
            lines = f.read().splitlines()
    except (OSError, UnicodeDecodeError):
        return None
    for line in reversed(lines):
        try:
            entry = json.loads(line)
        except ValueError:
            continue
        if not isinstance(entry, dict) or entry.get("answerSource") != "user":
            continue
        question = entry.get("question")
        if not isinstance(question, str) or not question.startswith(prefix):
            continue
        test = question[len(prefix):].split("`", 1)[0]
        answer = entry.get("answer")
        declined = isinstance(answer, str) and answer.startswith("Keep working toward")
        if test and not declined and test not in recorded:
            return test
    return None


def acceptance_edit_next_action(project_dir, selected_plan):
    """The `Next valid action:` for a refused `required` acceptance-row edit.

    Normally: meet the value, or ask `acceptance-row-question`'s question.
    When the user already answered it and the answer never reached the
    recorder, repeating "recorded automatically" sent a Gemini agent round
    the loop until it handed the edit to the user — so name the defect."""
    unrecorded = unrecorded_acceptance_answer(
        project_dir, selected_plan, acceptance_row_approvals(project_dir, selected_plan)
    )
    if unrecorded:
        return (
            f"the user already answered the `acceptance-row-question` for `{unrecorded}`, "
            "but that answer never reached the approval recorder, so no approval exists "
            "for this edit. This is an editor bug in how this harness forwards answers: "
            "report it to the user as one, with this message. Do not ask the question "
            "again, and do not ask the user to edit the plan or run a command."
        )
    return (
        "meet the requirement: fix the code until a test pins the plan's value and "
        "passes, and keep working while progress is possible. If the value truly "
        f"cannot be met, run `{cli_command()} editor acceptance-row-question --test "
        "<the row's Test> --measured <what you measured> --tried \"<what you tried>\"` "
        "and ask the question it prints exactly as printed. The user's answer is "
        "recorded automatically, and the one edit their chosen option names then "
        "passes this guard. Never hand the user a command, script or file edit: the "
        "table and its edit stay yours."
    )


def _approval_row(spec):
    """An approval's `before` spec as `(expected, tolerance, bound, level)` in
    `_acceptance_row`'s terms, or None when malformed."""
    if not isinstance(spec, dict):
        return None
    expected = spec.get("expected")
    level = _ACCEPTANCE_LEVELS.get(spec.get("level"))
    if not isinstance(expected, (int, float)) or level is None:
        return None
    tolerance = spec.get("tolerance")
    if isinstance(tolerance, dict) and tolerance.get("kind") in ("abs", "rel"):
        tolerance = (tolerance["kind"], float(tolerance.get("value", 0.0)))
    elif tolerance is not None:
        return None
    return (float(expected), tolerance, spec.get("bound"), level)


def _acceptance_change_approved(approval, row, after_rows):
    """True when `approval` was given for `row` exactly as it stands, and
    `after_rows` holds the change the user chose for it:
    `accept` — the measured value, still `required`, same bound, a tolerance
    no looser; `advisory` — the planned or measured value at `advisory` or
    `target`, same bound, a tolerance no looser. Approving 120 → 137 does not
    approve 120 → 0, and deleting the row is never approved."""
    test, expected, tolerance, bound, level = row
    if tolerance is not None and tolerance[0] == "raw":
        return False
    if approval.get("test") != test or _approval_row(approval.get("before")) != (
        expected,
        tolerance,
        bound,
        level,
    ):
        return False
    measured = approval.get("measured")
    if not isinstance(measured, (int, float)):
        return False
    choice = approval.get("choice")
    if choice == "accept":
        values, levels = (float(measured),), (_ACCEPTANCE_LEVELS["required"],)
    elif choice == "advisory":
        values = (expected, float(measured))
        levels = (_ACCEPTANCE_LEVELS["advisory"], _ACCEPTANCE_LEVELS["target"])
    else:
        return False
    return any(
        len(other) == 5
        and other[0] == test
        and other[1] in values
        and other[3] == bound
        and other[4] in levels
        and _acceptance_width(other[2], other[1]) <= _acceptance_width(tolerance, other[1])
        for other in after_rows
    )


def acceptance_section(text):
    """The `## Acceptance Values` section of a plan's text, heading through the
    line before the next `#`/`##` heading, trailing whitespace dropped per line;
    None when the plan has no such section. Pure."""
    lines = text.splitlines()
    for start, line in enumerate(lines):
        if line.strip().lower() != _ACCEPTANCE_HEADING:
            continue
        end = next(
            (j for j in range(start + 1, len(lines)) if lines[j].strip().startswith(("# ", "## "))),
            len(lines),
        )
        return "\n".join(l.rstrip() for l in lines[start:end]).strip()
    return None


def acceptance_table_edit_target(project_dir, selected_plan, tool_name, tool_input, slug=None):
    """The project-relative path of the selected plan's file when this
    Write/Edit/MultiEdit would weaken a `required` row of its `## Acceptance
    Values` section, else None. At a pre-build `slug` (Confirm Plan or
    earlier) every edit passes. Edits elsewhere in the plan pass; an edit
    whose result cannot be computed (a missing anchor) is the tool's own
    refusal, not judged here."""
    if tool_name not in ("Write", "Edit", "MultiEdit"):
        return None
    if slug in _ACCEPTANCE_PRE_BUILD_SLUGS:
        return None
    if not isinstance(selected_plan, str) or not selected_plan:
        return None
    file_path = tool_input.get("file_path")
    if not isinstance(file_path, str) or not file_path:
        return None
    if not os.path.isabs(file_path):
        file_path = os.path.join(project_dir, file_path)
    rel = os.path.relpath(os.path.normpath(file_path), os.path.normpath(project_dir))
    rel = rel.replace(os.sep, "/")
    if rel not in (
        f".codeyam/plans/completed/{selected_plan}.md",
        f".codeyam/plans/{selected_plan}.md",
    ):
        return None
    try:
        with open(os.path.join(project_dir, rel), encoding="utf-8") as f:
            current = f.read()
    except (OSError, UnicodeDecodeError):
        current = None
    after = edited_text(current, tool_name, tool_input)
    if after is None:
        return None
    before = acceptance_section(current) if current is not None else None
    after_section = acceptance_section(after)
    if acceptance_required_rows_preserved(before, after_section):
        return None
    approvals = acceptance_row_approvals(project_dir, selected_plan)
    return None if acceptance_required_rows_preserved(before, after_section, approvals) else rel


def editor_config_parse_refusal(rel, error, line_text, tool_name, harness=None):
    """The `(reason, next_action, evidence)` for an edit that would leave the
    editor config `rel` unparseable. Names the editor's own writers first,
    because a config value is what such an edit is almost always changing;
    `harness` picks the edit vocabulary (`edit_vocab`). Pure."""
    vocab = edit_vocab(harness)
    cli = cli_command()
    reason = (
        f"this {tool_name} would leave `{rel}` as text that is not valid JSON. "
        f"Every editor command and the PTY broker parse this file on start, so a "
        f"single dropped brace or comma stops the whole editor (the VM-3 "
        f"incident). The edit itself is fine; its result is what is refused."
    )
    next_action = (
        f"change the value through the editor's writers: `{cli} editor "
        f"config-override <path> <value>` (per-machine, writes "
        f"`editor.local.json`), `{cli} editor configure-test-runner '<json>'` "
        f"for a `testRunners` entry, or `{cli} editor project-info '<json>'` for "
        f"the project description. Otherwise re-issue {vocab['tool']} with the "
        f"braces, brackets and commas balanced; `git checkout -- {rel}` restores "
        f"the committed copy if it is already damaged."
    )
    evidence = (
        f"applying this {tool_name} to `{rel}` gives text json.loads rejects: "
        f"{describe_json_error(error)}"
    )
    if line_text:
        evidence = f"{evidence}; that line reads `{line_text[:160]}`"
    return reason, next_action, evidence


def unparseable_command_refusal(command):
    """The `(reason, next_action, evidence)` for a command this hook's
    tokenizer cannot split, which is therefore refused unverified.

    It claims only what the hook established: that tokenizing failed, on which
    stage, and why. It names no guard, because none was evaluated — the PCRE
    refusal used to fire here with `Evidence: a PCRE flag was found …` on
    commands containing no `grep`, and the agent spent its retries rewriting a
    flag that did not exist.

    It used to name a heredoc body as "the usual cause", and that was a false
    positive the hook knew about and refused anyway: an apostrophe in a
    `python3 - <<'EOF'` body (`12'6"`, `# the brief's names`) read as an
    unclosed quote. Those bodies no longer reach the tokenizer (see
    `elide_heredoc_bodies`), so what is left is a quote on the shell line
    itself — or in a body the shell DOES lex, a `bash <<EOF` one."""
    stage, error = command.strip(), "unknown tokenizer error"
    for segment in _split_commands(command):
        try:
            shlex.split(segment, posix=True)
        except ValueError as e:
            stage, error = segment.strip(), str(e)
            break
    return (
        "this command could not be tokenized, so the hook could not check it "
        "against its guards and refuses it rather than guess. This is not a "
        "finding of any rule — not `grep -P`, not a test run. A quote on the "
        "shell line is unbalanced (or one in a body a shell runs, such as "
        "`bash <<EOF`). A python or node heredoc body is never the cause: "
        "the hook skips those bodies, as the shell does.",
        "if this command changes a file, use the Edit tool instead — several "
        "Edit calls in ONE message run in parallel. Otherwise balance or escape "
        "the stray quote in the stage named below and re-run.",
        f"the tokenizer reported `{error}` on the shell stage: {stage}",
    )


def refuse_unparseable(project_dir, command, call):
    """Refuse `command` as undecidable and exit. Every guard whose detector
    returns None for an untokenizable command routes here, so they share one
    reason and one `unparseable-command` fingerprint instead of each claiming
    its own rule matched."""
    reason, next_action, evidence = unparseable_command_refusal(command)
    block(
        project_dir,
        "unparseable-command",
        reason,
        next_action,
        evidence=evidence,
        call=call,
    )


# ── preview-origin hand-write guard ────────────────────────────────────
#
# The subpath-hydration recovery is two coupled writes: `sameOriginSafe` in
# `.codeyam/stack.json` and a `previewOrigin` in the editor config. Scripting
# either by hand is the VM-7 incident — a python one-liner flipping
# `sameOriginSafe` — and doing one half alone leaves the preview flagged
# dedicated with no origin to move to. `.json` is deliberately outside
# `SOURCE_SUFFIXES`, so the scripted-rewrite guard never saw it; this guard is
# narrow on purpose (those keys, in those files) and names the verb that
# performs both writes, since before it existed the refusal had nothing to offer.
_PREVIEW_ORIGIN_KEYS = re.compile(r"sameOriginSafe|previewOrigin")
_PREVIEW_ORIGIN_FILES = (
    ".codeyam/stack.json",
    ".codeyam/editor.json",
    ".codeyam/editor.local.json",
)


def preview_origin_hand_write_target(command):
    """The preview-origin config file `command` scripts a write of the preview
    origin keys into, or None. Both halves are required: a write construct
    landing on one of `_PREVIEW_ORIGIN_FILES`, and a mention of one of the
    keys. Reading those files, or writing another key into them, is untouched."""
    if not _PREVIEW_ORIGIN_KEYS.search(command):
        return None
    explicit, opaque, _append_only = write_targets(command)
    if not explicit and not opaque:
        return None
    candidates = _path_tokens(command) if opaque else explicit
    return next((p for p in candidates if p.endswith(_PREVIEW_ORIGIN_FILES)), None)


# ── quality-setting approval forgery guard ─────────────────────────────
#
# A `locked` quality setting (a coverage floor, a size cap) is loosened only
# with the user's approval, and the question hook is the ONLY writer of one: it
# hands a human-answered question to `quality-setting-approval --record-answer`.
# That verb is hidden, not unreachable, and the log it appends to is a plain
# file — so an agent that called the verb with a hand-written payload, or
# appended to the log, would mint the approval the lock exists to require.
_QUALITY_APPROVAL_VERB = re.compile(r"\beditor\s+quality-setting-approval\b")
_QUALITY_APPROVALS_LOG = ".codeyam/logs/quality-setting-approvals.jsonl"


def _approval_forgery(command, verb, log):
    """What in `command` would record an approval without a human answer —
    `"verb"` for a direct call of the recorder `verb` matches, the log path
    for a write into `log` — or None. Reading the log is fine."""
    if verb.search(elide_heredoc_bodies(command, keep_programs=False)):
        return "verb"
    explicit, opaque, _append_only = write_targets(command)
    candidates = _path_tokens(command) if opaque else explicit
    return next((p for p in candidates if p.endswith(log)), None)


def quality_approval_forgery(command):
    """`_approval_forgery` for the quality-setting approval recorder and log."""
    return _approval_forgery(command, _QUALITY_APPROVAL_VERB, _QUALITY_APPROVALS_LOG)


def acceptance_approval_forgery(command):
    """`_approval_forgery` for the acceptance-row approval recorder and log:
    an approval there unlocks an edit to a `required` plan value, so one the
    agent wrote itself would be the drift the table guard exists to stop."""
    return _approval_forgery(command, _ACCEPTANCE_APPROVAL_VERB, _ACCEPTANCE_APPROVALS_LOG)


def forged_approval(tool_name, tool_input, command_forgery, log):
    """What this tool call would forge into approvals `log`: for Bash,
    `command_forgery(command)`'s answer; for a file-writing tool aimed at the
    log, the log path; otherwise None. One resolver for every approval log so
    each forgery guard judges the same tools the same way."""
    if tool_name == "Bash":
        return command_forgery(tool_input.get("command", ""))
    if tool_name in ("Write", "Edit", "MultiEdit"):
        target = str(tool_input.get("file_path", "") or "")
        if target.endswith(log):
            return log
    return None


def acceptance_approval_forgery_refusal(shape):
    """The `(reason, next_action)` pair for a refused acceptance-row approval
    forgery."""
    what = (
        "calls the acceptance-row approval recorder directly"
        if shape == "verb"
        else f"writes into `{shape}`"
    )
    return (
        f"this command {what}. A change to a `required` acceptance value is "
        f"approved only by the user's own answer to the question "
        f"`acceptance-row-question` prints; one written any other way is not an "
        f"approval.",
        f"run `{cli_command()} editor acceptance-row-question --test <row> "
        f"--measured <value>` and ask the question it prints exactly as printed — "
        f"the user's answer is recorded automatically.",
    )


def quality_approval_forgery_refusal(shape):
    """The `(reason, next_action)` pair for a refused approval forgery."""
    what = (
        "calls the quality-setting approval recorder directly"
        if shape == "verb"
        else f"writes into `{shape}`"
    )
    return (
        f"this command {what}. An approval to loosen a locked quality setting "
        f"is recorded only from the user's own answer to the approval question; "
        f"one written any other way is not an approval.",
        "restore the setting's value and re-stage it, or ask the user the exact "
        "question the refused commit printed (options \"Allow this change\" / "
        "\"Keep the current value\") — their answer is recorded automatically.",
    )


def preview_origin_hand_write_refusal(path):
    """The `(reason, next_action)` pair for a refused preview-origin hand write."""
    return (
        f"this command scripts a write of the preview origin into `{path}`. "
        f"Serving the Live Preview from its own origin is two coupled writes "
        f"(`preview.sameOriginSafe` in `.codeyam/stack.json` and a "
        f"`previewOrigin` in the editor config); either one alone leaves the "
        f"preview half-switched, with nowhere to move to.",
        f"run `{cli_command()} editor preview-origin-mode dedicated --origin "
        f"<ABSOLUTE-ORIGIN>` — it performs both writes, or neither. "
        f"`{cli_command()} editor preview-origin-mode same-origin` undoes it.",
    )


# --- Recursive-delete guard ------------------------------------------------
#
# A recursive delete is the most destructive thing an agent can do to a working
# tree and the one whose damage is invisible until something else surfaces it.
# `rm -rf crates/codeyam-editor/.codeyam` was issued in the belief that it was
# stray generated output; it was 12 git-TRACKED fixture files, and nothing said
# so until a later `git status`.
#
# The mistake was reasonable. `.codeyam/` at the repo root IS internal cache
# state (it is in `ALWAYS_EXCLUDED_DIRS`), and the same directory name one level
# down inside a crate is a tracked test fixture. That ambiguity is not going
# away — which is exactly why the guard keys on git-tracked-ness rather than on
# a denylist of directories that "look like cache". A denylist is the reasoning
# that caused the loss. Whether git tracks a file is the fact that actually
# matters, it is cheap to ask, and it generalizes to every fixture directory in
# every client project.
#
# There is deliberately no bypass flag. A rule an agent can wave away under time
# pressure is not a guard, and a genuinely intended deletion of tracked files
# already has a reversible, reviewable spelling: `git rm`.
#
# Scope is recursive deletes only. A single `rm <file>` names exactly what it
# removes and is visible in the transcript; `-r` against a directory is the
# shape whose blast radius the author cannot see.

_RM_LONG_RECURSIVE = "--recursive"

# The shortest unambiguous abbreviation GNU `rm` accepts for `--recursive`.
# `--recursive` is the only long option of `rm` beginning with `r`, so getopt
# resolves `--r` to it.
_RM_LONG_RECURSIVE_MIN = len("--r")

# Textual last resort when a segment cannot be tokenized. Matches `rm` only in
# command position (start of segment, or after a separator) so a mention inside
# an unterminated string is not one.
_RM_TEXTUAL = re.compile(r"(?:^|[\s;|&(])(?:[^\s;|&]*/)?rm(?=\s)")
_RM_TEXTUAL_RECURSIVE = re.compile(r"(?:^|\s)-(?:-r|[A-Za-z]*[rR])")


def is_recursive_rm_flag(token):
    """True when `token` is `rm`'s recursive flag in any spelling it accepts:
    `-r`, `-R`, a short cluster containing either (`-rf`, `-fr`, `-Rf`), or
    `--recursive` and its unambiguous abbreviations.

    Clustering needs no value-flag stop list the way grep's `-P` does: none of
    `rm`'s short options takes a value, so every letter in a cluster is a flag
    and `r` anywhere in one means recursive."""
    if token.startswith("--"):
        return (
            len(token) >= _RM_LONG_RECURSIVE_MIN
            and _RM_LONG_RECURSIVE.startswith(token)
        )
    if not token.startswith("-") or token == "-":
        return False
    return any(ch in "rR" for ch in token[1:])


def recursive_rm_operands(tokens):
    """The paths a recursive `rm` in one already-split command would delete, or
    `[]` when this command is not a recursive `rm`.

    `_in_command_position` is what keeps `grep -rn "rm -rf" .claude/` and
    `git commit -m "drop rm -rf from the script"` from reading as deletions —
    in both, `rm` is an argument, and in the second it is not even a token of
    its own. Everything after a `--` terminator is an operand, including a path
    that begins with a dash."""
    for index, tok in enumerate(tokens):
        if _program_name(tok) != "rm":
            continue
        if not _in_command_position(tokens, index):
            continue
        recursive = False
        operands = []
        end_of_flags = False
        for arg in tokens[index + 1:]:
            if end_of_flags:
                operands.append(arg)
            elif arg == "--":
                end_of_flags = True
            elif arg.startswith("-") and arg != "-":
                recursive = recursive or is_recursive_rm_flag(arg)
            else:
                operands.append(arg)
        if recursive and operands:
            return operands
    return []


def tracked_file_count(path, project_dir):
    """How many git-tracked files live AT or UNDER `path`.

    Deliberately not `tracked_source_paths`: that filters to source suffixes,
    and the files actually lost here were `.json` fixtures. A delete does not
    care what a reviewer reads as a diff — every tracked file it removes counts.

    Asked as TWO pathspecs, which is not redundancy. Git's directory-prefix
    rule — the thing that makes the bare path `fixtures/.codeyam` match every
    file beneath it — applies only to a LITERAL pathspec. The moment the
    operand carries a glob the pattern is fnmatched instead, and
    `crates/*/.codeyam` matches no file at all, because the real entries carry
    a `/editor.json` tail the pattern does not cover. That is exactly the shape
    that would wipe the fixture out of every crate at once, so it cannot be the
    one shape that slips through. Appending `/*` gives the glob case a pattern
    that does match, and costs the literal case nothing (`ls-files` reports
    each index entry once however many pathspecs select it).

    Returns 0 when the path escapes the repo, is not pathspec-safe, or git
    cannot answer. Those are all "this guard has nothing to say", not "this is
    safe": a path outside the repo is not git's to protect, and a guard that
    blocked on an unanswerable question would refuse ordinary `rm -rf /tmp/…`
    and `rm -rf node_modules` on every project where git happens to be
    unavailable.

    Two shapes are statically undecidable and therefore NOT covered, by
    construction rather than by oversight: an unexpanded variable
    (`rm -rf "$BUILD_DIR"`) and a `find … -exec rm -rf {} +` placeholder. In
    both the operand names no path until the shell or `find` produces one, and
    refusing on unknowability would refuse the legitimate majority of both
    shapes. This is the same best-effort boundary `_has_inplace_editor` and
    `_uses_pcre_grep` draw."""
    rel = _repo_relative(path, project_dir)
    if rel is None or not _PATHSPEC_SAFE.match(rel):
        return 0
    try:
        result = subprocess.run(
            ["git", "ls-files", "-z", "--", rel, f"{rel.rstrip('/')}/*"],
            cwd=project_dir,
            capture_output=True,
            text=True,
            timeout=5,
        )
    except Exception:
        return 0
    if result.returncode != 0:
        return 0
    return len([p for p in result.stdout.split("\0") if p])


def tracked_recursive_rm(command, project_dir):
    """`(path, tracked_count)` for the first recursive-`rm` target in `command`
    that git tracks, else None. `tracked_count` is None when the segment could
    not be tokenized.

    Scoped per split command, so a delete buried in an `&&` chain is seen on its
    own, and re-entered for a `bash -c` payload — the two shapes that would
    otherwise hide the operand inside a single opaque token.

    Fails closed on a malformed quote, but only for a segment that textually
    looks like a recursive `rm`. The blanket fail-closed its sibling predicates
    use (`_has_inplace_editor` returns True for any untokenizable command) would
    refuse every mistyped quote in every session; narrowing it to the shape this
    guard is about keeps the evasion path shut without that cost."""
    for segment in _split_commands(command):
        try:
            tokens = shlex.split(segment, posix=True)
        except ValueError:
            if _RM_TEXTUAL.search(segment) and _RM_TEXTUAL_RECURSIVE.search(segment):
                return (segment.strip(), None)
            continue
        for operand in recursive_rm_operands(tokens):
            count = tracked_file_count(operand, project_dir)
            if count:
                return (operand, count)
        payload = _shell_c_payload(tokens)
        if payload is not None:
            nested = tracked_recursive_rm(payload, project_dir)
            if nested:
                return nested
    return None


def recursive_rm_refusal(path, tracked_count):
    """The `(reason, next_action)` pair for a refused recursive delete.

    Names the path, the count, and `git rm -r` — the count is what turns "this
    looked like build output" into a fact the author can check, and `git rm` is
    the same deletion in a form that is staged, reviewable, and undoable."""
    if tracked_count is None:
        return (
            f"this command could not be parsed, and it looks like a recursive "
            f"`rm`: `{path}`. The hook cannot tell whether it would delete "
            f"git-tracked files, and a recursive delete is not recoverable from "
            f"the transcript.",
            "fix the quoting and re-run, so the target can be checked against "
            "git. If the delete is genuinely aimed at tracked files, run "
            "`git rm -r <path>` instead.",
        )
    return (
        f"this command recursively deletes `{path}`, which holds "
        f"{tracked_count} git-tracked file(s). Tracked files are not build "
        f"output — a directory that looks like cache can be a committed test "
        f"fixture (`crates/*/.codeyam/` is exactly that, while `.codeyam/` at "
        f"the repo root is real internal state). Nothing surfaces the loss "
        f"until a later `git status`.",
        f"if you mean to delete it, run `git rm -r {path}` — the same removal, "
        f"staged and reversible (`git restore --staged {path}` then "
        f"`git checkout -- {path}`) and visible in review. If you meant to clear "
        f"generated output, name the untracked path directly; untracked paths "
        f"(`target/`, `node_modules/`, scratch dirs) are not guarded.",
    )


def read_event():
    """The PreToolUse event from stdin, or None when it is absent or
    unparseable — in which case the hook allows rather than blocks."""
    try:
        raw = sys.stdin.read()
        if not raw.strip():
            return None
        return json.loads(raw)
    except Exception:
        return None


# Internal `.codeyam/` state stores that have a purpose-built inspector,
# mapped to the command that answers questions about them. Ordered
# most-specific-path first so `.codeyam/test-cache/blobs/…` matches the
# cache inspector rather than a broader prefix.
#
# These are stores whose on-disk shape is INTERNAL and undocumented at the
# read site: a hand-rolled walk has to guess whether a field is a string
# or a list, and the observed failures were exactly that guess going wrong
# (`'list' object has no attribute 'split'`, `JSONDecodeError` on a
# blob file that had been externalized). The inspectors interpret the
# store instead, so the question is answerable without knowing the schema.
_INSPECTOR_BY_STORE = [
    (".codeyam/logs/audit-history.jsonl", "audit-history"),
    (".codeyam/audit-baseline.json", "audit --only <INVARIANT_ID> --format json"),
    (".codeyam/state/finalize-debt.json", "finalize-debt show"),
    (".codeyam/state/last-advance.txt", "step-handoff --section <NAME> (bare to list sections)"),
    (".codeyam/dependency-graph.json", "deps-imports <FILE> / deps-imported-by <FILE>"),
    (".codeyam/dependency-graph/", "deps-imports <FILE> / deps-imported-by <FILE>"),
    (".codeyam/test-registry.json", "registry-query"),
    (".codeyam/per-test-evidence.json", "evidence-query"),
    (".codeyam/project-deliverables.json", "deliverables (--this-cycle / --open)"),
    (".codeyam/editor.local.json", "config-show --source"),
    (".codeyam/scenarios/coverage-plan", "scenario-coverage-plan show"),
    (".codeyam/scenarios/_shared", "shared-data list"),
    (".codeyam/editor-step.json", "step"),
    (".codeyam/glossary.json", "glossary-find <NAME> / glossary-list"),
    (".codeyam/editor.json", "config-query (--runners / --static-checks) / config-show"),
    (".codeyam/stack.json", "project-info"),
    (".codeyam/starter", "starter-context"),
    (".codeyam/design/starter-seeded.json", "starter-context"),
    (
        ".codeyam/scenarios",
        "scenarios (--props-match <pointer>=<json>) / scenario-explain <slug> (--props / --mocks) "
        "(edit mocks: add-mock / remove-mock)",
    ),
    (".codeyam/test-cache", "test-cache-query"),
    (".codeyam/journal", "journal-find <QUERY>"),
    (".codeyam/plans", "plans / plan-show"),
]

# A path under `.codeyam/` naming something more specific than the
# directory itself. Used only for the no-inspector case, so `ls .codeyam/`
# — an ordinary first look around — stays quiet while a probe of a
# particular state file is answered.
_CODEYAM_STATE_PATH = re.compile(r"\.codeyam/[A-Za-z0-9_.][A-Za-z0-9_./+-]*")

# Read-shaped commands, matched in COMMAND POSITION — at the start of the
# string or just after a shell separator, allowing leading `VAR=value`
# assignments and transparent prefixes. Position is what distinguishes a
# probe from an incidental mention: `git ls-files .codeyam/glossary.json`
# and `git add .codeyam/test-registry.json` both name a store without
# reading it the way this nudge is about, and neither matches here.
#
# The verb set is the python forms the nudge has always covered plus the
# shell reads agents actually reach for. The rationale in
# `inspector_nudge`'s docstring was never python-specific: `ls` on a
# guessed path re-derives a store's layout exactly the way a python walk
# re-derives its schema, and fails the same way.
#
# `sed` and `awk` are here because their absence made the one idiom that
# actually dropped instructions — `sed -n '160,260p'` on the saved step
# hand-off — invisible to this nudge entirely. A windowed `sed` on a guessed
# anchor re-derives a store's layout the same way; widening the verb set
# widens the nudge for every `.codeyam/` store, which is the intended
# direction (a broader net argues for keeping the instrument soft, not for
# narrowing the net).
_READ_VERB = re.compile(
    r"""(?:\A|[\n;|&`(]|\$\()\s*
        (?:[A-Za-z_][A-Za-z_0-9]*=\S*\s+)*
        (?:(?:sudo|command|time|xargs)\s+)*
        (?:python3?|ls|cat|head|tail|wc|jq|grep|find|sed|awk)\b
    """,
    re.VERBOSE,
)

# A `codeyam-editor editor …` invocation, under either the canonical name
# or the local-dev branding.
_INSPECTOR_INVOCATION = re.compile(r"\bcodeyam-editor(?:-dev)?\s+editor\b")


def is_read_shaped_command(command):
    """True when `command` READS something in command position — a python
    invocation or a shell read verb.

    Pure and side-effect free so the predicate can be tested directly,
    separately from the store mapping it gates."""
    return bool(_READ_VERB.search(command))


def is_inspector_invocation(command):
    """True when `command` runs a `codeyam-editor editor …` subcommand.

    An inspector necessarily names the store it inspects, so nudging one
    would point the agent at the command it is already running."""
    if _INSPECTOR_INVOCATION.search(command):
        return True
    return f"{cli_command()} editor " in command


def matching_inspector(command):
    """The `(store, inspector)` pair `command` touches, or None.

    Separated from the message that reports it so the
    longest-path-first ordering of `_INSPECTOR_BY_STORE` — which is what
    keeps `.codeyam/scenarios/_shared/…` from resolving to the broader
    scenarios entry — is assertable without going through message text."""
    for store, inspector in _INSPECTOR_BY_STORE:
        if store in command:
            return (store, inspector)
    return None


def probed_state_path(command):
    """The `.codeyam/` state path `command` names, or None.

    A bare `.codeyam/` is deliberately not a match: listing the
    directory is an ordinary first look around, not a probe of a
    particular store, and nudging it would be noise."""
    match = _CODEYAM_STATE_PATH.search(command)
    return match.group(0) if match else None


def inspector_nudge(command):
    """Return a pointer to the matching inspector when `command` reads a
    `.codeyam/` state store, else None. When the probed store has no
    inspector, say so rather than staying silent — the absence is a fact
    worth reporting, since silence reads as "no such command found".

    Pure and side-effect free so the mapping can be tested directly.

    This is a NUDGE, never a block. Reading internal state by hand is
    wasteful, not incorrect — the reader re-derives a shape that a
    command already knows, and gets it wrong often enough to cost a turn
    plus a re-read. That asymmetry is what makes a pointer the right
    instrument and a refusal the wrong one: a block would strand an agent
    whose question genuinely has no inspector. It matters more under the
    wider trigger, not less — a broader net means more false positives,
    which is an argument for keeping the instrument soft."""
    # Heredoc bodies are elided for the same reason the gates elide them: a
    # commit message that MENTIONS `.codeyam/glossary.json` is prose, and
    # nudging it would point at an inspector for a store nothing is reading.
    command = elide_heredoc_bodies(command)
    if is_inspector_invocation(command):
        return None
    if not is_read_shaped_command(command):
        return None
    matched = matching_inspector(command)
    if matched:
        store, inspector = matched
        return (
            f"NOTE: this reads {store} — an internal codeyam state store. "
            f"`{cli_command()} editor {inspector}` answers questions about it directly, "
            f"and interprets the store rather than dumping it, so the field shapes are "
            f"named instead of guessed. Not blocking; your command still runs."
        )
    probed = probed_state_path(command)
    if probed:
        return (
            f"NOTE: this reads {probed} — internal codeyam state with no "
            f"read-only inspector. No `{cli_command()} editor` verb interprets it, so "
            f"reading the file is the only option here; the absence is real, not "
            f"something you missed. Not blocking; your command still runs."
        )
    return None


# ── build-output deletion nudge ────────────────────────────────────────
#
# On VM 15 every cleanup across 14 transcripts was a hand-run
# `rm -rf <target>/debug/examples` or `cargo clean -p …`; not one ran
# `editor disk --reclaim`, which is lock-aware and names where the space went.
# A NOTICE, never a refusal: deleting build output is wasteful, not wrong, and
# a block would strand an agent on a host with no guard at all.
#
# Stack assumption: keys on cargo's own `CACHEDIR.TAG` marker and the `cargo
# clean` verb, so it is inert on every other stack.

_RECURSIVE_RM_FLAG = re.compile(r"^-[a-zA-Z]*[rR][a-zA-Z]*$")
_GLOB_CHARS = re.compile(r"[*?\[]")


def _inside_cargo_target(path, cwd):
    """True when `path` (or, for a glob, its literal prefix) lies inside a
    cargo target root: some ancestor carries a `CACHEDIR.TAG` naming cargo."""
    literal = _GLOB_CHARS.split(path, 1)[0] or "."
    current = os.path.abspath(os.path.join(cwd, os.path.expanduser(literal)))
    while True:
        tag = os.path.join(current, "CACHEDIR.TAG")
        try:
            with open(tag, encoding="utf-8", errors="replace") as handle:
                if "cargo" in handle.read(4096):
                    return True
        except OSError:
            pass
        parent = os.path.dirname(current)
        if parent == current:
            return False
        current = parent


def _is_cargo_clean(program, args):
    """True for `cargo clean …` (any subcommand flags after it)."""
    return program == "cargo" and args[:1] == ["clean"]


def _recursive_rm_paths(args):
    """The path operands of an `rm` whose flags make it recursive, or [] when
    it is not recursive (a plain `rm` cannot take a directory tree)."""
    recursive = any(_RECURSIVE_RM_FLAG.match(a) or a == "--recursive" for a in args)
    if not recursive:
        return []
    return [a for a in args if not a.startswith("-")]


def _deletes_build_output(tokens, cwd):
    """True when one command's tokens run `rm -r` on a path inside a cargo
    target root, or `cargo clean`, in command position."""
    for index, tok in enumerate(tokens):
        if not _in_command_position(tokens, index):
            continue
        program = tok.rsplit("/", 1)[-1]
        args = tokens[index + 1:]
        if _is_cargo_clean(program, args):
            return True
        if program == "rm" and any(
            _inside_cargo_target(p, cwd) for p in _recursive_rm_paths(args)
        ):
            return True
    return False


def _build_output_deletion_notice(cli):
    """The notice text, naming the lock-aware command that replaces the
    hand-run deletion."""
    return (
        "NOTE: this deletes cargo build output by hand. "
        f"`{cli} editor disk` shows where the space went, and "
        f"`{cli} editor disk --reclaim` frees it safely while builds run "
        "(idle linked binaries, dead deps and incremental state, scratch "
        "targets); `--aggressive` also wipes debug/ and, with `--wait-idle`, "
        "waits for an in-flight build instead of refusing. Not blocking; "
        "your command still runs."
    )


def build_output_deletion_nudge(command, cwd):
    """The notice for a command that deletes cargo build output by hand, or
    None. Heredoc bodies and quoted text are data, so a commit message or a
    grep that mentions `rm -rf` stays silent."""
    command = elide_heredoc_bodies(command)
    for segment in _split_commands(command):
        try:
            tokens = shlex.split(segment, posix=True)
        except ValueError:
            continue
        if _deletes_build_output(tokens, cwd):
            return _build_output_deletion_notice(cli_command())
    return None


# ── windowed hand-off read guard ───────────────────────────────────────
#
# The saved step hand-off is an INSTRUCTION file, and a window of one is the
# single read shape with no trustworthy interpretation: the lines that come
# back are accurate, and nothing in them says a section body was cut.
#
# Observed: an agent read its step-3 hand-off with
# `sed -n '160,260p' .codeyam/state/last-advance.txt`. The window ended
# exactly on a `━━━ ASK WHETHER TO KEEP ASKING ━━━` banner, so it got the
# heading and none of the body, never asked the question that section told it
# to ask, and had no signal anything was missing — the read exited 0 with text
# that looked complete BECAUSE it ended on a heading. The user caught it turns
# later.
#
# BLOCK, not notice — the opposite call from `inspector_nudge` above, and the
# asymmetry is what decides it. Hand-parsing a JSON store is wasteful but
# recoverable inside the same turn; a half-read instruction file costs
# SILENTLY UNEXECUTED INSTRUCTIONS discovered turns later. This is the hook's
# own criterion for its blocking half: the cases where there is no reading
# under which the result is trustworthy. And a block strands nobody, which is
# the condition `inspector_nudge` reasons from in the other direction —
# `cat` and `step-handoff --section` are always-available COMPLETE
# alternatives, so there is no legitimate question this refusal leaves
# unanswerable.
#
# `grep` and a whole-file `cat` stay allowed on purpose: locating a section is
# not reading a window of one, and `cat` is the recovery the pointer line has
# always named.
_HANDOFF_STORE = ".codeyam/state/last-advance.txt"

# The hand-off text lives in FIVE places, byte-identical, and this guard used to
# reach one of them. The other four are what an agent actually reaches for once
# the `cat` is truncated, so a guard on the canonical path alone was a fence
# across the least-used door:
#
#   1. `.codeyam/state/last-advance.txt`      — the canonical store.
#   2. `.codeyam/state/last-step-show.txt`    — the read-only `--show` render.
#   3. `.codeyam/state/command-output/runs/advance-<runId>.txt`
#                                             — the run-keyed transcript,
#                                               CONTENT-GATED (see below).
#   4. the harness's persisted tool result    — an OPAQUE filename, so it is
#                                               matched by CONTENT, below.
#   5. the harness's task output for a
#      BACKGROUNDED command                   — likewise matched by CONTENT.
#
# Observed on the mirrors specifically: `sed -n '1,200p' …/tool-results/<id>.txt
# | sed -n '40,200p'` at three separate steps of one session, and an
# `awk '/━━━ ASK WHETHER TO KEEP ASKING ━━━/,…'` over the run-keyed transcript
# in another. Identical hazard, unguarded.
#
# Door 5 is the MOST travelled of the five, not a corner case: `advance` is in
# `_GATING_SUBCOMMANDS`, so every advance is auto-backgrounded and its hand-off
# lands in the task output, which the agent then retrieves with `wait-for`. One
# session windowed exactly that FOURTEEN times, once per step, with
# `wait-for … | sed -n '/BEGIN STEP/,$p' | head -12` — a window that starts AT
# the banner, so the checklist the trailer says is "printed above this trailer"
# is discarded wholesale, and then ends on another banner, handing back a
# heading with no body. It reads as complete and is not.
#
# Widening this is only safe BECAUSE the delivery side landed with it: blocking
# the mirrors while `cat` still truncated would have left no way to read a
# hand-off at all. That is why the plan made them one change.
_HANDOFF_PATH_MIRRORS = (
    _HANDOFF_STORE,
    ".codeyam/state/last-step-show.txt",
)

# The run-keyed transcript. A regex because the run id varies per invocation.
#
# Its path names a CANDIDATE, not a hand-off: an `advance` that hung or died
# leaves a transcript holding only a heartbeat and a warning or two. Windowing
# that is ordinary diagnosis, and refusing it sent agents on two VMs to a
# `step-handoff --section` that had nothing to give. So a READABLE transcript
# that provably carries no hand-off marker is exempt (`_transcript_holds_handoff`),
# while an unreadable one stays refused — unlike the opaque harness files below,
# this path is codeyam's own, so its mere presence is real evidence.
_HANDOFF_RUN_TRANSCRIPT = re.compile(
    r"\.codeyam/state/command-output/runs/advance-[0-9a-fA-F-]+\.txt"
)

# A harness-persisted tool result. The filename carries no hint of what is in
# it, so the path shape only makes a file a CANDIDATE — whether it holds a
# hand-off is decided by reading it.
_HANDOFF_TOOL_RESULT = re.compile(r"[^\s'\"]*/tool-results/[^\s'\"]+\.txt")

# A harness task output for a backgrounded command. Same deal as the tool
# result above: the id is opaque, so the path shape only makes a file a
# CANDIDATE and the content sniff decides. This is where every backgrounded
# `advance` puts its hand-off.
#
# Deliberately NOT anchored on the `/tmp/claude-<uid>/<project>/<session>/`
# prefix, for the same reason spelled out for `_HARNESS_TOOL_RESULT_TRANSCRIPT`
# below: that prefix is not stable — `/tmp/claude-0/-workspace/…` in a fleet
# container, `/tmp/claude-501/-Users-…/…` on a laptop. The `/tasks/` segment is
# the part that does not move. Requiring the literal leading slash keeps
# `my-tasks/x.output` out.
_HANDOFF_TASK_OUTPUT = re.compile(r"[^\s'\"]*/tasks/[^/\s'\"]+\.output\b")

# The two shapes above are the CONTENT-SNIFFED ones: both are named by an
# opaque harness id, so neither can be decided from the path alone. Grouped so
# the sweep below states that strategy once — a sixth door of this kind is one
# entry here, not another copy of the same three lines.
_HANDOFF_CONTENT_SNIFFED = (_HANDOFF_TOOL_RESULT, _HANDOFF_TASK_OUTPUT)

# What identifies a persisted tool result as holding a hand-off: the pointer
# token `advance` prints, or the banner shape every step body is fenced with.
# `step-handoff --section` answers carry neither banner (theirs are
# `━━━ <NAME> ━━━`), so that command prints the pointer token as its first
# stdout line — one marker here, not a second grammar to learn.
# Read from a bounded prefix — enough to see a hand-off's opening banner, small
# enough that a PreToolUse hook never stalls on a large file.
_HANDOFF_CONTENT_MARKERS = ("CODEYAM_FULL_HANDOFF", "━━━ BEGIN STEP ")
_HANDOFF_SNIFF_BYTES = 8192

# The sniff of an opaque file needs each marker at the START of a line. A real
# hand-off prints both at column 0. A tool result that only QUOTES one, inside
# JSON (`"…\n━━━ BEGIN STEP 4…"`) or behind a `grep -n` prefix (`12:━━━ BEGIN
# STEP 4`), is a diagnosis of a hand-off, not a hand-off, and refusing it
# stranded agents reading their own transcripts.
_HANDOFF_LINE_START_MARKER = re.compile(
    r"(?m)^(?:" + "|".join(re.escape(m) for m in _HANDOFF_CONTENT_MARKERS) + r")"
)


def _handoff_paths_in(text):
    """Every hand-off-carrying path `text` names, opaque tool results included.

    Returns the literal substrings found, so callers can test stage membership
    the same way the single-path version did."""
    found = [store for store in _HANDOFF_PATH_MIRRORS if store in text]
    found.extend(
        match.group(0)
        for match in _HANDOFF_RUN_TRANSCRIPT.finditer(text)
        if _transcript_holds_handoff(_run_transcript_path(text, match))
    )
    # Content-gated, and for the task output the reason is sharper than for the
    # tool result: a task output is only a hand-off SOMETIMES. Most backgrounded
    # commands are test runs, commits, rebuilds — outputs an agent has every
    # right to window. Measured across eight sessions: 49 windowed `wait-for`
    # reads, of which 14 carried a hand-off. Refusing the other 35 would strand
    # agents for no benefit, which is what the sniff's fail-open exists to avoid.
    for pattern in _HANDOFF_CONTENT_SNIFFED:
        found.extend(
            match.group(0)
            for match in pattern.finditer(text)
            if _file_holds_handoff(match.group(0))
        )
    return found


def _file_holds_handoff(path):
    """True when `path` is readable and its opening bytes carry a hand-off.

    Content-sniffed rather than name-matched because the harness names these
    files by an opaque id. Fails OPEN — an unreadable or missing path is not a
    hand-off — because this guard's job is to refuse a read of a KNOWN
    instruction file, and refusing an unrelated tool result the agent has every
    right to window would strand it for no benefit.

    A marker counts only at the start of a line (`_HANDOFF_LINE_START_MARKER`),
    so a result that merely quotes advance output is not classified as one."""
    try:
        with open(path, "rb") as handle:
            head = handle.read(_HANDOFF_SNIFF_BYTES).decode("utf-8", "replace")
    except OSError:
        return False
    return bool(_HANDOFF_LINE_START_MARKER.search(head))


def _run_transcript_path(text, match):
    """The filesystem path a `_HANDOFF_RUN_TRANSCRIPT` match names, resolved
    against the project when it is relative.

    The regex matches from `.codeyam/` on, so an absolute spelling
    (`/workspace/.codeyam/…`) is recovered by extending the match backwards to
    the start of its token."""
    start = match.start()
    while start > 0 and text[start - 1] not in " \t\n'\"=<>;|&()`":
        start -= 1
    path = text[start:match.end()]
    if os.path.isabs(path):
        return path
    return os.path.join(os.environ.get("CLAUDE_PROJECT_DIR", os.getcwd()), path)


def _transcript_holds_handoff(path):
    """True unless `path` is a readable run transcript carrying no hand-off.

    Fails CLOSED, the inverse of `_file_holds_handoff`: an unreadable or
    missing transcript is treated as a hand-off. The WHOLE file is scanned, not
    a prefix — a finished `advance` prints its gate preamble before the first
    banner — in bounded chunks with a marker-sized overlap, so a large
    transcript cannot stall the hook and a marker split across two chunks is
    still seen."""
    overlap = max(len(marker.encode("utf-8")) for marker in _HANDOFF_CONTENT_MARKERS)
    markers = [marker.encode("utf-8") for marker in _HANDOFF_CONTENT_MARKERS]
    try:
        with open(path, "rb") as handle:
            tail = b""
            while True:
                chunk = handle.read(_HANDOFF_SNIFF_BYTES)
                if not chunk:
                    return False
                window = tail + chunk
                if any(marker in window for marker in markers):
                    return True
                tail = window[-overlap:]
    except OSError:
        return True

# The command-position anchor is `_READ_VERB`'s, for the same reason: position
# is what separates a read from an incidental mention, so the path quoted in a
# commit message or handed to `git add` is not a hit.
_HANDOFF_VERB_ANCHOR = r"""(?:\A|[\n;|&`(]|\$\()\s*
        (?:[A-Za-z_][A-Za-z_0-9]*=\S*\s+)*
        (?:(?:sudo|command|time|xargs)\s+)*
    """

# `head`/`tail` truncate with or WITHOUT an explicit `-n`: a bare
# `head FILE` is already a ten-line window, which is why no flag is required.
_HANDOFF_HEAD_TAIL = re.compile(_HANDOFF_VERB_ANCHOR + r"(head|tail)\b", re.VERBOSE)
_HANDOFF_SED = re.compile(_HANDOFF_VERB_ANCHOR + r"(sed)\b", re.VERBOSE)
_HANDOFF_AWK = re.compile(_HANDOFF_VERB_ANCHOR + r"(awk)\b", re.VERBOSE)

# A `sed` address that truncates by LINE NUMBER: `160,260p`, `1,+20p`,
# `160,$p`, `40p`, `260q`, `1,100d`. A `sed` carrying no such address is not
# windowing by line and is left alone — a substitution whose replacement
# happens to contain a digit does not reach `[pqd]`.
_SED_LINE_WINDOW = re.compile(r"\d+\s*(?:,\s*(?:\d+|\+\d+|\$))?\s*[pqd]\b")

# A `sed` address that truncates by PATTERN RANGE: `/BEGIN STEP/,$p`,
# `/^# Backend Flow/,/━━━ TASK ━━━/p`. Anchoring on a banner is the most
# natural way to carve one section out of a hand-off, and it is the shape the
# refusal describes — a range that ENDS on a banner hands back a heading with
# no body. A single `/PATTERN/p` with no range is a filter, not a window.
# Applied to LIVE output only (`_live_handoff_idiom`).
_SED_PATTERN_WINDOW = re.compile(r"/[^/]+/\s*,\s*(?:/[^/]+/|\d+|\+\d+|\$)\s*[pqd]")

# `awk` truncates when it guards on the record number.
_AWK_NR = re.compile(r"\bNR\b")

# The `sed` pattern range above, spelled in awk:
# `awk '/━━━ ASK WHETHER TO KEEP ASKING ━━━/,/━━━/'`. Live output only.
_AWK_PATTERN_RANGE = re.compile(r"/[^/]+/\s*,\s*/[^/]+/")

# A stage that REDUCES the store to a match list rather than emitting a
# contiguous body. Truncating a match list is not reading a window of one
# section, which is why the glossary names grep and wc as non-matches.
_HANDOFF_REDUCER = re.compile(
    _HANDOFF_VERB_ANCHOR + r"(grep|egrep|fgrep|rg|wc)\b", re.VERBOSE
)


def _handoff_idiom(stage):
    """The truncating idiom `stage` runs, or None.

    Stage-scoped on purpose: whether that truncation actually lands on the
    hand-off's body is the CALLER's question, because the answer depends on
    what the rest of the pipeline feeds it."""
    head_tail = _HANDOFF_HEAD_TAIL.search(stage)
    if head_tail:
        return head_tail.group(1)
    if _HANDOFF_SED.search(stage) and _SED_LINE_WINDOW.search(stage):
        return "sed"
    if _HANDOFF_AWK.search(stage) and _AWK_NR.search(stage):
        return "awk"
    return None


def _live_handoff_idiom(stage):
    """The truncating idiom `stage` runs over LIVE hand-off output, or None.

    `_handoff_idiom` plus the pattern ranges. Over live output a banner-anchored
    range is the commonest window there is — the line numbers are not known
    until the command has run, so a pattern is what agents reach for."""
    idiom = _handoff_idiom(stage)
    if idiom:
        return idiom
    if _HANDOFF_SED.search(stage) and _SED_PATTERN_WINDOW.search(stage):
        return "sed"
    if _HANDOFF_AWK.search(stage) and _AWK_PATTERN_RANGE.search(stage):
        return "awk"
    return None


def _handoff_body_reaches(upstream):
    """True when a stage in `upstream` emits a contiguous BODY of a store AND
    that body reaches the end of `upstream` without being reduced.

    Walks backwards from the stage nearest the window. A reducer on the way
    (`_reduces_output`: grep, rg, wc — not an inverted `grep -v`) turns the
    body into a match list, so the window downstream truncates matches, not a
    section: `cat F | grep -n X | head` is a search. The live guard makes the
    same cut with its `break`.

    Fails CLOSED: any stage that reads a hand-off and is not itself a reducer
    counts as a body emitter, and an unfamiliar stage between it and the
    window (`sort`, `cut`) is not a reducer, so `cat F | sort | head` is still
    refused."""
    for stage in reversed(upstream):
        if _reduces_output(stage):
            return False
        if _handoff_paths_in(stage) and not _HANDOFF_REDUCER.search(stage):
            return True
    return False


def windowed_handoff_read(command):
    """Return the truncating idiom `command` uses to read a WINDOW of the
    saved step hand-off, or None.

    Fires only when the command BOTH names a hand-off-carrying file (see
    `_handoff_paths_in` for the five of them) AND truncates it. A persisted
    tool result and a backgrounded command's task output are matched by
    CONTENT, so windowing an unrelated one is not a hit. Heredoc bodies are
    elided first, for the same reason every other guard elides them: a commit
    message that quotes the path is prose, not a read.

    A bare `cat`, a `grep`, and a `wc -l` of the same path are deliberately
    NOT matches. Reading the file whole is the recovery this guard points at,
    and locating a section by name is how an agent legitimately discovers what
    to ask `--section` for — refusing either would break the way out.

    The match is STAGE-SCOPED, not whole-command: a truncating verb counts only
    when its own stage names the store, or when an upstream stage in the SAME
    pipeline emits the store's body. Scanning the whole string refused
    `grep PATTERN FILE | head` — which truncates grep's OUTPUT, not the file —
    and refused a `head` belonging to an entirely different command joined by
    `;`, handing the agent a refusal that named its own command as permitted.
    An upstream body counts only when it reaches the window unreduced
    (`_handoff_body_reaches`), so `cat F | grep X | head` is a search too.

    Pure and side-effect free, so the idiom set is assertable directly without
    going through captured stdout."""
    if not command:
        return None
    command = elide_heredoc_bodies(command)
    if not _handoff_paths_in(command):
        return None
    for pipeline in _pipelines(command):
        for index, stage in enumerate(pipeline):
            idiom = _handoff_idiom(stage)
            if not idiom:
                continue
            if _handoff_paths_in(stage) or _handoff_body_reaches(pipeline[:index]):
                return idiom
    return None


# Door six — and it names no path at all. Every door above is a FILE the
# hand-off was written to; this one is the LIVE stdout of the command that
# produces it, windowed before it lands anywhere:
# `advance 2>&1 | sed -n '/^# Backend Flow/,/━━━ TASK ━━━/p'`,
# `step-handoff --section a,b,c | head -5`. A path sweep cannot see it because
# there is no path to sweep, and it carries the traffic: measured across 59
# fleet sessions, 239 windowed live reads in 42 of them, none refused, against
# 29 refusals on the five file doors combined. A seventh producer is one entry
# here.
_HANDOFF_PRODUCING_SUBCOMMANDS = frozenset(("advance", "step", "step-handoff"))

# The position-blind fallback for a stage `shlex` cannot tokenize, so a
# malformed quote is never an evasion path. `step-handoff` is listed before
# `step` because `step\b` also matches at the hyphen.
_HANDOFF_PRODUCER_INVOCATION = re.compile(
    r"\bcodeyam-editor(?:-dev)?\s+editor\s+(step-handoff|advance|step)\b"
)

# An inverted match passes nearly everything through, so `grep -v heartbeat`
# is a filter, not a reducer — and it is exactly what the measured
# banner-ended window was hidden behind.
_INVERTED_MATCH = re.compile(r"(?:^|\s)(?:-[A-Za-z]*v[A-Za-z]*|--invert-match)\b")


def _handoff_subcommand(stage):
    """The hand-off-producing `codeyam-editor editor <subcommand>` that
    `stage` RUNS, or None — `"step-handoff --section"` for a section answer,
    the one read the command exists to make complete.

    Position-aware for the reason `_gating_subcommand` is: the name is only an
    invocation when it is the program the stage runs, so
    `grep "editor advance" notes.md | head` is not a hit.

    `--help` / `-h` is not a hit either: `advance --help` prints clap's help
    text, which carries no step instructions to lose."""
    try:
        tokens = shlex.split(stage, posix=True)
    except ValueError:
        match = _HANDOFF_PRODUCER_INVOCATION.search(stage)
        if not match or _HELP_FLAG.search(stage[match.end():]):
            return None
        return match.group(1)
    for index, tok in enumerate(tokens):
        if _program_name(tok) not in _CODEYAM_CLIS:
            continue
        if not _in_command_position(tokens, index):
            continue
        rest = tokens[index + 1:]
        if len(rest) >= 2 and rest[0] == "editor" and rest[1] in _HANDOFF_PRODUCING_SUBCOMMANDS:
            if any(arg in ("--help", "-h") for arg in rest[2:]):
                return None
            if rest[1] == "step-handoff" and any(
                arg == "--section" or arg.startswith("--section=") for arg in rest[2:]
            ):
                return "step-handoff --section"
            return rest[1]
    return None


def _reduces_output(stage):
    """True when `stage` reduces its input to a match list or a count, so a
    window downstream of it truncates THAT, not the hand-off — the same
    carve-out the path guard makes for `grep FILE | head`."""
    return bool(_HANDOFF_REDUCER.search(stage)) and not _INVERTED_MATCH.search(stage)


def windowed_live_handoff(command):
    """`(subcommand, idiom)` when `command` pipes the LIVE output of a
    hand-off-producing subcommand into a truncating stage, or None.

    Evaluated per pipeline, so a window buried in the second of three
    `;`/`&&`-joined commands is still seen, and a `head` belonging to a
    different command is not. A pipe into `grep` stays allowed for the reason
    it does on the path guard: a search is not a window and does not present
    itself as a complete read. A bare run is never a match.

    Pure, so the idiom set is assertable directly."""
    if not command:
        return None
    command = elide_heredoc_bodies(command)
    for pipeline in _pipelines(command):
        for index, stage in enumerate(pipeline):
            subcommand = _handoff_subcommand(stage)
            if not subcommand:
                continue
            for downstream in pipeline[index + 1:]:
                if _reduces_output(downstream):
                    break
                idiom = _live_handoff_idiom(downstream)
                if idiom:
                    return subcommand, idiom
    return None


# The label `_handoff_subcommand` gives a `step-handoff --section` answer.
_SECTION_ANSWER = "step-handoff --section"


def _pipeline_texts(command):
    """Each pipeline of `command` re-joined into one ` | `-separated string,
    heredoc bodies elided, so a per-pipeline predicate sees one command at a
    time and never a `head` that belongs to a neighbouring `;` segment."""
    return [
        " | ".join(stage.strip() for stage in pipeline)
        for pipeline in _pipelines(elide_heredoc_bodies(command or ""))
    ]


def _live_handoff_windows(command):
    """Every `windowed_live_handoff` match in `command`, one per pipeline."""
    windows = []
    for text in _pipeline_texts(command):
        live = windowed_live_handoff(text)
        if live:
            windows.append(live)
    return windows


def refused_live_handoff(command):
    """The first live window in `command` the hook REFUSES, or None.

    A window of a `step-handoff --section` answer is not refused: the agent
    already chose a bounded unit by name, the answer reports any required
    section it left out, and refusing it threw away the whole compound — the
    `track-step` riding beside it included — in about 35 of 219 measured fleet
    sessions. It gets `windowed_section_notice` instead. A window of the whole
    store (`advance | head`, `step | sed -n …`, bare `step-handoff | head`)
    still is refused."""
    for live in _live_handoff_windows(command):
        if live[0] != _SECTION_ANSWER:
            return live
    return None


def windowed_section_answer(command):
    """The idiom of the first windowed `--section` answer in `command`, or None."""
    for subcommand, idiom in _live_handoff_windows(command):
        if subcommand == _SECTION_ANSWER:
            return idiom
    return None


def windowed_section_notice(idiom):
    """The advisory a windowed `--section` answer carries instead of a refusal."""
    return (
        f"this pipes a `step-handoff --section` answer into `{idiom}`, which can "
        f"cut a section short. The answer ends with the line `step-handoff: N "
        f"REQUIRED section(s) of this step are NOT shown above: …`, the only "
        f"signal a required section went unread, and a window drops that line "
        f"first. Running `{cli_command()} editor step-handoff --section <name>` "
        f"bare is the complete read. Not blocking; your command still runs."
    )


# The programs a window stage dropped by `dewindowed_live_handoff` may run.
# Each one only reads stdin and writes stdout, so dropping it changes what the
# caller SEES and nothing else. `tee`, `xargs`, and `while read` are left out
# on purpose: each one writes a file or runs a command, and dropping it would
# change what the call DOES.
_DROPPABLE_WINDOW_PROGRAMS = frozenset(
    ("head", "tail", "sed", "awk", "grep", "egrep", "fgrep", "rg", "cat", "cut", "sort", "uniq")
)

# A construct that lets an otherwise read-only stage write or execute: an
# output redirection, or awk's `system(`. Matched over the raw stage text with
# quotes included, so a `>` inside a quoted pattern also refuses. That fails
# closed and keeps today's refusal.
_WINDOW_STAGE_SIDE_EFFECT = re.compile(r">|\bsystem\s*\(")

# `sed`'s own ways to write: `-i` / `--in-place`, and the `w FILE` command.
_SED_WRITES = re.compile(r"(?:^|\s)-[A-Za-z]*i|--in-place|\bw\s")


def _droppable_window_stage(stage):
    """True when `stage` can be dropped from a pipeline without changing
    anything except what reaches the terminal."""
    try:
        tokens = shlex.split(stage, posix=True)
    except ValueError:
        return False
    if not tokens:
        return False
    program = _program_name(tokens[0])
    if program not in _DROPPABLE_WINDOW_PROGRAMS or _WINDOW_STAGE_SIDE_EFFECT.search(stage):
        return False
    if program == "sed" and _SED_WRITES.search(stage):
        return False
    # awk can read from a command with `"cmd" | getline`; the quoted `|` stays
    # inside the stage, so any `|` left in an awk stage refuses.
    return not (program == "awk" and "|" in stage)


def _unrewritable_construct(command, pairs):
    """True when `command` carries a heredoc, a subshell, or a command
    substitution — a shape whose window output could feed something the
    rewrite cannot see, such as `x=$(advance | tail)`. `pairs` is the
    command's `_split_commands_with_separators` result."""
    if elide_heredoc_bodies(command, keep_programs=False) != command:
        return True
    return any(separator and separator in "()`" for _, separator in pairs)


def _live_window_drops(pairs):
    """What `dewindowed_live_handoff` removes from `pairs`: the indices of every
    stage piped after a live hand-off producer, and for each producer the
    separator it inherits from its pipeline's last stage. None when any such
    stage could change what the call DOES (`_droppable_window_stage`)."""
    dropped = set()
    separators = {}
    for span in _pipeline_spans(pairs):
        segments = [pairs[index][0] for index in span]
        if not refused_live_handoff(" | ".join(s.strip() for s in segments)):
            continue
        producer = next(k for k, s in enumerate(segments) if _handoff_subcommand(s))
        window = span[producer + 1:]
        if not window or not all(_droppable_window_stage(pairs[i][0]) for i in window):
            return None
        dropped.update(window)
        separators[span[producer]] = pairs[span[-1]][1]
    return dropped, separators


def _rejoin_pairs(pairs, dropped, separators):
    """The command text of `pairs` without the `dropped` indices, each index in
    `separators` taking that separator instead of its own. A stage left with no
    separator (the end of the command) loses its trailing whitespace."""
    parts = []
    for index, (segment, separator) in enumerate(pairs):
        if index in dropped:
            continue
        separator = separators.get(index, separator)
        parts.append((segment if separator else segment.rstrip()) + separator)
    return "".join(parts)


def dewindowed_live_handoff(command):
    """`command` with each refused live hand-off window removed, or None when
    that cannot be done safely.

    The window is everything piped AFTER the hand-off producer in the same
    pipeline: `advance 2>&1 | tail -40 && track-step completed` becomes
    `advance 2>&1 && track-step completed`. Every other part of the call is
    kept byte for byte, separators included, so a command chained after the
    window still runs. The refusal used to throw those commands away with the
    read, and the agent had to re-issue them. That happened on all four VMs
    on 2026-11-21.

    None, so the caller refuses as before, when:
      - nothing in `command` is a refused live window;
      - the command carries a heredoc, a subshell, or a command
        substitution, since the window's output could then feed something
        this rewrite cannot see, such as `x=$(advance | tail)`;
      - a dropped stage could write or run something
        (`_droppable_window_stage`), e.g. `advance | tee out.txt | tail`,
        because a later command may read `out.txt`;
      - the result still carries a refused window. That should never happen,
        and refusing is the safe answer if it does.

    Pure, so the rewrite is assertable directly."""
    if not command or not refused_live_handoff(command):
        return None
    pairs = _split_commands_with_separators(command)
    if _unrewritable_construct(command, pairs):
        return None
    drops = _live_window_drops(pairs)
    if drops is None:
        return None
    rewritten = _rejoin_pairs(pairs, *drops)
    if refused_live_handoff(rewritten):
        return None
    return rewritten


def harness_applies_updated_input(event):
    """True when the caller is Claude Code itself, which applies the
    `updatedInput` a PreToolUse hook returns.

    Claude Code puts a `tool_use_id` on every PreToolUse event. The OpenCode
    plugin and the Antigravity shim each build their own Claude-shaped payload
    without one, and neither reads `updatedInput` back, so a rewrite there
    would silently run the windowed command as written. This fails closed: an
    event with no id gets no rewrite and keeps today's refusal."""
    return bool((event or {}).get("tool_use_id"))


def rewritten_handoff_notice(subcommand, idiom):
    """The pointer an allowed, de-windowed call carries."""
    cli = cli_command()
    return (
        f"the `{idiom}` window piped after `{cli} editor {subcommand}` was "
        f"removed before this call ran, so you get the WHOLE step hand-off, and "
        f"every command chained after it ran as written. A window of a hand-off "
        f"can end on a `━━━ … ━━━` banner and drop that section's body without "
        f"any sign. Run `{cli} editor {subcommand}` bare. To narrow it, use "
        f"`{cli} editor step-handoff --section <NAME>`."
    )


def handoff_refusal_collateral(command):
    """The pipelines of `command` that read no hand-off window — what a
    pre-execution refusal discards along with the read.

    The hook refuses the WHOLE call, so in `sed -n 392,420p <hand-off>; cargo
    fmt` the `cargo fmt` never runs. 11 of 29 measured refusals were compound
    like that, one of them discarding a `track-step completed` workflow
    mutation, and nothing said so. Naming them is the fix."""
    collateral = []
    for text in _pipeline_texts(command):
        if windowed_handoff_read(text) or refused_live_handoff(text):
            continue
        collateral.append(text)
    return collateral


def handoff_refusal_offender(command):
    """The compound-stage sentence naming which part of `command` was the
    windowed hand-off read, or "" for a single-pipeline command.

    The inverse of `handoff_refusal_collateral`. A `;`-joined call whose real
    question was `grep -n createMember …` was refused whole for a trailing
    piped `step-handoff`, and the refusal — advice about hand-off sections —
    read as an answer about the `grep`. Quoting the matched part is what
    makes clear the rest of the line was not the problem."""
    texts = _pipeline_texts(command)
    for text in texts:
        if windowed_handoff_read(text) or refused_live_handoff(text):
            return compound_stage_evidence(text, len(texts))
    return ""


def windowed_handoff_read_tool(tool_input):
    """The truncating idiom a `Read` TOOL call uses on the saved step hand-off,
    or None.

    The `Read` tool reaches the same failure through a different door:
    `offset`/`limit` are a line window by another name, and the unconditional
    read-only allow further down would wave it through.

    Split out of `main()` for the reason the Bash half already is — a pure
    predicate is assertable directly, where three lines inlined in `main()`
    can only be reached end-to-end through a captured exit code.

    `file_path` is matched on its normalised tail, so an absolute path answers
    the same as a project-relative one. A `Read` carrying NEITHER key is a
    whole-file read and deliberately not a match: that is one of the two
    complete alternatives the refusal points at."""
    tool_input = tool_input or {}
    path = str(tool_input.get("file_path") or "").replace("\\", "/")
    if not _handoff_paths_in(path):
        return None
    if tool_input.get("offset") is None and tool_input.get("limit") is None:
        return None
    return "Read offset/limit"


def _live_handoff_recovery(subcommand):
    """The opening of the next action for a windowed LIVE read, derived from
    the subcommand that was actually run.

    One hard-coded recovery used to serve all three producers, and it was
    advice about `step-handoff --section`: run bare, "a `--section` request is
    already as narrow as you asked for". For `advance 2>&1 | head -60` that
    is a non-sequitur — no `--section` was requested — and the refusal fired
    23 times in 20 hours on one VM without its rate falling, the signature of
    a refusal that is not teaching. Each producer now leads with how to get
    ITS answer whole; the shared section advice follows as the narrowing
    path, because all three do write the same hand-off. An unknown producer
    falls back to the generic run-it-bare line, never to another command's
    advice."""
    cli = cli_command()
    specific = {
        "advance": (
            f"run `{cli} editor advance` BARE. Its verdict is the final "
            f"`CODEYAM_CMD_COMPLETE` line (`status` plus the step it moved "
            f"to), and the `━━━ BEGIN STEP N ━━━` trailer just above it "
            f"carries the EXACT_TASK_TITLE and the next actions — the parts a "
            f"`head` cuts first. Already ran it? Nothing to re-run: the "
            f"verdict is in `.codeyam/state/command-output/advance.status.json` "
            f"and the whole output in the run-keyed transcript its "
            f"`CODEYAM_FULL_OUTPUT` line names. To narrow the step "
            f"instructions it printed, "
        ),
        "step": (
            f"run `{cli} editor step` BARE, as a call of its own — it prints "
            f"the current step's instructions once and saves the same text to "
            f"`{_HANDOFF_STORE}`, so there is nothing to window and nothing to "
            f"lose by reading all of it. Reading another file first (e.g. "
            f"`.codeyam/state/context-carry.md` after a reset) is a SEPARATE "
            f"call before it, never `;`-joined to it. To narrow, "
        ),
        "step-handoff --section": (
            "run it WITHOUT the window — the command already saves and prints "
            "its complete answer, and a `--section` request is already as "
            "narrow as you asked for. To narrow further, "
        ),
    }
    return specific.get(
        subcommand,
        "run it WITHOUT the window — the complete output is printed and also "
        "saved to disk, so nothing is gained by cutting it. To narrow, ",
    )


def windowed_handoff_read_refusal(idiom, subcommand=None, collateral=()):
    """The `(reason, next_action)` pair for a windowed hand-off read.

    `subcommand` is set for door six — the live output of `advance`, `step`,
    or `step-handoff` — and swaps the opening for one that names the command,
    since there is no file in the call to point at. A `--section` answer gets
    one more sentence: there the window is self-defeating, because the answer
    ENDS with the line naming any required section the request did not show,
    and a window short of the whole answer deletes exactly that line.

    `collateral` lists the parts of a compound command that did not run —
    the refusal fires before execution, so they were discarded with the read.

    The reason states the failure CONCRETELY — a window can end on a banner
    and yield a heading with no body. The abstract version ("you might miss
    something") is exactly what an agent holding accurate-looking text
    discounts, which is how this failed the first time.

    The reason LEADS with the invariant — no window of a hand-off, through any
    tool, at any of the places it lives — and only then names the matched
    `idiom` as evidence. Headlining the shape taught the wrong lesson: three
    retry pairs landed 3–5 seconds after a refusal, each re-applying the window
    with a different tool, because the refusal read as "`sed` is the problem".

    The next action names `step-handoff --section` FIRST, and says why it
    beats a line range the agent may still be holding from older output.
    `step-handoff` itself no longer prints ranges for exactly that reason: a
    printed range was read as "look here" and `sed`-ed back seconds later.
    Refusing that read is still right — the arithmetic is the hazard, and a
    copied range is complete only if it was copied exactly — so the recovery
    has to say the named form reaches the same answer without any of it."""
    invariant = (
        "NO window of a step hand-off is allowed — not through any tool "
        "(`head`, `tail`, `sed`, `awk`, a `Read` with offset/limit), and not "
        "at any of the places the hand-off lives. Switching to another "
        "windowing tool, or moving the pipe onto another command that prints "
        "the same text, is refused the same way. "
    )
    if subcommand:
        opening = (
            f"{invariant}This call pipes the LIVE output of "
            f"`{cli_command()} editor {subcommand}` into `{idiom}`, which reads "
            f"a window of the same text it saves to `{_HANDOFF_STORE}`. A hand-off is "
        )
    else:
        opening = (
            f"{invariant}This call reads a window of a saved step hand-off with "
            f"`{idiom}`. A hand-off is "
        )
    section_clause = ""
    if subcommand == "step-handoff --section":
        section_clause = (
            " For a `--section` answer the window is self-defeating: you asked "
            "for COMPLETE sections, and the answer ends with the line "
            "`step-handoff: N REQUIRED section(s) of this step are NOT shown "
            "above: …` — the one signal that your narrowing dropped an "
            "instruction. Any window short of the whole answer deletes that "
            "trailer first."
        )
    live_clause = _live_handoff_recovery(subcommand) if subcommand else ""
    collateral_clause = ""
    if collateral:
        listed = "; ".join(f"`{part}`" for part in collateral)
        collateral_clause = (
            f" The whole call was refused before it ran, so these parts of it "
            f"did NOT run either — re-issue them on their own: {listed}."
        )
    return (
        f"{opening}"
        f"an instruction file, and a window of one is the single read shape "
        f"with no trustworthy interpretation: the lines that come back are "
        f"accurate, and nothing in them tells you a section body was cut. A "
        f"window that ends on a `━━━ … ━━━` banner hands back a heading with "
        f"no body — it reads as complete and is not, which is how a whole "
        f"section's instructions went unexecuted and were caught only turns "
        f"later. The same text lives in `{_HANDOFF_STORE}`, in the run-keyed "
        f"transcript, and in the harness's persisted tool result, so this "
        f"applies wherever you reached it.{section_clause}",
        f"{live_clause}"
        f"read it by NAMED SECTION: `{cli_command()} editor step-handoff "
        f"--section <NAME>` returns one COMPLETE section, marks which sections "
        f"are REQUIRED, and now reports any required section your request did "
        f"not show — so narrowing no longer risks dropping an instruction "
        f"silently. Run it bare to list the sections this hand-off has. If "
        f"this window is of a persisted `--section` answer that was too large "
        f"to show, re-run that request: an answer that large is now written "
        f"one section per file under `.codeyam/state/handoff-sections/`, and "
        f"it prints one `cat` line per section, each a COMPLETE read. `cat "
        f"{_HANDOFF_STORE}` still returns all of it. A line range you are "
        f"holding from earlier output is NOT a licence to `sed` it back — the "
        f"named form gives the same answer with none of the arithmetic. `grep`, "
        f"`wc -l`, and a bare `cat` of this file are unaffected, and so is a "
        f"pipe of the live output into `grep`.{collateral_clause}",
    )


# ── scripted state-read guard ──────────────────────────────────────────
#
# `inspector_nudge` above is the SOFT, editor-mode-only pointer: it fires on
# any read verb touching `.codeyam/` and it only ever advises. This guard is
# the narrow, always-on companion for the one shape that keeps recurring —
# a command that PARSES a `.codeyam/` store as JSON.
#
# The measurement that motivates it: across 12 autonomous sessions agents
# hand-parsed `.codeyam/` state with ad-hoc `json.load` heredocs 84 times in
# 10 of the 12, producing 12 `JSONDecodeError` crashes. `journal-commit-message`
# scored ZERO uses against 34 hand-rolls and 36 hardcoded timestamps — and it
# was already documented by name in the very CLAUDE.md table whose other
# commands enjoy healthy adoption. Prose has now failed twice on that one, so
# it gets the mechanical instrument instead.
#
# Every case is a BLOCK now, but the recoveries differ:
#
#   A mapped store is refused with ITS query command as the next action.
#   This used to be a NOTICE, on the reasoning that a hand-parse is wasteful
#   rather than incorrect and a block would strand a one-off inspection. The
#   notice did not change behaviour: on 2026-10-06 one VM produced four
#   tracebacks from hand-parses of `.codeyam/` state in a day — a
#   `FileNotFoundError` on `audit-baseline.json`, the `'str' object has no
#   attribute 'get'` that `entryType` exists to prevent, a `KeyError` from a
#   guessed scenario shape — including one on `scenarios/_shared`, a store
#   the notice already covered. A one-off inspection is not stranded: `cat`,
#   `head` and `grep` of the same file are untouched (this keys on a PARSE),
#   and so is any `.codeyam/` write (`writes_into_codeyam`).
#
#   The other cases are ones where there is no reading under which the
#   result is TRUSTWORTHY. Parsing `state/command-output/*` is parsing a
#   live tee of two interleaved streams — not a document, and no
#   brace-matcher makes it one (one session wrote four successive
#   brace-balancing heredocs against it before giving up). Building a commit
#   body from a hand-named journal entry silently attributes another
#   feature's description, which is precisely what the command's own entry
#   resolution exists to prevent.
#
# It fires BEFORE the `CODEYAM_EDITOR_ACTIVE` short-circuit, unlike
# `inspector_nudge`: a commit body carrying the wrong feature's description
# is just as wrong outside the editor workflow as inside it.

# JSON-parsing constructs. Deliberately narrower than `_READ_VERB` — this
# guard has a blocking half, so it keys on the construct that makes the
# result untrustworthy rather than on reading in general.
_JSON_PARSE_CALL = re.compile(r"\b(?:json\.loads?|JSON\.parse)\s*\(")

# `jq` in COMMAND POSITION, mirroring `_READ_VERB`'s shape: a `jq` mentioned
# inside a filter string is not a parse of anything.
_JQ_INVOCATION = re.compile(
    r"""(?:\A|[\n;|&`(]|\$\()\s*
        (?:[A-Za-z_][A-Za-z_0-9]*=\S*\s+)*
        (?:(?:sudo|command|time|xargs)\s+)*
        jq\b
    """,
    re.VERBOSE,
)

# The transcript sidecar. Kept out of `_INSPECTOR_BY_STORE` on purpose: that
# table maps a store to the command that ANSWERS questions about it, and
# nothing answers questions about this file — the recovery is to re-run the
# original command differently, which is a refusal's job, not a pointer's.
_COMMAND_OUTPUT_STORE = ".codeyam/state/command-output"

# The scope is the FILE, not the directory, and that distinction is the whole
# point. The untrustworthiness is a property of one file shape — the `<cmd>.txt`
# tee of stdout AND stderr — never of the store that holds it. Its sibling
# `<cmd>.status.json` is a single clean JSON document, and reading it is the
# DOCUMENTED recovery after piping a command: `piped_gating_notice` hands the
# agent that exact path as `Real verdict: …`. A directory-prefix match therefore
# had this file refusing the read its own sibling guard prescribes — caught by
# dogfooding one command after the guard shipped, when `push` printed the
# sidecar path and reading it was blocked in the same session that added the
# block. Two guards in one file giving opposite instructions about one file.
#
# `<task>.heartbeat` is the same shape of read (a one-line liveness sidecar
# CLAUDE.md also directs agents to) and lives outside this directory, so it was
# never caught — but keying on the transcript rather than on a filename
# exception is what keeps it, and any future sidecar, correct by construction.
#
# Do NOT re-widen this to a `in command` membership test on the store.
_COMMAND_OUTPUT_TRANSCRIPT = re.compile(
    re.escape(_COMMAND_OUTPUT_STORE) + r"/[^/\s'\"]+\.txt\b"
)

# The HARNESS's own persisted tool-result transcript — the file Claude Code
# writes whenever a command's output exceeds the inline budget, and hands back
# as "Full output saved to: …/tool-results/<id>.txt". It is the same shape as
# the command-output tee above (both streams, bounded, written for a human),
# so it fails a scripted parse the same way, and agents reach for it for the
# same reason.
#
# Keyed on the `tool-results/<id>.txt` FILE, on the same terms and for the same
# reason as `_COMMAND_OUTPUT_TRANSCRIPT` above: match the file, never the
# directory it lives in. The lookbehind keeps `my-tool-results/x.txt` out.
#
# Deliberately NOT anchored on the `~/.claude/projects/` prefix, because that
# prefix is not stable: it is `/root/.claude/…` in a fleet container,
# `/Users/<name>/.claude/…` on a laptop, and anywhere at all under
# `CLAUDE_CONFIG_DIR`. The `tool-results/` segment is the part that does not
# move.
_HARNESS_TOOL_RESULT_TRANSCRIPT = re.compile(
    r"(?<![\w.-])tool-results/[^/\s'\"]+\.txt\b"
)

_HARNESS_TOOL_RESULTS_STORE = "tool-results"

# A journal entry named by a literal timestamp — the `<eyeballed-from-ls>`
# shape. A journal read that does NOT name one is an ordinary search and
# stays a notice pointing at `journal-find`.
#
# Kept out of `_INSPECTOR_BY_STORE` for the same reason `_COMMAND_OUTPUT_STORE`
# is, plus one specific to it: adding a `.codeyam/journal/entries` row ahead of
# `.codeyam/journal` would re-point `matching_inspector` — and therefore
# `inspector_nudge`, which is not what this change is about — at
# `journal-commit-message` for every journal read, including the searches
# `journal-find` genuinely answers. `test_matching_inspector_maps_the_journal_store`
# pins that mapping, and it is pinning the right thing.
_HAND_NAMED_JOURNAL_ENTRY = re.compile(r"\.codeyam/journal/entries/20\d\d-")

_JOURNAL_ENTRIES_STORE = ".codeyam/journal/entries"


def parses_json(command):
    """True when `command` parses JSON in process — a python/node parse call,
    or `jq` in command position.

    Pure and side-effect free so the construct test is assertable separately
    from the store mapping it gates."""
    return bool(_JSON_PARSE_CALL.search(command) or _JQ_INVOCATION.search(command))


def parses_command_output_transcript(command):
    """True when `command` names the command-output TRANSCRIPT — a
    `.codeyam/state/command-output/<cmd>.txt` path.

    Deliberately narrower than the store it lives in. The `.txt` tee is the
    unparseable file; the `<cmd>.status.json` sidecar beside it is a single
    clean JSON document that `piped_gating_notice` tells the agent to read.
    Both are named from the same `<cmd>` stem in the same directory, so the
    SUFFIX is the only thing that separates them — which is why the predicate
    keys on it and not on the directory prefix.

    Pure and side-effect free, and named rather than inlined into
    `scripted_state_read_target`, so the boundary between the two files is
    assertable directly instead of through a refusal's message text."""
    return bool(_COMMAND_OUTPUT_TRANSCRIPT.search(command))


def parses_harness_tool_result(command):
    """True when `command` names the harness's own tool-result TRANSCRIPT — a
    `…/tool-results/<id>.txt` path.

    The file-shaped counterpart to `parses_command_output_transcript`, and
    narrow for the same reason: it matches the `<id>.txt` capture itself, never
    the session directory holding it, so a future sibling written beside it is
    not swept in by a directory-prefix match — the boundary that had the
    command-output guard refusing the read of the `.status.json` its own other
    guard prescribes.

    Pure and side-effect free, and named rather than inlined into
    `scripted_state_read_target`, so the boundary is assertable directly
    instead of through a refusal's message text."""
    return bool(_HARNESS_TOOL_RESULT_TRANSCRIPT.search(command))


def writes_into_codeyam(command):
    """True when `command` WRITES to a `.codeyam/` path, or writes somewhere
    this parser cannot resolve.

    The exclusion that keeps the guard off the sanctioned path: CLAUDE.md
    explicitly blesses rewriting `.json` through a parser, and a heredoc that
    builds a scenario file reads its neighbours to do so. Judging such a
    command on its `json.load` alone would refuse the very construct the
    project asks for.

    Scoped to `.codeyam/` targets rather than to writes in general, so an
    ordinary `… > out.json` capture of a hand-parse is still seen. An opaque
    target counts, because a write this parser could not resolve may well be
    the scenario write."""
    explicit, opaque, _ = write_targets(command)
    if opaque:
        return True
    return any(".codeyam/" in path for path in explicit)


# Programs that can only LOOK at a path — list it, count it, grep it, print it.
# A pipeline made of nothing but these, with no output redirect, cannot hand a
# store's bytes to a parser elsewhere in the compound, so a store it names is
# co-occurrence, not a parse target. An allowlist, not a denylist: `cp`, `xargs`,
# `while`, `for` and an assignment can all launder a store into the parse, and
# none of them is here.
_INSPECTION_ONLY_PROGRAMS = frozenset(
    (
        "ls", "cat", "head", "tail", "wc", "grep", "egrep", "rg", "sort", "uniq",
        "cut", "tr", "stat", "du", "file", "diff", "test", "[", "echo", "printf",
        "git", "true",
    )
)

# Output redirects that discard rather than capture. Any other `>` makes the
# pipeline a writer, and a written copy can be parsed in the next command.
_DISCARDING_REDIRECT = re.compile(r"\d?>&\d|\d?>\s*/dev/null")


def _is_inspection_only_stage(stage):
    """True when `stage` runs an inspection-only program and writes nothing.

    A leading assignment that itself names `.codeyam/` disqualifies the stage:
    `S=.codeyam/scenarios ls` binds the store to a name a later parse can use."""
    if ">" in _DISCARDING_REDIRECT.sub("", stage):
        return False
    for tok in stage.split():
        if _ASSIGNMENT.match(tok):
            if ".codeyam/" in tok:
                return False
            continue
        if tok in _COMMAND_PREFIXES:
            continue
        return _program_name(tok) in _INSPECTION_ONLY_PROGRAMS
    return False


def without_standalone_inspections(command):
    """`command` with every pipeline that only INSPECTS a path removed, so
    the state-read guard judges the store a parse actually reads rather than
    any store named anywhere in the compound.

    `json.load(open('$S/audit.json')); ls .codeyam/scenarios | wc -l` names a
    store, but the `ls` pipeline cannot feed the parse: it is a separate
    command whose output goes to the terminal. Matching on the whole string
    refused exactly that, twice in one session, and counted both toward the
    recurring-guardrail ordinal. A pipe INTO the parser keeps the stages in one
    pipeline, so `cat .codeyam/x.json | python3 -c 'json.load(sys.stdin)'` is
    left intact and still refused.

    A command containing a command or process substitution (`$(…)`, a backtick,
    `<(…)`) is returned unchanged: the splitter treats the parentheses as
    separators, so a substituted `ls .codeyam/…` would look standalone while
    its output is in fact an argument of the parse. Unscoped is the old,
    stricter verdict, which is the safe direction to fail."""
    if _holds_substitution(command):
        return command
    scoped = command
    for stages in _pipelines(command):
        if any(parses_json(stage) for stage in stages):
            continue
        if not all(_is_inspection_only_stage(stage) for stage in stages):
            continue
        for stage in stages:
            scoped = scoped.replace(stage, " ", 1)
    return scoped


# What may precede a store path inside the literal that holds it: a root prefix
# (`/workspace/`, `$P/`, `{root}/`) the scan steps back over.
_PATH_PREFIX_TAIL = re.compile(r"[\w./~${}*-]*$")
# An opening quote, with python's string-prefix letters (`f'`, `rb"`).
_OPENING_QUOTE_TAIL = re.compile(r"(?:\b[fFrRbBuU]{1,2})?(['\"`])$")
# A call whose argument can hand a file's bytes to a parse: `open(`,
# `Path(`, `read_text(`, `readFileSync(`, `glob(`, `os.path.join(`, `listdir(` …
# Deliberately broad — it is the "this might be read" side, and a false match
# keeps the old, stricter verdict. `_ACCESS_CALL_NAME` is the callee half,
# shared with `_assigned_name_is_read`, which asks the same question of a name.
_ACCESS_CALL_NAME = r"(?i:\b[\w.]*(?:open|read|load|glob|path|join|walk|dir|file|stream)\w*)"
_ACCESS_CALL_TAIL = re.compile(_ACCESS_CALL_NAME + r"\s*\(\s*$")
# A loop binding the store to a name the body can open.
_LOOP_HEAD_TAIL = re.compile(r"\bfor\s+\w+\s+in\s*[\[(]?\s*$")
# A scalar assignment: `p = '<store>'`, `F=<store>`. Never `==`/`!=`/`<=`.
_SCALAR_ASSIGNMENT_TAIL = re.compile(r"(?:^|[\s;(,])([A-Za-z_]\w*)\s*(?<![=!<>])=\s*$")
# Programs that read a file operand straight into the parser's pipeline.
_FILE_OPERAND_PROGRAM = re.compile(
    r"^\s*(?:\w+=\S*\s+)*(?:\S*/)?(?:cat|jq|tac|head|tail|less|more)\b"
)
# The program reads its input from argv / an env var / fileinput, so where the
# store sits cannot be told apart from what is parsed.
_INDIRECT_INPUT = re.compile(r"\bsys\.argv\b|\bprocess\.argv\b|\bfileinput\b")


def _shell_stage_tail(text):
    """The text after the last shell separator (`|`, `;`, `&`, newline) that
    sits OUTSIDE quotes, or None when `text` ends inside an open quote — the
    shell's quote state, approximately. None means what follows sits inside a
    `-c` program, not at shell level; a separator inside quotes (jq's
    `'.tests | length'`) belongs to its argument and does not end the stage."""
    quote = None
    stage_start = 0
    for index, ch in enumerate(text):
        if ch in "'\"":
            if quote is None:
                quote = ch
            elif quote == ch:
                quote = None
        elif quote is None and ch in "|;&\n":
            stage_start = index + 1
    return None if quote is not None else text[stage_start:]


def _assigned_name_is_read(command, name, after):
    """True when the variable `name`, assigned at offset `after`, later reaches
    an access call (`open(p)`, `Path(p)`), a shell expansion (`$F`, `${F}`), or
    an environment read."""
    rest = command[after:]
    escaped = re.escape(name)
    return bool(
        re.search(_ACCESS_CALL_NAME + rf"\s*\(\s*{escaped}\b", rest)
        or re.search(rf"\$\{{?{escaped}\b", rest)
        or re.search(rf"(?:environ|getenv|env)\W+{escaped}\b", rest)
    )


def _occurrence_is_access(command, start, end):
    """True when the store occurrence `command[start:end]` sits where its bytes
    can feed a parse. See `store_in_access_position`."""
    prefix = command[:start]
    prefix = prefix[: len(prefix) - len(_PATH_PREFIX_TAIL.search(prefix).group(0))]
    quoted = _OPENING_QUOTE_TAIL.search(prefix)
    outer = prefix[: quoted.start()] if quoted else prefix
    if _ACCESS_CALL_TAIL.search(outer) or _LOOP_HEAD_TAIL.search(outer):
        return True
    if not quoted and re.search(r"<\s*$", outer):
        return True
    assigned = _SCALAR_ASSIGNMENT_TAIL.search(outer)
    if assigned and _assigned_name_is_read(command, assigned.group(1), end):
        return True
    stage = _shell_stage_tail(outer)
    return stage is not None and bool(_FILE_OPERAND_PROGRAM.search(stage))


def store_in_access_position(command, store):
    """True when `store` appears in `command` where it can feed the JSON parse,
    rather than only being MENTIONED.

    An access position is an access call's argument (`open(`, `Path(`,
    `read_text`, `readFileSync(`, `load(open(`), a scalar assignment that is
    later opened or expanded (`p = '<store>'` … `open(p)`), a loop head, a
    shell operand of `cat`/`jq`/`head`/`tail` in the stage, or a `<` redirect.
    A store inside some other string — a list of search needles, a `print`, a
    regex, an `in` test — is a mention. VM10 findings §21: a transcript-analysis
    script that parsed its OWN JSONL and searched it for the string
    `.codeyam/editor.json` was refused as a hand-parse of that store.

    Unresolvable shapes keep the old, unscoped verdict (True), the safe
    direction to fail: a program that reads its input from `sys.argv` /
    `process.argv` / `fileinput`, and an occurrence inside a top-level segment
    (`_top_level_segment_spans`) that holds a command or process substitution,
    whose output may be the parse's argument. The substitution fallback is
    scoped to ITS segment: VM-3 b480e328 parsed the sanctioned `runs/` document
    through `f=$(ls …)` and then listed `.codeyam/journal/entries/` in a
    separate `;` segment, and one substitution anywhere used to turn that
    listing into an "access". A variable a substitution segment binds is still
    caught where it is read, because that segment itself names the store.
    Pure."""
    if store not in command:
        return False
    if _INDIRECT_INPUT.search(command):
        return True
    substituted = [
        (start, end)
        for start, end in _top_level_segment_spans(command)
        if _holds_substitution(command[start:end])
    ]
    for m in re.finditer(re.escape(store), command):
        if any(start <= m.start() < end for start, end in substituted):
            return True
        if _occurrence_is_access(command, m.start(), m.end()):
            return True
    return False


def _holds_substitution(text):
    """True when `text` holds a command or process substitution (`$(…)`, a
    backtick, `<(…)`)."""
    return "$(" in text or "`" in text or "<(" in text


def _top_level_segment_spans(command):
    """`(start, end)` offsets of `command`'s top-level commands: split at `;`,
    `&&`, `||` and newlines that sit outside quotes, parentheses and backticks.
    Pipes stay inside their segment, so a substitution feeding a parse through
    `|` shares the parse's segment.

    Unlike `_split_commands`, a separator inside `$(…)` or `` `…` `` does not
    split: `f=$(ls <store> | head -1)` is one segment, so the store it names
    stays beside the substitution that hands it on. Pure."""
    spans = []
    start = 0
    quote = ""
    depth = 0
    backtick = False
    escaped = False
    index = 0
    while index < len(command):
        ch = command[index]
        pair = command[index : index + 2]
        if escaped:
            escaped = False
        elif ch == "\\" and quote != "'":
            escaped = True
        elif quote == "'":
            if ch == "'":
                quote = ""
        elif ch == "`":
            backtick = not backtick
        elif quote == '"' and ch == '"' and depth == 0 and not backtick:
            quote = ""
        elif ch == "(":
            depth += 1
        elif ch == ")":
            depth = max(depth - 1, 0)
        elif depth or backtick:
            pass
        elif ch in "'\"":
            quote = ch
        elif quote:
            pass
        elif pair in ("&&", "||"):
            spans.append((start, index))
            start = index + 2
            index += 1
        elif ch in ";\n":
            spans.append((start, index))
            start = index + 1
        index += 1
    spans.append((start, len(command)))
    return [(s, e) for s, e in spans if command[s:e].strip()]


def accessed_inspector(command):
    """The `(store, inspector)` pair whose store `command` reads in an access
    position (`store_in_access_position`), or None. Walks `_INSPECTOR_BY_STORE`
    in its longest-path-first order, as `matching_inspector` does, so a nested
    store still resolves to its own row; a store that is only mentioned is
    skipped rather than ending the search."""
    for store, inspector in _INSPECTOR_BY_STORE:
        if store_in_access_position(command, store):
            return (store, inspector)
    return None


def scripted_state_read_target(command):
    """The `(kind, store, inspector)` a scripted JSON parse of codeyam state
    touches, or None when `command` is not one.

    `kind` is `"command-output"`, `"harness-tool-result"` or `"journal-entry"`
    for the three untrustworthy-read cases, `"inspectable"` for a mapped store
    whose refusal names that store's query command. `inspector` is None for
    the three: each carries its recovery in `scripted_state_read_refusal`
    rather than in the shared store table, so none of them perturbs what
    `matching_inspector` reports.

    All three untrustworthy-read cases are tested BEFORE the table lookup AND
    before the write exclusion. Order is the whole mechanism, twice over.

    Before the table, because a hand-named journal entry also matches the
    broader `.codeyam/journal` row, and letting the table win would swap the
    journal recovery (`journal-show` / `journal-commit-message`) for the
    table's `journal-find` — the wrong command for a commit body.

    Before the write exclusion, because the canonical failure WRITES: it reads
    a journal entry and writes the commit body out. When that output path is a
    variable rather than a literal, `write_targets` reports it opaque, and an
    exclusion applied first would suppress the block on precisely the shape
    the guard exists for. The exclusion protects the sanctioned scenario
    write, which is a `.codeyam/scenarios/` write — never a parse of the
    command-output tee, never a regex carved out of the harness's own capture
    of one, and never a commit body built from an eyeballed timestamp. No
    blocking case has a reading under which the result is trustworthy,
    whatever else the command does with it.

    Pure and side-effect free — the verdict is separated from the message
    that reports it so the mapping is assertable without going through
    message text, exactly as `matching_inspector` is.

    Heredoc bodies are elided on the same terms every other guard elides
    them: `elide_heredoc_bodies` keeps an EXECUTING body (`python3 - <<'EOF'`
    is a program) and drops a DATA one, so a commit message that quotes a
    `json.load(...)` line as prose — this feature's own plan file does — is
    not read as a parse of anything.

    Only the pipelines that could feed the parse are judged
    (`without_standalone_inspections`): an `ls`/`grep` of a store elsewhere in
    the same compound is co-occurrence, which never refuses — and so never
    counts toward the recurring-guardrail ordinal either."""
    command = elide_heredoc_bodies(command)
    if is_inspector_invocation(command):
        return None
    if not parses_json(command):
        return None
    command = without_standalone_inspections(command)
    if parses_command_output_transcript(command):
        return ("command-output", _COMMAND_OUTPUT_STORE, None)
    if parses_harness_tool_result(command):
        return ("harness-tool-result", _HARNESS_TOOL_RESULTS_STORE, None)
    if _HAND_NAMED_JOURNAL_ENTRY.search(command):
        return ("journal-entry", _JOURNAL_ENTRIES_STORE, None)
    if writes_into_codeyam(command):
        return None
    # A store that is only mentioned — a search needle, a printed string — is
    # not what the parse reads (`store_in_access_position`).
    matched = accessed_inspector(command)
    if not matched:
        return None
    store, inspector = matched
    return ("inspectable", store, inspector)


# One named scenario file: `.codeyam/scenarios/<slug>.json`. The slug class
# excludes `/` and `*`, so a glob over the directory never reads as a slug.
_SCENARIO_FILE_SLUG = re.compile(r"\.codeyam/scenarios/([A-Za-z0-9_.-]+?)\.json")

# A walk over every scenario file rather than a read of one.
_SCENARIO_WALK = re.compile(r"scenarios/\*|\bglob\b|listdir|scandir|iterdir|\bos\.walk\b")


def scenarios_read_recovery(command):
    """The exact recovery for a refused parse of `.codeyam/scenarios`, chosen
    by what the parse was doing, or None when its shape is not one of the two
    observed ones.

    Sessions hand-parsed scenario files for two things: a search across every
    scenario for one holding some state (a loop over `*.json`), and a read of
    one scenario's `props` (to inspect it or copy it into a new scenario).
    Each has its own command; naming the generic `scenarios / scenario-explain`
    pair left the agent to discover the flag, which is the guess the
    hand-parse was."""
    if _SCENARIO_WALK.search(command):
        return (
            f"search props across every scenario instead: "
            f"`{cli_command()} editor scenarios --props-match <json-pointer>=<json> "
            f"--format slugs` (e.g. `--props-match /sim/day=28`), then read a "
            f"match's props with `{cli_command()} editor scenario-explain <slug> "
            f"--props`."
        )
    if "props" in command:
        found = _SCENARIO_FILE_SLUG.search(command)
        slug = found.group(1) if found else "<slug>"
        return (
            f"print the props directly: `{cli_command()} editor scenario-explain "
            f"{slug} --props` (one pretty JSON document; add a JSON Pointer such "
            f"as `--props /sim` for one sub-tree). To start a new scenario from "
            f"this one, register it with `\"basedOn\": \"{slug}\"` — it inherits "
            f"componentName, scenarioType, dimensions, clock and props."
        )
    return None


def scripted_state_read_refusal(kind, store=None, inspector=None, command=""):
    """The `(reason, next_action)` pair for a refused scripted state read.

    Branches on the KIND, not the store, because the blocking cases fail for
    unrelated reasons and want unrelated recoveries — one names the store's
    own query command, one re-runs the original command with a different
    flag, one points at a document already on disk, and one swaps to a command
    that resolves the entry itself.

    The `inspectable` recovery names the SPECIFIC command for `store`, taken
    from `_INSPECTOR_BY_STORE`. That command is the fact the agent was
    missing; a generic "use the query commands" pointer leaves it to guess
    which one, which is the guess the hand-parse was. For the scenarios store
    the refused `command` narrows it further — see
    `scenarios_read_recovery`."""
    if kind == "inspectable":
        reason = (
            f"this hand-parses `{store}`, an internal codeyam state store whose "
            f"schema is internal and moves — so a parse that is right today "
            f"throws (`KeyError`, `'str' object has no attribute 'get'`) or "
            f"silently reads wrong the day the shape changes, and a guessed "
            f"path throws `FileNotFoundError` on a store that is absent."
        )
        specific = (
            scenarios_read_recovery(command) if store == ".codeyam/scenarios" else None
        )
        if specific:
            return (reason, specific)
        return (
            reason,
            f"ask the store's read-only query command instead: "
            f"`{cli_command()} editor {inspector}`. It reads the store through "
            f"the editor's own schema, so it stays right when the shape moves; "
            f"the read-only query surfaces among them emit ONE clean document "
            f"under `--format json`, rows always under `entries` with an "
            f"`entryType` saying whether they are objects or bare strings. Only "
            f"want to LOOK at the file? `cat`/`head`/`grep` of it are not "
            f"refused — this guard keys on the parse.",
        )
    if kind == "command-output":
        return (
            f"this parses `{_COMMAND_OUTPUT_STORE}/<cmd>.txt`, which is a live "
            f"TEE of stdout AND stderr in arrival order. The JSON document sits "
            f"interleaved with narrative lines, so the file is not a JSON "
            f"document and no brace-matcher or regex rescue can make it one — "
            f"one session wrote four successive brace-balancing heredocs "
            f"against it before giving up.",
            f"if you only need the VERDICT, read the sibling "
            f"`{_COMMAND_OUTPUT_STORE}/<cmd>.status.json` — one clean JSON "
            f"document carrying the same `status` the `CODEYAM_CMD_COMPLETE` "
            f"line does, already on disk. That read is NOT blocked and needs no "
            f"re-run, which matters when the original command was a `push`, a "
            f"`commit`, or a `session-finalize`. If you need the full document "
            f"instead, re-run the ORIGINAL command with `--format json` and "
            f"redirect stdout ALONE (`{cli_command()} editor <command> "
            f"--format json > report.json`). Under `--format json` the marker "
            f"lines move to stderr, the narrative falls silent, and terminal "
            f"output bounding is disabled, so the redirect is exact and "
            f"complete.",
        )
    if kind == "harness-tool-result":
        return (
            f"this carves a document out of a `tool-results/<id>.txt` file — "
            f"the HARNESS's own persisted capture of a command's terminal "
            f"output, saved because that output was too large to show inline. "
            f"It holds both streams in arrival order and is bounded for a "
            f"human reader, so it is not a JSON document: a brace-matcher or "
            f"an `rfind`/`re.search` over it either throws or silently returns "
            f"a FRAGMENT, and the fragment is the worse outcome because "
            f"nothing about it looks wrong.",
            f"read the document itself — it is almost certainly already on "
            f"disk and needs no re-run. Any `--format json` run of a wrapped "
            f"command also writes "
            f"`{_COMMAND_OUTPUT_STORE}/runs/<cmd>-<runId>.json`: the stdout "
            f"document ALONE, no stderr narrative, not terminal-bounded, and "
            f"keyed on the RUN so a later narrower re-run cannot clobber it. "
            f"The command named that exact path on its own "
            f"`CODEYAM_FULL_OUTPUT: … — PARSEABLE:` line, so `cat` what the "
            f"pointer printed. If you only need ONE finding rather than the "
            f"whole document, recompute it cheaply instead of mining a large "
            f"one: `{cli_command()} editor audit --only <INVARIANT_ID> "
            f"--format json` (pass `--only ?` to list the ids), or the "
            f"read-only query surface for the store in question "
            f"(`registry-query`, `evidence-query`, `glossary-list`, "
            f"`scenarios --format entries`, …), each of which emits one clean "
            f"document with its rows under `entries`.",
        )
    return (
        f"this builds on a journal entry named by a LITERAL timestamp. The "
        f"entry matching the active feature is not necessarily the one whose "
        f"filename was read off an `ls`, so this can silently land on another "
        f"feature's entry — you read that feature's fields believing they are "
        f"this one's, or you commit its description as this feature's body. "
        f"Either way the wrong entry is invisible in the result, which is why "
        f"the filename is not the selector and entry resolution exists.",
        f"pick by what you are doing with it — all three resolve the ACTIVE "
        f"feature's entry, so none of them needs a timestamp. TO READ THE ENTRY: "
        f"`{cli_command()} editor journal-show` prints its title, type, "
        f"description, and references; `--format json` emits the standard "
        f"query-surface envelope, so "
        f"`{cli_command()} editor journal-show --format json` parses with the "
        f"same `entries` key as every other read-only surface. TO BUILD THE "
        f"COMMIT: `{cli_command()} editor journal-commit-message` prints the "
        f"finished message on stdout and nothing else, so "
        f"`{cli_command()} editor journal-commit-message | git commit -F -` "
        f"needs no temp file; add `--trailer '<line>'` (repeatable) for "
        f"`Co-Authored-By:` / `Claude-Session:` lines. TO CHANGE THE ENTRY: "
        f"`{cli_command()} editor journal-update '<json>'` patches it — omit "
        f"`time` from the payload and it lands on the active feature's entry "
        f"rather than on whichever entry is newest. This is the one to reach "
        f"for instead of rewriting the JSON by hand: picking the wrong entry "
        f"on a WRITE overwrites another feature's record, where the same "
        f"mistake on a read merely misinforms you. All three take "
        f"`--entry <path>` to override the resolution deliberately, and all "
        f"three report on stderr which entry they chose and why.",
    )


def classify_write_target(file_path, project_dir):
    """How the slug gate should treat a Write/Edit target: `("outside", None)`,
    `("editor-state", rel)`, or `("code", rel)`.

    Two bugs of the same shape lived in the substring test this replaces.

    A path OUTSIDE the repository is not a code change at all, so the slug gate
    has nothing to say about it. It used to refuse one anyway: at
    `slug=commit`, `Write <scratchpad>/commit-msg.txt` exited 2 while
    `cat > <scratchpad>/commit-msg.txt <<'EOF'` — the same write, through the
    shell — was allowed. Agents took the second path and said so. That inverts
    the very property CLAUDE.md's scripted-rewrite ban exists to protect: a
    `Write` shows its content as a structured field in the transcript, a
    heredoc makes a reviewer reconstruct it from a shell string. The
    neighbouring rule already carves out temp paths and advertises it
    ("Writing to an untracked file, to /tmp, or to the scratchpad is
    unaffected"); this gate made that sentence false.

    And because the escape was a SUBSTRING (`"/.codeyam/" in file_path`), it
    keyed on a LEADING SLASH: `Write .codeyam/editor.json` was refused while
    `Write /x/.codeyam/editor.json` was allowed. Comparing a normalized
    repo-relative prefix is what makes the relative spelling — the one actually
    used — work.

    Repo-membership, not tracked-ness, is the predicate: a brand-new source
    file at a gate slug IS a code change."""
    rel = _repo_relative(file_path, project_dir)
    if rel is None:
        return ("outside", None)
    normalized = rel.replace("\\", "/")
    if normalized.startswith((".codeyam/", ".claude/")):
        return ("editor-state", normalized)
    return ("code", normalized)


def code_change_refusal(state, slug, code_change_slugs):
    """`(reason, next_action, reference)` for the `code-change` step refusal.
    One wording for every write route — an `Edit` / `Write` and a shell write
    are the same code change, so their refusals must not drift apart. Pure.

    The list of permitted slugs is REFERENCE, deliberately below both contract
    lines. Led with, it reads as a set to reason about — which is how this
    block came to be the most-retried one in the transcripts (four in a row at
    `backend-journal`). One named command reads as an instruction to follow,
    so the action is just that command; what it does is reference too."""
    allowed = ", ".join(sorted(code_change_slugs))
    return (
        f"This step ({_slug_label(state, slug)}) does not allow code changes.",
        f"run `{cli_command()} editor change`, then make this edit.",
        (
            f"`editor change` reopens the build loop: it MOVES the workflow "
            f"cursor back to the nearest earlier slug that permits edits and "
            f"prints the command to return here. Code changes are allowed at "
            f"slugs: {allowed}."
        ),
    )


def shell_write_step_target(command, project_dir, cwd, slug, code_change_slugs):
    """The repo source file a `Bash` command writes at a slug that does not
    allow code changes, else None.

    The `Edit` / `Write` step guard used to be the only one: VM-23 bca321fd at
    `ui-present` had two `Edit`s refused, then `cat >> <same file> <<'EOF'`
    went through, and said so. Whether code may change at a step cannot depend
    on which tool carries the write. A target counts when it resolves to a
    source-suffixed file inside the repo, outside the editor-state and cache
    directories. A log redirect (`> out.txt`), /tmp, the scratchpad and an
    unresolved target are never judged — the last fails open, as the rewrite
    guards do."""
    if not slug or not code_change_slugs or slug in code_change_slugs:
        return None
    start = session_start_directory(cwd, project_dir)
    written = [p for s in _rewrite_sources(command, project_dir, start) for p in s.explicit]
    for rel in eligible_pathspecs(written, project_dir):
        placement, normalized = classify_write_target(rel, project_dir)
        if placement == "code":
            return normalized
    return None


def gate_shell_write_step(
    project_dir, command, cwd, state, state_path, slug, code_change_slugs, call
):
    """Refuse (`block`, rule `code-change`) a `Bash` command that writes repo
    source at a slug that does not allow code changes; return otherwise. A
    paused merge or rebase is let through, the same escape the `Edit` /
    `Write` branch gives a conflict resolution."""
    target = shell_write_step_target(command, project_dir, cwd, slug, code_change_slugs)
    if not target or merge_in_progress(project_dir):
        return
    reason, next_action, reference = code_change_refusal(state, slug, code_change_slugs)
    block(
        project_dir,
        "code-change",
        reason,
        next_action,
        reference=reference,
        detail=f"{slug}\x00{target}",
        evidence=(
            f"{resolved_context(project_dir, state_path)}; this shell command "
            f"writes `{target}` INSIDE the repo; slug `{slug}` is not in "
            "codeChangeSlugs"
        ),
        call=call,
        refused_path=target,
    )


def preview_marker_state(marker_path, step):
    """`(preview_ok, observed)` for the preview gate — whether the marker at
    `marker_path` matches `step`, and a human-readable account of what was
    actually found there.

    The `observed` half is the point. The gate compares a marker step to the
    current step and used to name neither, so the only way to debug a refusal
    was to read this source — which is what agents did. The three not-ok
    states are genuinely different problems (never shown, corrupt, shown at a
    different step) and want different responses."""
    if not os.path.exists(marker_path):
        return (False, "file absent")
    try:
        with open(marker_path, "r") as f:
            marker = json.load(f)
    except Exception:
        return (False, "unreadable")
    found = marker.get("step")
    return (found == step, f"step {found!r}")


# The commands that WRITE the preview-shown marker, mirroring
# `preview_gate::marker_writing_command_sources`
# (crates/codeyam-editor/src/commands/editor/preview_gate.rs). Keep the two in
# agreement. Naming them turns "which command counts as showing a preview?"
# from a guess into a lookup — `recapture-stale` renders a preview and still
# writes no marker.
#
# `preview-verify` used to sit on that non-marking side and no longer does. It
# runs the same navigate+capture `preview` does and then asserts three gates
# over the result, so it was the STRONGEST evidence available that a preview
# had been shown while still leaving this gate shut — four sessions across four
# VMs each answered that by paying a redundant `preview` run whose only product
# was the marker. Anything moved between the two sides here must move in
# `marker_writing_command_sources` in the same change.
MARKER_WRITING_COMMANDS = (
    "preview",
    "preview-flow",
    "preview-html",
    "preview-interact",
    "preview-native",
    "preview-verify",
    "show-results",
)


def preview_required_next_action(observed, step, hint):
    """The `Next valid action:` text for a preview-gate refusal, routed by the
    discriminant [`preview_marker_state`] already returned.

    Its three not-ok states are different problems, and this gate used to emit
    ONE narrative for all of them: a pipe/SIGPIPE story that is provably not the
    cause on POSIX, where every marker-writing command runs under
    `run_with_liveness` (so it never sees EPIPE) and writes the marker before its
    first stdout write (pinned by `marker_is_written_before_any_stdout`). An
    agent hit it with an ABSENT marker, believed it, and copied the false
    diagnosis into its transcript. Each arm now describes the state it is in.

    The pipe warning survives only in the `unreadable` arm — a truncated marker
    is the one state where a severed write still explains the symptom, and
    `stream_capture` is `#[cfg(unix)]`, so a non-POSIX host can still reach it."""
    marking = ", ".join(f"`{c}`" for c in MARKER_WRITING_COMMANDS)
    if observed == "file absent":
        return (
            f"no preview has been shown at THIS step. The marker is cleared on "
            f"every `advance`, and only {marking} write it — `recapture-stale` "
            f"shows a preview but does NOT mark it. Run "
            f"`{hint}`, then call AskUserQuestion."
        )
    if observed == "unreadable":
        return (
            f"the marker exists but does not parse, so a write was cut short "
            f"mid-file. Check whether you piped `{hint}` into `head`/`tail`/"
            f"`grep`: that closes the pipe early and SIGPIPEs the command, so the "
            f"capture and the screenshots succeed but the marker write is lost. "
            f"Re-run it bare (no pipe)."
        )
    return (
        f"a preview was shown, but at a different step — the marker holds "
        f"{observed} and this is step {step}. Advancing clears it, so re-show it "
        f"HERE: run `{hint}`, then call AskUserQuestion."
    )


# ── unfinished-run detection ───────────────────────────────────────────
#
# Claude Code kills a hook that overruns its registered timeout and lets the
# call proceed — the guard fails OPEN, and nothing says so. On
# `editor-improvements-95` a heredoc machine-rewrote a tracked `.rs` file under
# heavy load; replaying it afterwards blocked it twice. A killed process cannot
# report its own death, so each run leaves a marker that only a deliberate
# verdict removes, and the NEXT run reports any marker whose run is gone.
#
# Coverage starts once `main` is running: a kill during interpreter start-up
# (before this module's first line executes) leaves no marker.

_INFLIGHT_DIR = os.path.join(".codeyam", "state", "pretool-hook-inflight")

# No live run outlasts its registered timeout (seconds, not minutes), so an
# older marker is unfinished whatever its pid says — which also covers a pid
# the OS has since handed to an unrelated process.
_INFLIGHT_STALE_SECS = 60

# The current run's marker, removed by `finish_run` on a deliberate exit.
_INFLIGHT_MARKER = None


def begin_run(project_dir, call, pid=None, now=None):
    """Write this run's in-flight marker; its path, or None when the state
    directory is unwritable (detection is best-effort and must never cost the
    call itself)."""
    pid = os.getpid() if pid is None else pid
    marker_dir = os.path.join(project_dir, _INFLIGHT_DIR)
    path = os.path.join(marker_dir, f"{pid}.json")
    record = {"pid": pid, "startedAt": time.time() if now is None else now, "call": call[:200]}
    try:
        os.makedirs(marker_dir, exist_ok=True)
        with open(path, "w") as f:
            json.dump(record, f)
    except OSError:
        return None
    return path


def finish_run(marker):
    """Remove `marker` — this run reached a verdict."""
    if marker:
        try:
            os.remove(marker)
        except OSError:
            pass


def _pid_alive(pid):
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    except OSError:
        return True
    return True


def collect_unfinished_runs(project_dir, own_pid, now=None, pid_alive=_pid_alive):
    """The records of earlier runs that never reached a verdict, oldest first,
    each removed as it is collected so it is reported exactly once.

    A marker whose pid is still alive and which is younger than
    `_INFLIGHT_STALE_SECS` belongs to a concurrent run (another pane, or a
    parallel tool call) and is left alone."""
    now = time.time() if now is None else now
    marker_dir = os.path.join(project_dir, _INFLIGHT_DIR)
    try:
        names = os.listdir(marker_dir)
    except OSError:
        return []
    found = []
    for name in names:
        path = os.path.join(marker_dir, name)
        try:
            with open(path) as f:
                record = json.load(f)
            pid = int(record["pid"])
            started = float(record["startedAt"])
        except (OSError, ValueError, KeyError, TypeError):
            continue
        if pid == own_pid:
            continue
        if now - started < _INFLIGHT_STALE_SECS and pid_alive(pid):
            continue
        finish_run(path)
        found.append(record)
    return sorted(found, key=lambda r: r["startedAt"])


def unfinished_run_message(records, now):
    """The warning for `records`, or "" when there are none. Pure."""
    if not records:
        return ""
    lines = [
        f"WARNING: the PreToolUse guard did not finish for {len(records)} earlier "
        f"tool call(s) — it was killed (most likely by the hook's timeout under "
        f"load) or it crashed, so each call below ran WITHOUT being checked by "
        f"any guardrail:"
    ]
    for record in records:
        ago = max(0, int(now - float(record.get("startedAt", now))))
        lines.append(f"  - {ago}s ago: {record.get('call', '?')}")
    lines.append(
        "If one of them wrote tracked source with a script, inspect it with "
        "`git diff` and redo the change with the Edit tool."
    )
    return "\n".join(lines)


def report_unfinished_runs(project_dir, call):
    """Report earlier unfinished runs, then mark this one in flight. Skipped
    under `--explain`, which must leave no trace."""
    global _INFLIGHT_MARKER
    if _EXPLAIN_MODE or os.name == "nt":
        # Windows: `os.kill(pid, 0)` sends CTRL_C_EVENT rather than probing.
        return
    global _UNFINISHED_WARNING
    now = time.time()
    _UNFINISHED_WARNING = unfinished_run_message(
        collect_unfinished_runs(project_dir, os.getpid(), now), now
    )
    _INFLIGHT_MARKER = begin_run(project_dir, call, now=now)


# Set by `report_unfinished_runs`; delivered by whichever verdict this run
# reaches — on stderr beside a refusal (exit 2, which Claude reads), or as
# `additionalContext` on an allow, because stderr on an exit-0 PreToolUse hook
# reaches only the debug log and the warning would vanish exactly when the
# current call is harmless.
_UNFINISHED_WARNING = ""

# Pointers emitted mid-`main` that do NOT end the run (the inspector nudge),
# delivered by whichever verdict the run reaches, the same way as
# `_UNFINISHED_WARNING`. Printing them to stderr on the spot lost them
# whenever the run then ended on an allow.
_PENDING_CONTEXT = []


# The rewritten tool input an allow hands back as `updatedInput`, or None.
# Set by `rewrite_bash_command`, the hook's only rewrite so far.
_UPDATED_INPUT = None


def rewrite_bash_command(tool_input, command):
    """Swap `command` into the in-flight Bash call.

    `tool_input` is mutated in place so every gate after the rewrite judges
    the command that will actually run. The same input is recorded for the
    allow to return as `updatedInput`."""
    global _UPDATED_INPUT
    tool_input["command"] = command
    _UPDATED_INPUT = dict(tool_input)


def rewrite_windowed_handoff(event, tool_input, command, live):
    """Strip the refused live window `live` (a `(subcommand, idiom)` pair) out
    of `command` and swap the result into the call, when the harness applies
    a rewrite and the rewrite is safe. True when it did, so the caller skips
    the refusal; False leaves the call untouched for the refusal to judge."""
    if not harness_applies_updated_input(event):
        return False
    rewritten = dewindowed_live_handoff(command)
    if not rewritten:
        return False
    rewrite_bash_command(tool_input, rewritten)
    notice("windowed-handoff-rewrite", rewritten_handoff_notice(*live))
    return True


# What makes zsh run the bash agents write: unquoted `$F` splits on IFS, and an
# unmatched glob passes through literally instead of aborting the command.
# `2>/dev/null` and `;` (not `&&`) keep a mis-detected bash running the command.
ZSH_COMPAT_PREFIX = "setopt SH_WORD_SPLIT NO_NOMATCH 2>/dev/null; "

# A leading `setopt` already naming either option — the agent chose its own
# zsh semantics, so the call is left alone. zsh ignores case and underscores
# in option names, and `NO` negates, so match on the normalized word.
_ZSH_COMPAT_OPTION_WORDS = {"shwordsplit", "noshwordsplit", "nomatch", "nonomatch"}

# Set in `main` for a Bash call on a harness that applies `updatedInput`; the
# allow verdict prefixes the command that will run. Never set for a refusal.
_ZSH_COMPAT_TOOL_INPUT = None


def zsh_compat_command(command, shell, os_name, opt_out):
    """`command` prefixed so zsh runs it with bash word-splitting and glob
    semantics, or None when the prefix does not apply: the shell is not zsh,
    the host is Windows, the user opted out, the command is empty, or it
    already opens with a `setopt` touching either option. Pure.

    Stack assumption: none — this is about the agent's shell, not the
    project's stack, so it holds for every project type."""
    if opt_out or os_name == "nt" or not command or not command.strip():
        return None
    if os.path.basename((shell or "").rstrip("/")) != "zsh":
        return None
    words = command.lstrip().split(None, 8)
    if words and words[0] == "setopt":
        named = {w.lower().replace("_", "").rstrip(";") for w in words[1:]}
        if named & _ZSH_COMPAT_OPTION_WORDS:
            return None
    return ZSH_COMPAT_PREFIX + command


def zsh_compat_opted_out(env):
    """True when `CODEYAM_ZSH_BASH_COMPAT=0` asks for raw zsh. Pure."""
    return (env.get("CODEYAM_ZSH_BASH_COMPAT") or "").strip() == "0"


def apply_zsh_compat():
    """Prefix the allowed Bash call for zsh, composed over any earlier rewrite
    (the de-windowed hand-off), so the prefix is outermost. Runs on the allow
    path only, after every gate judged the original command."""
    global _UPDATED_INPUT
    if _ZSH_COMPAT_TOOL_INPUT is None:
        return
    base = _UPDATED_INPUT if _UPDATED_INPUT is not None else _ZSH_COMPAT_TOOL_INPUT
    prefixed = zsh_compat_command(
        base.get("command", ""),
        os.environ.get("SHELL", ""),
        os.name,
        zsh_compat_opted_out(os.environ),
    )
    if prefixed is None:
        return
    _UPDATED_INPUT = dict(base)
    _UPDATED_INPUT["command"] = prefixed


def allow_context_json(message, updated_input=None):
    """The stdout document that hands `message` to the model on an allowed
    call, plus `updated_input` as `updatedInput` when the call was rewritten.
    Carries no `permissionDecision`, so it grants nothing — the call, rewritten
    or not, still goes through the normal permission flow. Pure."""
    output = {"hookEventName": "PreToolUse"}
    if message:
        output["additionalContext"] = message
    if updated_input is not None:
        output["updatedInput"] = updated_input
    return json.dumps({"hookSpecificOutput": output})


def allow_context_message(parts):
    """Join the non-empty messages one verdict carries into a single body.

    A hook prints ONE stdout document, so a notice, a queued nudge, and the
    unfinished-run warning must share its `additionalContext` rather than each
    printing their own — two concatenated JSON documents parse as neither.
    Pure."""
    return "\n\n".join(part for part in parts if part)


def _deliver_context_on_allow(message=""):
    text = allow_context_message([message, *_PENDING_CONTEXT, _UNFINISHED_WARNING])
    if text or _UPDATED_INPUT is not None:
        print(allow_context_json(text, _UPDATED_INPUT))


def describe_call(tool_name, tool_input):
    """A short, stable identifier for the call being judged.

    Folded into the repeat fingerprint so two DIFFERENT calls refused under one
    rule are not reported as "this exact call was refused before" — six of the
    eleven block sites used to pass only the slug, so three distinct `grep -P`
    commands escalated to a 3x repeat notice that was simply false.

    For a file tool the PAYLOAD is part of the identity, not just the path.
    Without it every distinct `Edit` to one file under one slug fingerprinted
    identically: three different `README.md` edits issued as parallel calls in
    ONE assistant turn — the idiom CLAUDE.md prescribes — were refused as 1x,
    "ALREADY REFUSED (2x)", "(3x)", and because a repeat REPLACES the full
    refusal, the 2nd and 3rd never saw the explanation they needed. The
    payload is hashed rather than inlined so the fingerprint and the refusal
    log stay bounded however large the edit is."""
    if tool_name == "Bash":
        return f"Bash: {tool_input.get('command', '')}"
    file_path = tool_input.get("file_path", "")
    base = f"{tool_name}: {file_path}" if file_path else tool_name
    payload = {
        key: tool_input[key]
        for key in ("old_string", "new_string", "content", "edits", "replace_all")
        if key in tool_input
    }
    if not payload:
        return base
    digest = hashlib.sha256(
        json.dumps(payload, sort_keys=True, default=str).encode("utf-8")
    ).hexdigest()[:12]
    return f"{base} #{digest}"


# The head of a `wakeup-arm` token (`cyw1|<mode>|<step>|<epoch>`). The step
# hook's `_WAKEUP_TOKEN_RE` spells out the epoch too, because it must read a
# token exactly to judge it; here the question is only "was it armed through
# `wakeup-arm` at all", and an epoch typo is the step hook's to catch.
_WAKEUP_TOKEN_HEAD_RE = re.compile(r"\bcyw1\|[A-Za-z-]+\|\d{1,3}\|")


def schedule_wakeup_lacks_token(tool_input):
    """True when a `ScheduleWakeup` call would arm a wakeup the step hook can
    never judge stale: a prompt with no `wakeup-arm` token.

    A harness cannot cancel a scheduled wakeup, so a freehand one fires
    whether or not its work finished — on VM 13 one landed in the
    conversation a phase-boundary reset had just started, ahead of the resume
    prompt, and read as a live "resume step 9" instruction at step 15. Three
    shapes are not that and pass: `stop: true` (ends a loop, arms nothing), a
    slash command (a user-invoked `/loop` re-arming its own input), and the
    `<<autonomous-loop…>>` sentinels the runtime resolves itself."""
    if not isinstance(tool_input, dict) or tool_input.get("stop") is True:
        return False
    prompt = tool_input.get("prompt")
    if not isinstance(prompt, str) or not prompt.strip():
        return False
    stripped = prompt.strip()
    if stripped.startswith("/") or stripped.startswith("<<autonomous-loop"):
        return False
    return _WAKEUP_TOKEN_HEAD_RE.search(prompt) is None


def main():
    """Claude Code PreToolUse hook entry point: read the current
    editor step from `.codeyam/editor-step.json` and either allow or
    block the in-flight tool call based on the active step's rules."""
    global _EXPLAIN_MODE, _AWAITING_USER_PROJECT_DIR, _AWAITING_USER_QUESTIONS
    global _ZSH_COMPAT_TOOL_INPUT
    # Set from argv ONCE, before any rule runs, and never read from the
    # environment or the event — see `_EXPLAIN_MODE`.
    _EXPLAIN_MODE = explain_requested(sys.argv[1:])

    project_dir = os.environ.get("CLAUDE_PROJECT_DIR", os.getcwd())

    # Read the tool use event from stdin
    event = read_event()
    if event is None:
        allow("no parseable PreToolUse event on stdin")

    tool_name = event.get("tool_name", "")
    tool_input = event.get("tool_input", {})
    if tool_name == "AskUserQuestion":
        # Ahead of the editor-mode exits below — see `record_awaiting_user`.
        _AWAITING_USER_PROJECT_DIR = project_dir
        _AWAITING_USER_QUESTIONS = tool_input.get("questions") or []
    if tool_name == "Bash" and harness_applies_updated_input(event):
        # The original input: a later in-place rewrite mutates this same dict.
        _ZSH_COMPAT_TOOL_INPUT = tool_input
    call = describe_call(tool_name, tool_input)
    report_unfinished_runs(project_dir, call)

    # Let `advance` see how large the conversation is before it arms a
    # phase-boundary reset. Never decides the call.
    if tool_name == "Bash":
        record_advance_transcript(
            project_dir,
            tool_input.get("command", ""),
            event.get("transcript_path"),
            os.environ.get("CODEYAM_EDITOR_SESSION_ID"),
        )

    # Scripted-source-rewrite guard. Unlike every other rule here this one is
    # neither step-scoped nor editor-mode-scoped — the ban on machine-rewriting
    # tracked source holds in every session — so it fires before the
    # `CODEYAM_EDITOR_ACTIVE` short-circuit below.
    if tool_name == "Bash":
        # The Bash tool's cwd persists between calls, so a `cd` in an EARLIER
        # call decides where this command's relative paths land.
        session_cwd = event.get("cwd")
        found, consulted, script = scripted_rewrite_details(
            tool_input.get("command", ""), project_dir, session_cwd
        )
        if found:
            rewrite_target, stage, stage_count, append_only, target_inferred = found
            reason, next_action = scripted_rewrite_refusal(
                rewrite_target, append_only, target_inferred, script,
                tool_input.get("command", ""), event.get("harness"),
            )
            evidence = resolved_context(project_dir, consulted)
            if session_start_directory(session_cwd, project_dir):
                evidence = f"{evidence}; session cwd {session_cwd}"
            compound = compound_stage_evidence(stage, stage_count)
            if compound:
                evidence = f"{evidence}; {compound}"
            block(
                project_dir,
                "scripted-rewrite",
                reason,
                next_action,
                detail=rewrite_target,
                evidence=evidence,
                call=call,
                refused_path=rewrite_target,
            )
        appended = untracked_source_append_target(
            tool_input.get("command", ""), project_dir, session_cwd
        )
        if appended:
            reason, next_action = untracked_source_append_refusal(
                appended, event.get("harness")
            )
            block(
                project_dir,
                "scripted-rewrite",
                reason,
                next_action,
                detail=appended,
                evidence=resolved_context(project_dir, "git ls-files"),
                call=call,
                refused_path=appended,
            )
        # Its non-blocking twin, same scope: a split into untracked files passes
        # the guard above, and is still a scripted move of tracked source.
        # The line-range shape is the exception: it is refused (see
        # `_LINE_RANGE_SPLIT_SHAPES`, and `_pipeline_carves_by_line_count` for
        # the head/tail count, which only the pipeline making the move earns).
        split = split_by_script_target(tool_input.get("command", ""), project_dir)
        if split:
            shape = line_range_split(tool_input.get("command", ""), split, project_dir)
            if shape:
                reason, next_action, evidence = line_range_split_refusal(*split, shape)
                block(
                    project_dir,
                    "split-by-script",
                    reason,
                    next_action,
                    detail=split[1],
                    evidence=evidence,
                    call=call,
                )
            notice("split-by-script", split_by_script_notice(*split))

    # A whole-file Write right after a scripted rewrite of that file was
    # refused. Same scope as the guard above (every session), so it sits before
    # the editor-mode short-circuit; a notice, so it never decides the call.
    if tool_name == "Write":
        after_refusal = write_after_scripted_refusal_target(tool_input, project_dir)
        if after_refusal:
            notice(
                "write-after-scripted-refusal",
                write_after_scripted_refusal_notice(
                    *after_refusal, harness=event.get("harness")
                ),
            )

    # An edit that would leave the editor config unparseable. Every session,
    # every harness: a broken `editor.json` stops the editor whoever wrote it.
    broken = editor_config_edit_parse_error(project_dir, tool_name, tool_input)
    if broken:
        rel, error, line_text = broken
        reason, next_action, evidence = editor_config_parse_refusal(
            rel, error, line_text, tool_name, event.get("harness")
        )
        block(
            project_dir,
            "editor-json-would-not-parse",
            reason,
            next_action,
            detail=rel,
            evidence=evidence,
            call=call,
        )

    # A hand edit whose only effect is on the glossary skip list. Every
    # session, every harness: the broken write record hurts whoever edited.
    if glossary_skip_hand_edit(project_dir, tool_name, tool_input):
        reason, next_action = glossary_skip_hand_edit_refusal(tool_name)
        block(
            project_dir,
            "editor-json-glossary-skip-hand-edit",
            reason,
            next_action,
            detail=".codeyam/editor.json",
            evidence="the edit's parsed result differs from the current file only under `audit.glossarySkip`",
            call=call,
        )

    # Preview-origin hand-write guard. Same scope as the guard above: a
    # half-applied origin switch breaks the preview in any session.
    if tool_name == "Bash":
        origin_target = preview_origin_hand_write_target(tool_input.get("command", ""))
        if origin_target:
            reason, next_action = preview_origin_hand_write_refusal(origin_target)
            block(
                project_dir,
                "preview-origin-hand-write",
                reason,
                next_action,
                detail=origin_target,
                call=call,
            )

    # Quality-setting approval forgery guard. Unscoped like the guard above: a
    # forged approval unlocks a locked gate in any session. It must sit before
    # the "always allow codeyam-editor editor" short-circuit further down.
    forged = forged_approval(tool_name, tool_input, quality_approval_forgery, _QUALITY_APPROVALS_LOG)
    if forged:
        reason, next_action = quality_approval_forgery_refusal(forged)
        block(
            project_dir,
            "quality-approval-forgery",
            reason,
            next_action,
            detail=forged,
            call=call,
        )

    # Acceptance-row approval forgery guard: the same shape, for the log that
    # unlocks an edit to a `required` row of the plan's acceptance table.
    forged = forged_approval(
        tool_name, tool_input, acceptance_approval_forgery, _ACCEPTANCE_APPROVALS_LOG
    )
    if forged:
        reason, next_action = acceptance_approval_forgery_refusal(forged)
        block(
            project_dir,
            "acceptance-approval-forgery",
            reason,
            next_action,
            detail=forged,
            call=call,
        )

    # Scripted state-read guard. Neither step-scoped nor editor-mode-scoped,
    # for the same reason as the guard above: a commit body carrying another
    # feature's description is just as wrong outside the editor workflow, and
    # a parse of the command-output tee is just as impossible. It also has to
    # fire before the "always allow codeyam-editor editor" short-circuit
    # further down, which would otherwise exit 0 and skip both verdicts.
    #
    # `inspector_nudge` — the softer, editor-mode-only pointer — is reached
    # much further down and never doubles up with this: `notice` and `block`
    # both exit, so a command judged here never reaches it.
    if tool_name == "Bash":
        state_read = scripted_state_read_target(tool_input.get("command", ""))
        if state_read:
            kind, store, inspector = state_read
            reason, next_action = scripted_state_read_refusal(
                kind, store, inspector, command=tool_input.get("command", "")
            )
            block(
                project_dir,
                "scripted-state-read",
                reason,
                next_action,
                detail=store,
                evidence=(
                    f"the command parses JSON (`json.load`/`JSON.parse`/`jq`) and "
                    f"names `{store}`; no `.codeyam/` write construct present, so "
                    f"this is a read"
                ),
                call=call,
            )

    # Piped-gating-command guard. Neither step-scoped nor editor-mode-scoped,
    # for the same reason as the guard above: the rule holds in every session.
    # It also has to fire before the "always allow codeyam-editor editor"
    # short-circuit further down, which would otherwise exit 0 silently and
    # skip the pointer.
    #
    # This is an ADVISORY now, not a refusal. Every gating subcommand runs
    # inside the liveness bracket, which makes a pipe cost the terminal display
    # and the shell exit code — both recoverable from the two sidecars the
    # notice names — instead of costing the command. Where the bracket's capture
    # does not exist, the original harms are all still live and so is the block.
    #
    # A pipe that WINDOWS a live hand-off (`advance | head`) is not advised
    # here: the windowed-handoff guard below refuses it, and that pipe costs
    # instructions, not just an exit code — the advisory would only be noise
    # beside the refusal. The notice itself falls through (see `notice`), so
    # every gate below still judges the call.
    if tool_name == "Bash":
        command = tool_input.get("command", "")
        piped = piped_gating_command(command)
        if piped and refused_live_handoff(command):
            piped = None
        if piped:
            if not _capture_available():
                block(
                    project_dir,
                    "piped-gating-command",
                    f"this pipes `{cli_command()} editor {piped}` into a filter "
                    f"on a host with no stream capture, so the command writes "
                    f"straight to your pipe. A filter that stops reading kills "
                    f"it mid-run, and there is no transcript or status document "
                    f"to recover the output or the verdict from.",
                    f"run it BARE and read the verdict off its own terminal line "
                    f"(`CODEYAM_VERIFY_BUILD: PASS|FAIL`, the "
                    f"`CODEYAM_CMD_COMPLETE` `status`). `| tee out.txt` is the "
                    f"one filter that costs nothing.",
                    detail=piped,
                    evidence=(
                        f"`{piped}` is in the gating-subcommand set; "
                        f"os.name={os.name!r} has no `#[cfg(unix)]` stream "
                        f"capture; `| tee` not present"
                    ),
                    call=call,
                )
            if claim_pipe_notice(event.get("session_id", ""), piped):
                notice("piped-gating-command", piped_gating_notice(piped))
        # Same severity, same reason: a compound that chains a gating command
        # anywhere but last reports a status the caller cannot attribute. One
        # advisory per call: the piped one already names the status read.
        compound = None if piped else compound_gating_command(command)
        if compound and not refused_live_handoff(command):
            notice("compound-gating-command", compound_gating_notice(*compound))

    # Capture-and-attest guard. Not step-scoped: `demo-attest` is only ever
    # meaningful after looking at the frame, in any session.
    if tool_name == "Bash":
        capture = capture_and_attest_command(tool_input.get("command", ""))
        if capture:
            block(
                project_dir,
                "capture-and-attest",
                f"this runs `{cli_command()} editor {capture}` and `demo-attest` "
                f"in ONE command, so the attestation is written before you could "
                f"have looked at the frame the capture produces. `--observed` must "
                f"describe what you saw, not what you expect.",
                f"run `{cli_command()} editor {capture} …` on its own, open the "
                f"frame it prints (under `.codeyam/run/captures/`) with your "
                f"file-read tool, then run `{cli_command()} editor demo-attest` "
                f"as a separate command describing what the frame shows.",
                detail=capture,
                evidence=f"one Bash command runs both `{capture}` and `demo-attest`",
                call=call,
            )

    # Recursive-delete guard. Neither step-scoped nor editor-mode-scoped, for
    # the same reason as the two above: `rm -rf` over tracked files is a loss in
    # any session, and the damage does not surface until a later `git status`.
    if tool_name == "Bash":
        deletion = tracked_recursive_rm(tool_input.get("command", ""), project_dir)
        if deletion:
            target, tracked_count = deletion
            reason, next_action = recursive_rm_refusal(target, tracked_count)
            block(
                project_dir,
                "recursive-delete",
                reason,
                next_action,
                detail=target,
                evidence=(
                    f"{resolved_context(project_dir, 'git ls-files')}; "
                    + (
                        "segment could not be tokenized"
                        if tracked_count is None
                        else f"`git ls-files -- {target}` reports {tracked_count} tracked file(s)"
                    )
                ),
                call=call,
            )

    # Windowed hand-off read guard. Neither step-scoped nor editor-mode-scoped,
    # for the same reason as the guards above: a half-read hand-off is just as
    # wrong outside the editor workflow, and drops its instructions just as
    # silently there.
    #
    # Placed after `recursive-delete` and before `self-matching-pgrep`: a
    # refusal about destroying something must never be displaced by one about a
    # read, and an advisory about a command that merely will not finish must
    # never displace this one.
    #
    # The `Read`-tool half lives HERE rather than beside the read-only allow
    # further down, and that is forced rather than preferred: the
    # `Read`/`Glob`/`Grep` allow-branch sits after the `CODEYAM_EDITOR_ACTIVE`
    # short-circuit, so a guard that must pre-empt it cannot live below it.
    if tool_name == "Bash":
        command = tool_input.get("command", "")
        offender = handoff_refusal_offender(command)
        offender = f"; {offender}" if offender else ""
        idiom = windowed_handoff_read(command)
        if idiom:
            reason, next_action = windowed_handoff_read_refusal(
                idiom, collateral=handoff_refusal_collateral(command)
            )
            block(
                project_dir,
                "windowed-handoff-read",
                reason,
                next_action,
                detail=idiom,
                evidence=(
                    f"the command names a hand-off file in a read position and "
                    f"truncates it with `{idiom}`; a whole-file `cat`, a `grep`, "
                    f"and a `wc -l` of the same path are not matched{offender}"
                ),
                call=call,
            )
        live = refused_live_handoff(command)
        # On Claude Code the window is stripped instead of refused, and every
        # gate below judges the rewritten command. See `dewindowed_live_handoff`.
        if live and rewrite_windowed_handoff(event, tool_input, command, live):
            live = None
        if live:
            subcommand, idiom = live
            reason, next_action = windowed_handoff_read_refusal(
                idiom,
                subcommand=subcommand,
                collateral=handoff_refusal_collateral(command),
            )
            block(
                project_dir,
                "windowed-handoff-read",
                reason,
                next_action,
                detail=idiom,
                evidence=(
                    f"the command pipes the live output of `editor {subcommand}` "
                    f"into `{idiom}`; a bare run and a pipe into `grep` are not "
                    f"matched{offender}"
                ),
                call=call,
            )
        # A windowed `--section` answer runs, with a pointer: see
        # `refused_live_handoff` for why it is not refused.
        section_idiom = windowed_section_answer(command)
        if section_idiom:
            notice("windowed-section-read", windowed_section_notice(section_idiom))

    # A `Read` of the hand-off carrying NEITHER key is a whole-file read and
    # stays allowed — it is one of the two complete alternatives the refusal
    # points at.
    if tool_name == "Read":
        idiom = windowed_handoff_read_tool(tool_input)
        if idiom:
            reason, next_action = windowed_handoff_read_refusal(idiom)
            block(
                project_dir,
                "windowed-handoff-read",
                reason,
                next_action,
                detail=idiom,
                evidence=(
                    f"Read targets `{tool_input.get('file_path')}` with "
                    f"offset={tool_input.get('offset')!r} limit={tool_input.get('limit')!r}; "
                    f"the same Read carrying neither key is a whole-file read and is allowed"
                ),
                call=call,
            )

    # Self-matching-pgrep guard. Neither step-scoped nor editor-mode-scoped,
    # for the same reason as the guards above: a wait loop that polls for its
    # own argv hangs in any session, and it hangs silently — an agent inside
    # one has no turn left in which to notice.
    #
    # It sits LAST among the unscoped guards deliberately. `notice` exits 0, so
    # whichever verdict fires first is the only one emitted, and an advisory
    # about a command that merely will not finish must never displace a refusal
    # about a command that destroys something.
    #
    # Which is why the self-matching KILL is a refusal and runs first: it is
    # the destroying form of the same mistake, and the loop notice used to fire
    # on it instead — misdescribing a kill as a poll, beside a call that then
    # killed its own shell.
    if tool_name == "Bash":
        kill_pattern = self_matching_kill(tool_input.get("command", ""))
        if kill_pattern:
            reason, next_action = self_matching_kill_refusal(kill_pattern)
            block(
                project_dir,
                "self-matching-kill",
                reason,
                next_action,
                detail=kill_pattern,
                evidence=(
                    f"the command kills by the full-argv pattern {kill_pattern!r}, "
                    f"and that pattern matches the command's own text; `-x`, the "
                    f"bracket form, and a `$$` exclusion are not matched"
                ),
                call=call,
            )
        pgrep_pattern = self_matching_pgrep_loop(tool_input.get("command", ""))
        if pgrep_pattern:
            notice("self-matching-pgrep", self_matching_pgrep_notice(pgrep_pattern))
        # The pgrep notice above is queued first, so a loop that is both rides
        # out on the unbounded-poll refusal naming both.
        _unbounded_poll_guard(project_dir, tool_input, call)

        refusal = prototype_git_refusal(
            project_dir,
            tool_input.get("command", ""),
            session_start_directory(event.get("cwd"), project_dir),
        )
        if refusal:
            rule, reason, evidence = refusal
            block(
                project_dir,
                rule,
                reason,
                "leave committing to Build — click \"Finish and Formalize in Build\" (or run "
                "`codeyam-editor editor launch-plan <slug>` for the plan it wrote), and the "
                "cycle commits these changes after its tests. If this change must ship "
                "outside the workflow, run `codeyam-editor editor commit --out-of-workflow "
                '-m "<msg>"`, which runs the test-cache gate before committing.',
                reference="Plan-file commits (.codeyam/plans/*.md) and plan-only pushes are "
                "allowed during a prototype.",
                evidence=evidence,
                call=call,
            )

        pull_refusal = raw_pull_refusal(
            project_dir,
            tool_input.get("command", ""),
            session_start_directory(event.get("cwd"), project_dir),
        )
        if pull_refusal:
            dirty, verb = pull_refusal
            shown = summarize_paths(dirty)
            block(
                project_dir,
                "raw-git-pull",
                f"`git {verb}` stops on codeyam's own uncommitted state ({shown}) and "
                "leaves it for you to clean up.",
                "run `codeyam-editor editor pull` instead (add `--ff-only`, or "
                "`<remote> <branch>`, as you would for git). It commits codeyam's state as "
                "one `chore: update codeyam state` commit, then pulls.",
                evidence=f"`git {verb}` is in command position; `git status` shows "
                f"{len(dirty)} modified tracked .codeyam/ path(s)",
                call=call,
            )

    # Every remaining rule is a workflow-step gate — only enforce in editor mode
    if not os.environ.get("CODEYAM_EDITOR_ACTIVE"):
        allow("CODEYAM_EDITOR_ACTIVE unset — step gates do not apply")

    state_path = os.path.join(project_dir, ".codeyam", "editor-step.json")

    # No state file = not in editor mode, allow everything
    if not os.path.exists(state_path):
        allow(f"no step state at {state_path} — not in editor mode")

    try:
        with open(state_path, "r") as f:
            state = json.load(f)
    except (json.JSONDecodeError, IOError):
        allow(f"step state at {state_path} is unreadable — degrading to allow")

    step = state.get("step", 0)
    slug = state.get("slug") or ""

    if not step:
        allow(f"step state at {state_path} carries no step number")

    # The selected plan's acceptance table is fixed for the cycle building it.
    selected_plan = state.get("selectedPlan") if isinstance(state, dict) else None
    acceptance_target = acceptance_table_edit_target(
        project_dir, selected_plan, tool_name, tool_input, slug
    )
    if acceptance_target:
        block(
            project_dir,
            "plan-acceptance-values-edit",
            "this edit weakens a `required` row of the `## Acceptance Values` table of "
            f"the plan this cycle is building (`{acceptance_target}`): it moves the row's "
            "value or bound, loosens its tolerance, lowers its level, or deletes it. A "
            "`required` value is one the plan says is wrong if missed; moving it to match "
            "the code is the drift the review gate exists to catch. Formatting, `target` "
            "and `advisory` rows, and raising a level are all allowed.",
            acceptance_edit_next_action(project_dir, selected_plan),
            detail=acceptance_target,
            evidence=f"{resolved_context(project_dir, state_path)}; workflow at step {step}",
            call=call,
        )

    if tool_name == "ScheduleWakeup":
        prompt = tool_input.get("prompt")
        if schedule_wakeup_lacks_token(tool_input):
            block(
                project_dir,
                "tokenless-wakeup",
                "this wakeup carries no `cyw1|…` token, so if it fires after the "
                "workflow has moved on (or into the conversation a phase-boundary "
                "reset starts) nothing can tell it is stale, and it reads as a live "
                "instruction.",
                f"run `{cli_command()} editor wakeup-arm` (add `--task <task-id>` "
                "when it hedges a backgrounded command) and use the line it prints "
                "as this ScheduleWakeup's prompt.",
                detail=slug,
                evidence=(
                    f"{resolved_context(project_dir, state_path)}; workflow at step "
                    f"{step}; prompt is {len(prompt) if isinstance(prompt, str) else 0} "
                    "chars with no token"
                ),
                call=call,
            )
        allow("ScheduleWakeup carries a wakeup token, stops the loop, or re-arms a /loop")

    metadata = load_step_metadata(project_dir)
    mode, mode_table = resolve_mode_table(state, metadata)

    code_change_slugs = set(mode_table.get("codeChangeSlugs", []))
    commit_slugs = set(mode_table.get("commitSlugs", []))
    push_slugs = set(mode_table.get("pushSlugs", []))
    preview_required_slugs = set(mode_table.get("previewRequiredSlugs", []))
    test_run_slugs = set(mode_table.get("testRunSlugs", []))
    no_test_slugs = mode_table.get("noTestSlugs", {}) or {}

    # Always allow codeyam-editor commands. Match both the canonical
    # name and the local-dev wrapper so saved sessions emitted under
    # either spelling keep working after the canonical-name rollout.
    if tool_name == "Bash":
        command = tool_input.get("command", "")

        # Test-run gate. `testRunSlugs` is the per-mode set of slugs whose
        # phase declares a non-None test_scope — a slug NOT in it may not run
        # tests. This must fire BEFORE the "always allow codeyam-editor editor"
        # short-circuit below, because `codeyam-editor editor refresh-tests` is
        # itself a test run. Empty `testRunSlugs` (a stale v1/v2 cache) => no
        # gating, mirroring the `and commit_slugs` / `and push_slugs`
        # short-circuits below — a cache skew degrades to "allow", never "block
        # every test run".
        #
        # The MEMBERSHIP test is one line; wording the refusal is not, because
        # a blocked slug can be pre-Demo or post-hardening and the two need
        # opposite advice. `_test_run_block_message` reads that from the
        # `noTestSlugs` projection.
        #
        # An untokenizable command (None) is refused on the honest
        # unparseable reason rather than asserted to be a test run.
        #
        # Post-hardening slugs carve out ONE shape: a `--partition`- or
        # `--test`-narrowed `refresh-tests`, the recoveries a stale-partition
        # commit refusal and a red owed run name at exactly these slugs. At
        # push (`_FILE_NARROWED_SLUGS`) a `--file`-narrowed one is admitted
        # too: the deferred-commit push refusal's own recovery. At a
        # post-hardening slug that allows edits (the Review check-in) `--file`
        # and `--owed` runs are admitted too: leaving that step re-runs the
        # Extract TDD owed gate, whose refusal names exactly those runs, so
        # refusing them would leave its recovery unreachable.
        # Pre-Demo slugs get no carve-out.
        test_run = False
        post_hardening = (no_test_slugs.get(slug) or {}).get("kind") == "post-hardening"
        at_edit_slug = post_hardening and slug in code_change_slugs
        if slug and test_run_slugs and slug not in test_run_slugs:
            test_run = is_test_run_command(command, project_dir)
            if test_run and post_hardening and is_narrowed_refresh_only(
                command,
                project_dir,
                allow_file=at_edit_slug or slug in _FILE_NARROWED_SLUGS,
                allow_owed=at_edit_slug,
            ):
                test_run = False
        if test_run is None:
            refuse_unparseable(project_dir, command, call)
        if test_run:
            reason, next_action = _test_run_block_message(
                state,
                slug,
                no_test_slugs.get(slug),
                project_dir,
                at_edit_slug=at_edit_slug,
            )
            kind = (no_test_slugs.get(slug) or {}).get("kind") or "unclassified"
            block(
                project_dir,
                "test-run",
                reason,
                next_action,
                detail=slug,
                evidence=(
                    f"{resolved_context(project_dir, state_path)}; slug `{slug}` "
                    f"(kind {kind}) is not in testRunSlugs"
                ),
                call=call,
            )

        # Inspector nudge. Queued and then FALLEN THROUGH from — never
        # `sys.exit`ed on — so the command still runs and every gate below
        # still applies. The verdict the run reaches delivers it: as
        # `additionalContext` on an allow, beside the refusal on a block.
        nudge = inspector_nudge(command)
        if nudge:
            _PENDING_CONTEXT.append(nudge)
        deletion_nudge = build_output_deletion_nudge(command, project_dir)
        if deletion_nudge:
            _PENDING_CONTEXT.append(deletion_nudge)

        # BEFORE the editor-command allow: VM-23's append shared a command
        # with a `refresh-tests`.
        gate_shell_write_step(
            project_dir, command, event.get("cwd"), state, state_path, slug,
            code_change_slugs, call,
        )

        # Position-aware, unlike the substring test it replaces: a command that
        # merely MENTIONS the CLI — most of all inside a quoted commit message —
        # used to short-circuit the commit, push, code-change and PCRE gates
        # below. See `invokes_codeyam_editor`.
        if invokes_codeyam_editor(command):
            allow("runs a `codeyam-editor editor` subcommand")

    # Always allow reading
    if tool_name in ("Read", "Glob", "Grep", "WebFetch", "WebSearch", "Agent"):
        allow(f"{tool_name} is a read-only tool")

    # Always allow task management
    if tool_name in ("TaskCreate", "TaskUpdate", "TaskList", "TaskGet", "Skill", "ToolSearch"):
        allow(f"{tool_name} is workflow/task management")

    # Gate AskUserQuestion at preview-required slugs — require preview marker first
    if tool_name == "AskUserQuestion":
        gate_waived_check_in_question(project_dir, slug, call)
        if slug and slug in preview_required_slugs:
            marker_path = os.path.join(project_dir, ".codeyam", "preview-shown.json")
            preview_ok, observed = preview_marker_state(marker_path, step)

            if not preview_ok:
                hint = _preview_hint(mode, project_dir)
                block(
                    project_dir,
                    "preview-required",
                    f"This step ({_slug_label(state, slug)}) requires showing "
                    f"the live preview before asking the user for confirmation.",
                    preview_required_next_action(observed, step, hint),
                    detail=slug,
                    evidence=(
                        f"{resolved_context(project_dir, marker_path)}; marker "
                        f"holds {observed}, this step is {step}"
                    ),
                    call=call,
                )

        gate_question_copy(
            project_dir, event.get("session_id", ""), tool_input.get("questions") or [], call
        )
        allow("AskUserQuestion with the preview requirement satisfied and its copy checked")

    # Check Write/Edit to non-.codeyam files
    if tool_name in ("Write", "Edit"):
        file_path = tool_input.get("file_path", "")

        # `@import url(...)` in CSS is render-blocking and bypasses Next.js's
        # font pipeline. Webfonts belong in layout.tsx via next/font or a
        # <link rel="preconnect"> + <link href> — check BEFORE the .codeyam/
        # short-circuit so authored CSS is gated regardless of step.
        if file_path.endswith(".css"):
            content_str = tool_input.get("content", "") or tool_input.get("new_string", "")
            if "@import url" in content_str:
                block(
                    project_dir,
                    "css-import-url",
                    "`@import url(...)` in CSS is render-blocking and hurts LCP.",
                    "load the webfont via next/font in layout.tsx (or a "
                    "<link rel=\"preconnect\"> + <link href> pair), then re-apply "
                    "this edit without the `@import url(...)` line.",
                    detail=file_path,
                    evidence=f"`@import url` found in the {tool_name} payload for {file_path}",
                    call=call,
                )

        # A line-budgeted file is checked BEFORE the `.claude/` short-circuit
        # below, for the same reason the CSS rule is: the guarded file lives
        # under `.claude/`, so a gate placed after that short-circuit would never
        # fire on the one file it exists for. This is not step-scoped either —
        # the budget holds at every slug, editor mode or not.
        violation = line_budget_violation(tool_name, tool_input, project_dir)
        if violation:
            rel, limit, current, projected = violation
            reason, next_action = line_budget_refusal(rel, limit, current, projected)
            block(
                project_dir,
                "line-budget",
                reason,
                next_action,
                detail=rel,
                evidence=(
                    f"{resolved_context(project_dir, rel)}; budget {limit} lines, "
                    f"currently {current}, this edit makes it {projected}"
                ),
                call=call,
            )

        # Target-path model, replacing a pair of substring tests — see
        # `classify_write_target` for the two bugs that lived here.
        placement, normalized_target = classify_write_target(file_path, project_dir)
        if placement == "outside":
            allow(f"{file_path} resolves outside {project_dir} — not a code change")
        if placement == "editor-state":
            allow(f"{normalized_target} is editor state, writable at every slug")
        # Empty allowlist means the cache is missing/stale (e.g. a v1
        # cache after a binary downgrade) — degrade to "allow" rather
        # than brick the session. An empty `slug` means the state file
        # predates the slug field; the next `editor step` invocation
        # will migrate it, so degrade to "allow" rather than block on
        # an unmatchable allowlist.
        # Resolving a conflict is not authoring a feature. `pre-commit-sync`
        # starts a rebase and, on a genuine source conflict, prints a recovery
        # that reads "resolve each file, `git add` it, then `git rebase
        # --continue`" — which this gate then refused, wedging the very step
        # that printed it, with no in-band way out. The `git add` half already
        # carries exactly this escape (see merge_in_progress); the EDIT that
        # must precede it did not, so only half the recovery was reachable.
        # Scope is narrow: it opens only while a rebase/merge/cherry-pick is
        # PAUSED mid-operation, and `git commit` stays gated by its own slug
        # check regardless, so this cannot land a commit outside the commit
        # slug — it only lets an in-flight integration be finished.
        if (
            slug
            and code_change_slugs
            and slug not in code_change_slugs
            and not merge_in_progress(project_dir)
        ):
            reason, next_action, reference = code_change_refusal(
                state, slug, code_change_slugs
            )
            block(
                project_dir,
                "code-change",
                reason,
                next_action,
                reference=reference,
                detail=f"{slug}\x00{file_path}",
                evidence=(
                    f"{resolved_context(project_dir, state_path)}; target "
                    f"resolves to `{normalized_target}` INSIDE the repo; slug "
                    f"`{slug}` is not in codeChangeSlugs"
                ),
                call=call,
            )

    # Check Bash commands for git commit/push
    if tool_name == "Bash":
        command = tool_input.get("command", "")

        # `-P` (PCRE) is a GNU extension; BSD grep on macOS has no such flag.
        # This repo is developed on macOS laptops and run on Linux VMs, so the
        # rule is about PORTABILITY, not about the current host — it fires on
        # every platform, and the message must therefore stay true on every
        # platform. Do not reintroduce a claim about which OS is running: the
        # block previously asserted the host was macOS and fired inside Linux
        # containers, which teaches an agent to distrust the hook's other
        # explanations.
        #
        # The recovery names commands that run through Bash, because Bash is
        # the one tool every harness has. It used to prescribe "the Grep tool",
        # and the harness running the fleet exposes no such tool — the very next
        # call after the block failed with "No such tool available: Grep". A
        # harness search tool is mentioned only conditionally, never as the
        # sole next action.
        #
        # An untokenizable command is undecidable (None), not a match: it is
        # still refused, but on its own honest reason with its own fingerprint,
        # so it neither claims a PCRE flag it never saw nor inflates the
        # `grep-p` recurrence count.
        pcre = _uses_pcre_grep(command)
        if pcre is None:
            refuse_unparseable(project_dir, command, call)
        if pcre:
            block(
                project_dir,
                "grep-p",
                "`grep -P` (PCRE) is not portable — BSD grep on macOS has no "
                "`-P`, so a command written on a Linux VM fails on a "
                "developer's laptop. The rule applies on every platform.",
                "re-run it through Bash as `grep -E` with the pattern rewritten "
                "in POSIX extended syntax (e.g. `[0-9]` for `\\d`, `[[:space:]]` "
                "for `\\s`); when the pattern genuinely needs PCRE (lookarounds, "
                "lazy quantifiers), run ripgrep through Bash instead: "
                "`rg --pcre2 '<pattern>' <path>`. A harness-provided search "
                "tool also works, if this session has one.",
                evidence=f"a PCRE flag was found on a `grep` in command position in: {command}",
                call=call,
            )

        # Each of these three used to be a bare `"git <verb>" in command`
        # substring test, so a mere MENTION of the verb was refused —
        # `echo "remember to git commit later"` at a plan slug, and any commit
        # whose own message discussed committing. `invokes_git_subcommand`
        # asks whether the verb is what the command RUNS — and
        # `runs_git_outside_project` asks WHICH repository it runs in: the gate
        # guards this project's index, not a throwaway fixture repo.
        git_start = session_start_directory(event.get("cwd"), project_dir)
        if invokes_git_subcommand(command, "commit"):
            if (
                slug
                and commit_slugs
                and slug not in commit_slugs
                and not staged_paths_are_plans_only(project_dir)
                and not runs_git_outside_project(command, "commit", project_dir, git_start)
            ):
                allowed = ", ".join(sorted(commit_slugs))
                block(
                    project_dir,
                    "git-commit",
                    f"git commit is only allowed at slug(s): {allowed}. "
                    f"You are at {_slug_label(state, slug)}.",
                    "keep following the workflow — `codeyam-editor editor advance` "
                    f"until the {_commit_gate_phrase(commit_slugs)} slug, which commits for you. "
                    "If this commit genuinely belongs OUTSIDE the workflow (re-triggering a "
                    "stalled deploy, a release pass), advancing the whole workflow is not a "
                    "route to that goal — run `codeyam-editor editor commit --out-of-workflow "
                    '-m "<msg>"` instead (it never makes an empty commit). It runs the '
                    "static-check and test-cache gates itself before committing, and is the "
                    "gated replacement for `git commit --no-verify`, which skips every gate. "
                    "Committing the fix for a test this session claimed with `test-fix-claim "
                    "take`? Run `codeyam-editor editor commit --out-of-workflow --fixes "
                    "'<test>' -m \"fix: …\"` — allowed at any slug for a claimed test, it runs "
                    "only the static checks and returns the cursor — then `codeyam-editor "
                    "editor push --fix-only HEAD`. "
                    "To read what "
                    "a later slug requires without moving the workflow pointer, run "
                    "`codeyam-editor editor step --show --slug <slug>`.",
                    reference="Plan-file commits (.codeyam/plans/*.md) are allowed at any step.",
                    detail=slug,
                    evidence=(
                        f"{resolved_context(project_dir, state_path)}; "
                        f"{git_verb_evidence(command, 'commit')}; staged set is not plans-only"
                        f"{linked_worktree_evidence(command, 'commit', project_dir, git_start)}"
                    ),
                    call=call,
                )
        elif invokes_git_subcommand(command, "add"):
            if (
                slug
                and commit_slugs
                and slug not in commit_slugs
                and not git_add_paths_are_plans_only(command, project_dir)
                and not merge_in_progress(project_dir)
                and not runs_git_outside_project(command, "add", project_dir, git_start)
            ):
                allowed = ", ".join(sorted(commit_slugs))
                block(
                    project_dir,
                    "git-add",
                    f"git add is only allowed at slug(s): {allowed}. "
                    f"You are at {_slug_label(state, slug)}.",
                    f"leave staging to the workflow — the {_commit_gate_phrase(commit_slugs)} slug runs "
                    "`codeyam-editor editor stage-feature`, which stages this for you. "
                    "Staging the fix for a test this session claimed with `test-fix-claim "
                    "take`? Run `codeyam-editor editor commit --out-of-workflow --fixes "
                    "'<test>' --stage <path> -m \"fix: …\"` — it stages exactly those paths "
                    "and commits them — then `codeyam-editor editor push --fix-only HEAD`. "
                    "Out-of-workflow work that is not a claimed fix? Run `codeyam-editor "
                    "editor commit --out-of-workflow --stage <path> -m \"…\"`.",
                    reference="Plan-file commits (.codeyam/plans/*.md) are allowed at any step, "
                    "and `git add` is permitted while a rebase/merge — or pre-commit-sync's "
                    "re-apply of your parked work — is paused mid-operation.",
                    detail=slug,
                    evidence=(
                        f"{resolved_context(project_dir, state_path)}; "
                        f"{git_verb_evidence(command, 'add')}; paths are not plans-only; "
                        f"no rebase/merge is paused"
                    ),
                    call=call,
                )

        if invokes_git_subcommand(command, "push"):
            # A push from a scratch repository (`cd $S/repo && git push`,
            # `git -C /tmp/r push`) publishes nothing of this project's — VM 17
            # 3475dcbd was refused twice testing fetch flags in a throwaway repo.
            if (
                slug
                and push_slugs
                and slug not in push_slugs
                and not runs_git_outside_project(command, "push", project_dir, git_start)
            ):
                allowed = ", ".join(sorted(push_slugs))
                if unpushed_range_is_plan_only(project_dir):
                    next_action = (
                        "run `codeyam-editor editor push` — every unpushed commit is a plan "
                        "or state commit, and plan-only pushes are allowed at any step. It "
                        "skips the commit queue and handles a moved remote and a dirty tree, "
                        "which a raw `git push` does not."
                    )
                else:
                    next_action = (
                        "keep advancing to the `push` slug, which runs "
                        "`codeyam-editor editor push` with the queue held."
                    )
                block(
                    project_dir,
                    "git-push",
                    f"git push is only allowed at slug(s): {allowed}. "
                    f"You are at {_slug_label(state, slug)}.",
                    next_action,
                    detail=slug,
                    evidence=(
                        f"{resolved_context(project_dir, state_path)}; "
                        f"{git_verb_evidence(command, 'push')}; slug `{slug}` is not in pushSlugs"
                        f"{linked_worktree_evidence(command, 'push', project_dir, git_start)}"
                    ),
                    call=call,
                )

    # Allow everything else
    allow("no gate matched this call")


if __name__ == "__main__":
    # Every verdict exits through `allow` / `notice` / `block`, i.e. SystemExit;
    # only that path clears the in-flight marker. A kill or an uncaught
    # exception leaves it for the next run to report.
    try:
        main()
    except SystemExit:
        finish_run(_INFLIGHT_MARKER)
        raise
