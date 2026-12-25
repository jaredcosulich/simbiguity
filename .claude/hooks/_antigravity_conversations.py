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
    "conversations": {"<id>": {"turnOpen": bool, "lastEventAt": unix,
                               "transcriptPath": "<agy transcript>"}},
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
import time

CONVERSATIONS_REL = os.path.join(".codeyam", "state", "agent-conversations.json")

# An open turn with no hook event for this long is a conversation that died
# mid-turn (agy killed, the machine slept); it no longer blocks a handover.
LIVENESS_WINDOW_SECS = 600

# An open turn whose last hook event is this recent is visibly running, so
# `/resume` to it is useful advice. Must match `WORKING_QUIET_SECS` in
# agent_conversations.rs.
WORKING_QUIET_SECS = 120

# The transcript tail read for the owner's last step: one step's line.
TRANSCRIPT_TAIL_BYTES = 64 * 1024

# A transcript step whose status or state field reads like this ended its
# turn without a `Stop`: agy fires none when Esc cancels a step
# (simbiguity-3 / -6, 2026-12-18: `RUN_STATE_IDLE`, last step `CANCELED`).
# Only a status/state field is judged, never free text, so a tool output that
# merely mentions a cancellation does not close a running turn.
_TURN_ENDED_STATUS = re.compile(r"(?:^|_)(?:CANCELL?ED|IDLE)$")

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


def _status_values(value):
    """Every string held under a key naming a status or state, depth-first."""
    if isinstance(value, dict):
        out = []
        for key, inner in value.items():
            lowered = key.lower() if isinstance(key, str) else ""
            if isinstance(inner, str) and ("status" in lowered or "state" in lowered):
                out.append(inner)
            else:
                out.extend(_status_values(inner))
        return out
    if isinstance(value, list):
        return [s for v in value for s in _status_values(v)]
    return []


def _read_tail(path, max_bytes):
    """The last `max_bytes` of the file at `path` as text, or None when it
    cannot be read."""
    try:
        with open(path, "rb") as f:
            f.seek(0, os.SEEK_END)
            f.seek(max(0, f.tell() - max_bytes))
            return f.read().decode("utf-8", errors="replace")
    except OSError:
        return None


def transcript_turn_ended(path):
    """True when the transcript at `path` ends on a step agy cancelled or a
    run state that is idle: the turn is over though no `Stop` came. A missing
    or unreadable transcript, or a last line that is not JSON, says nothing."""
    if not isinstance(path, str) or not path:
        return False
    tail = _read_tail(path, TRANSCRIPT_TAIL_BYTES)
    if tail is None:
        return False
    lines = [line for line in tail.splitlines() if line.strip()]
    if not lines:
        return False
    try:
        last = json.loads(lines[-1])
    except ValueError:
        return False
    return any(_TURN_ENDED_STATUS.search(s.strip().upper()) for s in _status_values(last))


def close_ended_turn(doc, conversation_id):
    """Record `conversation_id`'s turn as closed when its transcript shows it
    ended without a `Stop` (`transcript_turn_ended`), so every reader of the
    record agrees. Returns whether it closed one."""
    entry = _conversations(doc).get(conversation_id)
    if not isinstance(entry, dict) or not entry.get("turnOpen"):
        return False
    if not transcript_turn_ended(entry.get("transcriptPath")):
        return False
    entry["turnOpen"] = False
    return True


def note_event(doc, event, conversation_id, now, command=None, first_invocation=False,
               transcript_path=None):
    """`doc` updated for one hook `event` from `conversation_id`.

    `first_invocation` marks a turn's first model invocation: a prompt was
    submitted, and prompts are only ever typed into the conversation on
    screen. A background conversation's later steps do not move it.
    `transcript_path` is kept so a turn agy ended without a `Stop` can be
    read off the conversation's own transcript (`close_ended_turn`)."""
    conversations = _conversations(doc)
    entry = dict(conversations.get(conversation_id) or {})
    entry["lastEventAt"] = now
    if isinstance(transcript_path, str) and transcript_path:
        entry["transcriptPath"] = transcript_path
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


def track(doc, event, conversation_id, now, command=None, first_invocation=False,
          transcript_path=None):
    """`(doc, refusal)` for one hook `event`: `doc` updated by `note_event`,
    and for a `PreToolUse` the `ownership_refusal` of its `command` (None
    when it may run)."""
    doc = note_event(doc, event, conversation_id, now, command, first_invocation,
                     transcript_path)
    refusal = None
    if event == "PreToolUse":
        refusal = ownership_refusal(doc, conversation_id, command, now)
    return doc, refusal


def ownership_refusal(doc, conversation_id, command, now):
    """The refusal for `conversation_id` running `command`, or None.

    Claims the workflow for `conversation_id` (in `doc`) when the command
    drives it and no other conversation that owns it is mid-turn. An owner
    whose transcript shows its turn ended without a `Stop` (Esc) is closed
    first (`close_ended_turn`), so it hands over at once."""
    if not workflow_subcommand(command):
        return None
    owner = doc.get("workflowOwner")
    if isinstance(owner, str) and owner and owner != conversation_id:
        close_ended_turn(doc, owner)
        entry = _conversations(doc).get(owner)
        if is_mid_turn(entry, now):
            return refusal_text(owner, conversation_id, entry["lastEventAt"], now)
    doc["workflowOwner"] = conversation_id
    return None


def _utc_clock(unix):
    return time.strftime("%H:%M:%S UTC", time.gmtime(unix))


def refusal_text(owner, conversation_id, last_event_at, now):
    """The refusal for `conversation_id` while `owner`'s turn, last active at
    `last_event_at`, is still open as of `now`. It names when the hold clears
    on its own; `/resume` is offered only while the owner is visibly running
    (an event inside `WORKING_QUIET_SECS`), since resuming a conversation
    that is no longer working only strands the build there."""
    return (
        f"BLOCKED: agy conversation {owner} is driving this build and its turn "
        f"is still open (last activity {_utc_clock(last_event_at)}). This "
        f"conversation ({conversation_id}) was opened by a `/clear`, which in agy "
        "starts a second conversation without stopping the first, so two "
        "conversations would drive one workflow.\n"
    ) + _refusal_next_action(owner, last_event_at, now)


def _refusal_next_action(owner, last_event_at, now):
    """The refusal's `Next valid action:` line: `/resume` back to `owner`
    while it is visibly running, else the time its hold clears on its own."""
    clears_at = _utc_clock(last_event_at + LIVENESS_WINDOW_SECS)
    if now - last_event_at <= WORKING_QUIET_SECS:
        return (
            f"Next valid action: type `/resume {owner}` to go back to the "
            "conversation driving the build, or stop that conversation's turn "
            "first (Esc in it) and re-run this command here. Otherwise this "
            f"hold clears at {clears_at}: re-run this command then."
        )
    return (
        f"Next valid action: that conversation has been quiet since "
        f"{_utc_clock(last_event_at)}, so it is not working and nothing needs "
        f"the user. This hold clears at {clears_at}: wait until then and "
        "re-run this same command here."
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
