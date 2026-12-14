"""
Subagent ("helper") recognition for the Antigravity (`agy`) hook shim.

A subagent the build agent starts with `invoke_subagent` is a full second
conversation inside the same `agy` process, and it receives every editor hook.
Unrecognised, it drove the parent's workflow (80c8-3, 2026-12-10: subagent
8728067d ran `advance` four times, `demo-skip`, `demo-attest`, and wrote the
context carry that forked the build), and its turn ends were posted as the
build's. This module recognises one and says what a helper may not do.

A conversation is a helper of `parent` when any of these holds:
  1. the parent's `invoke_subagent` result names it ("Created the following
     subagent: {"conversationId": …, "workspaceUris": […]}");
  2. its workspace is `…/antigravity-cli/worktrees/<parent>/subagent-…`;
  3. its transcript's first messages carry `sender=<parent>`.
Signal 1 races the child's own first events, so 2 and 3 are checked too.

The helper is recorded in `agent-conversations.json` (the conversation
record of `_antigravity_conversations.py`) as `parent` / `workspace` on its
entry. `crates/control-api/src/agent_conversations.rs` reads the same fields.
"""

import json
import os
import re
import subprocess

CREATED_MARKER = "Created the following subagent"

# Where agy puts a worktree subagent: the parent's conversation id names the
# directory, so the path alone says whose helper it is.
_WORKTREE_PATH = re.compile(r"antigravity-cli/worktrees/([^/]+)/subagent-[^/]+")
_SENDER = re.compile(r"sender=([0-9A-Za-z-]+)")

# Editor subcommands that move the build workflow. A bare number is the
# `editor <N>` shorthand for `editor step <N>`. Gated test runs
# (`refresh-tests`) are deliberately absent: a helper verifying its own work
# is the point of a helper.
HELPER_REFUSED_SUBCOMMANDS = (
    "step",
    "advance",
    "track-step",
    "demo-skip",
    "demo-attest",
    "feature-complete",
    "commit",
    "push",
    "pre-commit-sync",
    "session-checkpoint",
)

CONTEXT_CARRY = "context-carry.md"

_EDITOR_SUBCOMMAND = re.compile(
    r"""codeyam-editor(?:-dev)?["']?\s+editor\s+([A-Za-z0-9][A-Za-z0-9-]*)"""
)
# Shell shapes that write a file: a redirect, `tee`, a copy or a move.
_SHELL_WRITE = re.compile(r">|\btee\b|\bcp\b|\bmv\b")

# How many leading transcript lines are searched for the `sender=` of a
# helper's first message.
SENDER_SCAN_LINES = 40


def _strings_in(value):
    """Every string leaf of a JSON value, depth-first."""
    if isinstance(value, str):
        return [value]
    if isinstance(value, dict):
        return [s for v in value.values() for s in _strings_in(v)]
    if isinstance(value, list):
        return [s for v in value for s in _strings_in(v)]
    return []


def created_subagent(texts):
    """`(conversationId, workspace)` named by an `invoke_subagent` result in
    `texts`, or None. `workspace` is the first `workspaceUris` entry as a
    path (its `file://` scheme removed), or None when none is given."""
    decoder = json.JSONDecoder()
    for text in texts:
        at = text.find(CREATED_MARKER)
        if at < 0:
            continue
        brace = text.find("{", at)
        if brace < 0:
            continue
        try:
            doc, _ = decoder.raw_decode(text[brace:])
        except ValueError:
            continue
        child = doc.get("conversationId") if isinstance(doc, dict) else None
        if not isinstance(child, str) or not child:
            continue
        uris = doc.get("workspaceUris") or []
        workspace = uris[0] if uris and isinstance(uris[0], str) else None
        if workspace and workspace.startswith("file://"):
            workspace = workspace[len("file://"):]
        return child, workspace or None
    return None


