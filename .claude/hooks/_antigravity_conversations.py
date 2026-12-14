"""
Per-conversation bookkeeping for the Antigravity (`agy`) hook shim.

agy's `/clear` opens a NEW conversation inside the same `agy` process and
does not stop the old one. On simbiguity-1-1 (2026-12-09) the old
conversation kept taking model steps for two hours while the new one
re-entered the workflow, so two conversations drove one build. Every hook
event carries the `conversationId` it came from, so the shim records each
conversation here and the editor can tell them apart:

  .codeyam/state/agent-conversations.json
  {
    "conversations": {"<id>": {"turnOpen": bool, "lastEventAt": unix}},
    "activeConversation": "<id of the latest turn-opening PreInvocation>",
    "workflowOwner": "<id of the conversation driving the workflow>",
    "commands": [{"conversationId", "command", "at"}]   # newest last
  }

`crates/control-api/src/agent_conversations.rs` reads the same file; the
liveness window below must match its `LIVENESS_WINDOW_SECS`.

Exactly one conversation drives the workflow. The first to run a
workflow-driving editor command owns it; another conversation's
workflow command is refused while the owner is mid-turn (a turn opened by
`PreInvocation` and not yet closed by `Stop`, with an event inside the
window). An owner whose turn ended hands over at once: that is the
editor's own `/clear` + resume, and the user's hand-typed `/clear` +
`/codeyam-editor` at a boundary.

PostToolUse notices held for a conversation's next PreInvocation live in
`.codeyam/state/antigravity-pending-notices.json`, keyed by conversation, so
a notice for a conversation that is not on screen waits for it (after
`/resume`) instead of being discarded.
"""

import json
import os
import re

CONVERSATIONS_REL = os.path.join(".codeyam", "state", "agent-conversations.json")

# An open turn with no hook event for this long is a conversation that died
# mid-turn (agy killed, the machine slept); it no longer blocks a handover.
LIVENESS_WINDOW_SECS = 600

# Editor subcommands that move the build workflow. A bare number is the
# `editor <N>` shorthand for `editor step <N>`.
WORKFLOW_SUBCOMMANDS = ("step", "advance", "feature-complete", "commit", "push")

# Attribution rows kept, newest last: enough to find the conversation that
# launched any run still in flight.
MAX_COMMANDS = 50

_EDITOR_SUBCOMMAND = re.compile(
    r"""codeyam-editor(?:-dev)?["']?\s+editor\s+([A-Za-z0-9][A-Za-z0-9-]*)"""
)


def workflow_subcommand(command):
    """The workflow-driving editor subcommand `command` runs, or None."""
    for match in _EDITOR_SUBCOMMAND.finditer(command or ""):
        sub = match.group(1)
        if sub in WORKFLOW_SUBCOMMANDS or sub.isdigit():
            return sub
    return None


def read_doc(path):
    try:
        with open(path) as f:
            doc = json.load(f)
    except (OSError, ValueError):
        return {}
    return doc if isinstance(doc, dict) else {}


def _conversations(doc):
    conversations = doc.get("conversations")
    return conversations if isinstance(conversations, dict) else {}


def is_mid_turn(entry, now):
    """True while `entry`'s turn is open and it fired an event inside the
    liveness window."""
    if not isinstance(entry, dict) or not entry.get("turnOpen"):
        return False
    last = entry.get("lastEventAt")
    return isinstance(last, (int, float)) and now - last <= LIVENESS_WINDOW_SECS


def note_event(doc, event, conversation_id, now, command=None, first_invocation=False):
    """`doc` updated for one hook `event` from `conversation_id`.

    `first_invocation` marks a turn's first model invocation: a prompt was
    submitted, and prompts are only ever typed into the conversation on
    screen. A background conversation's later steps do not move it."""
    conversations = _conversations(doc)
    entry = dict(conversations.get(conversation_id) or {})
    entry["lastEventAt"] = now
    if event == "PreInvocation":
        entry["turnOpen"] = True
        if first_invocation:
            doc["activeConversation"] = conversation_id
    elif event == "Stop":
        entry["turnOpen"] = False
    elif event == "PreToolUse":
        # A tool call is inside a turn even when its PreInvocation was missed.
        entry["turnOpen"] = True
        if command:
            commands = [c for c in doc.get("commands") or [] if isinstance(c, dict)]
            commands.append({"conversationId": conversation_id, "command": command, "at": now})
            doc["commands"] = commands[-MAX_COMMANDS:]
    conversations[conversation_id] = entry
    doc["conversations"] = conversations
    return doc


def track(doc, event, conversation_id, now, command=None, first_invocation=False):
    """`(doc, refusal)` for one hook `event`: `doc` updated by `note_event`,
    and for a `PreToolUse` the `ownership_refusal` of its `command` (None
    when it may run)."""
    doc = note_event(doc, event, conversation_id, now, command, first_invocation)
    refusal = None
    if event == "PreToolUse":
        refusal = ownership_refusal(doc, conversation_id, command, now)
    return doc, refusal


def ownership_refusal(doc, conversation_id, command, now):
    """The refusal for `conversation_id` running `command`, or None.

    Claims the workflow for `conversation_id` (in `doc`) when the command
    drives it and no other conversation that owns it is mid-turn."""
    if not workflow_subcommand(command):
        return None
    owner = doc.get("workflowOwner")
    if (
        isinstance(owner, str)
        and owner
        and owner != conversation_id
        and is_mid_turn(_conversations(doc).get(owner), now)
    ):
        return refusal_text(owner, conversation_id)
    doc["workflowOwner"] = conversation_id
    return None


def refusal_text(owner, conversation_id):
    return (
        f"BLOCKED: agy conversation {owner} is driving this build and is still "
        f"mid-turn. This conversation ({conversation_id}) was opened by a "
        "`/clear`, which in agy starts a second conversation without stopping "
        "the first, so two conversations would drive one workflow.\n"
        f"Next valid action: type `/resume {owner}` to go back to the "
        "conversation driving the build, or stop that conversation's turn "
        "first (Esc in it) and re-run this command here."
    )


def notices_by_conversation(path):
    """The held-notice store as {conversationId: [notice, ...]}. The older
    single-conversation shape is read as one entry."""
    doc = read_doc(path)
    if "conversationId" in doc:
        doc = {"conversations": {doc.get("conversationId") or "": doc.get("notices") or []}}
    out = {}
    for conversation_id, notices in _conversations(doc).items():
        kept = [n for n in notices or [] if isinstance(n, str) and n]
        if kept:
            out[conversation_id] = kept
    return out


def hold_notice(path, conversation_id, text, write):
    """Append `text` to `conversation_id`'s held notices in the store at
    `path`, writing it with `write(path, doc)`."""
    held = notices_by_conversation(path)
    held[conversation_id] = held.get(conversation_id, []) + [text]
    write(path, {"conversations": held})


def take_notices(path, conversation_id, write):
    """`conversation_id`'s held notices, removed from the store. Other
    conversations' notices are kept: agy's `/clear` leaves the old
    conversation alive, and `/resume` brings it back to read them. The file
    goes once nothing is held."""
    held = notices_by_conversation(path)
    notices = held.pop(conversation_id, [])
    if not notices:
        return []
    if held:
        write(path, {"conversations": held})
    else:
        try:
            os.remove(path)
        except OSError:
            pass
    return notices