def subagent_from_result(payload, result_keys):
    """The subagent an `invoke_subagent` PostToolUse created: read from the
    payload's result field when it carries one, else from the transcript
    entries after the newest `invoke_subagent` call."""
    call = payload.get("toolCall") or {}
    for source in (payload, call if isinstance(call, dict) else {}):
        for key in result_keys:
            found = created_subagent(_strings_in(source.get(key)))
            if found:
                return found
    return created_subagent(_transcript_after_call(payload.get("transcriptPath")))


def _transcript_after_call(path):
    """The text of the transcript entries from the newest `invoke_subagent`
    call on. Each JSONL entry contributes its string leaves, so a result
    quoted inside one (its quotes escaped on disk) decodes; a line that is
    not JSON contributes itself."""
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            lines = f.readlines()
    except (OSError, TypeError):
        return []
    for i in range(len(lines) - 1, -1, -1):
        if "invoke_subagent" in lines[i]:
            return [s for line in lines[i:] for s in _line_strings(line)]
    return []


def _line_strings(line):
    try:
        return _strings_in(json.loads(line))
    except ValueError:
        return [line]


def worktree_parent(workspace):
    """The parent conversation id a worktree subagent's path names, or None."""
    match = _WORKTREE_PATH.search((workspace or "").replace("\\", "/"))
    return match.group(1) if match else None


def sender_in_transcript(path, own_id):
    """The first `sender=<id>` in the head of `path` that is not `own_id`."""
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            for _, line in zip(range(SENDER_SCAN_LINES), f):
                for sender in _SENDER.findall(line):
                    if sender != own_id:
                        return sender
    except (OSError, TypeError):
        return None
    return None


def main_project_dir(workspace):
    """The project a worktree subagent's workspace belongs to: the directory
    holding the worktree's common `.git`. Any other workspace is returned
    unchanged, and so is a worktree git cannot answer for."""
    if not worktree_parent(workspace):
        return workspace
    try:
        result = subprocess.run(
            ["git", "-C", workspace, "rev-parse", "--path-format=absolute", "--git-common-dir"],
            capture_output=True,
            text=True,
            timeout=10,
        )
    except (OSError, subprocess.SubprocessError):
        return workspace
    common = result.stdout.strip()
    if result.returncode != 0 or not common:
        return workspace
    return os.path.dirname(common.rstrip("/"))


def _conversations(doc):
    conversations = doc.get("conversations")
    return conversations if isinstance(conversations, dict) else {}


def parent_of(doc, conversation_id):
    entry = _conversations(doc).get(conversation_id)
    parent = entry.get("parent") if isinstance(entry, dict) else None
    return parent if isinstance(parent, str) and parent else None


def record_helper(doc, child, parent, workspace, now):
    """`doc` with `child` recorded as `parent`'s helper. A helper that
    already claimed the workflow before it was recognised hands it back."""
    conversations = _conversations(doc)
    entry = dict(conversations.get(child) or {})
    entry["parent"] = parent
    if workspace:
        entry["workspace"] = workspace
    entry.setdefault("createdAt", now)
    entry.setdefault("lastEventAt", now)
    conversations[child] = entry
    doc["conversations"] = conversations
    if doc.get("workflowOwner") == child:
        doc["workflowOwner"] = parent
    return doc


def classify(doc, conversation_id, workspace, transcript_path, now):
    """`(doc, parent)`: the parent `conversation_id` is a helper of, or None.

    An unrecorded conversation is classified by its worktree path, then by
    the `sender=` of its first messages, and recorded when either names a
    conversation the record already knows.

    The path names one parent unambiguously, so it is read on every event.
    `sender=` is read only on a conversation's FIRST event: a parent's own
    transcript later carries its helpers' reports (`sender=<child>`), and
    reading it then would classify the parent as its child's helper."""
    parent = parent_of(doc, conversation_id)
    if parent:
        return doc, parent
    known = _conversations(doc)
    by_path = worktree_parent(workspace)
    if by_path and by_path != conversation_id and by_path in known:
        return record_helper(doc, conversation_id, by_path, workspace, now), by_path
    if conversation_id in known:
        return doc, None
    sender = sender_in_transcript(transcript_path, conversation_id)
    if sender and sender in known and parent_of(doc, sender) != conversation_id:
        return record_helper(doc, conversation_id, sender, None, now), sender
    return doc, None


def refused_action(tool_name, tool_input):
    """What a helper's tool call would do to the workflow, or None when it may
    run. `tool_name` is the Claude-shaped name."""
    path = tool_input.get("file_path") if isinstance(tool_input, dict) else None
    if tool_name in ("Write", "Edit") and isinstance(path, str) and path.endswith(CONTEXT_CARRY):
        return "a write to .codeyam/state/context-carry.md"
    command = tool_input.get("command") if isinstance(tool_input, dict) else None
    if tool_name != "Bash" or not isinstance(command, str):
        return None
    for match in _EDITOR_SUBCOMMAND.finditer(command):
        sub = match.group(1)
        if sub in HELPER_REFUSED_SUBCOMMANDS or sub.isdigit():
            return f"`codeyam-editor editor {sub}`"
    if CONTEXT_CARRY in command and _SHELL_WRITE.search(command):
        return "a write to .codeyam/state/context-carry.md"
    return None


def refusal_text(action, parent):
    return (
        f"BLOCKED: this conversation is a helper started by conversation {parent} "
        f"(invoke_subagent), and {action} moves the build's workflow, which only "
        "the parent conversation drives.\n"
        "Next valid action: finish the delegated task and report what you changed "
        f"back to the parent conversation ({parent}); it runs the workflow step."
    )


def helper_banner(parent):
    refused = ", ".join(HELPER_REFUSED_SUBCOMMANDS)
    return (
        f"CODEYAM HELPER: you are a subagent started by conversation {parent}. "
        "Do the task you were given and report back to it; it drives the build.\n"
        f"Do not run these editor commands (they move the workflow): {refused}, "
        "`editor <N>`, and do not write .codeyam/state/context-carry.md. "
        "Your edits go through the same guards as the parent's, and running "
        "tests to check your own work (refresh-tests) is fine."
    )


def worktree_notice(child, workspace):
    return (
        f"CODEYAM: the helper you started ({child}) works in a separate git worktree:\n"
        f"  {workspace}\n"
        "Its changes are NOT in the project until you bring them over. Review them with "
        f"`git -C {workspace} status` and `git -C {workspace} diff`, then apply them to "
        "the project with your edit tools. Do not commit in the worktree or merge its "
        "branch: those commits never passed a gate, and the push refuses them. "
        "Leaving this build step is refused while the worktree holds changes the "
        "project does not have."
    )


def note_created(doc, parent, created, project_dir, now):
    """`(doc, notice)` for the parent's `invoke_subagent` result `created`
    (`(child, workspace)`): the child recorded as `parent`'s helper, and the
    worktree notice for the parent when the child works outside the project
    (None otherwise)."""
    child, workspace = created
    outside = bool(workspace) and os.path.realpath(workspace) != os.path.realpath(project_dir)
    doc = record_helper(doc, child, parent, workspace if outside else None, now)
    return doc, worktree_notice(child, workspace) if outside else None


def _inject(text):
    return {"injectSteps": [{"systemMessage": {"systemMessage": text}}]}


def helper_answer(event, parent, tool_name, tool_input, first_invocation, run_pretool):
    """The shim's answer to a helper's `event`. A refused workflow move is
    denied; every other tool call goes through `run_pretool` (the edit
    guards). A first invocation gets the helper banner instead of the step
    context, and a `Stop` never reopens the turn."""
    if event == "PreToolUse":
        action = refused_action(tool_name, tool_input)
        if action:
            return {"decision": "deny", "reason": refusal_text(action, parent)}
        return run_pretool()
    if event in ("SessionStart", "PreInvocation") and first_invocation:
        return _inject(helper_banner(parent))
    return {}
