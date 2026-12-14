"""
Antigravity (`agy`) polling refusals.

agy re-invokes the agent with `Task id "<id>" finished with result:` when a
background task exits, and backgrounds every `run_command` past its 10 s
`WaitMsBeforeAsync` cap. Waiting on a task any other way only polls, and each
poll replays the whole context (313 `manage_task status` / `sleep` polls
across 11 conversations on 80c8-1, 2026-12-10). So `PreToolUse` denies:

  - a second `manage_task` status check on the same `TaskId` within one turn
    (the first is allowed: one peek is a legitimate question);
  - a `run_command` that is only a wait: `sleep N` alone, or `sleep N` then a
    `tail` / `cat` / `command-status`;
  - `codeyam-editor editor wait-for`, which cannot block here either.

The per-turn memory is `.codeyam/state/antigravity-task-polls.json`
(`{"conversationId", "polled": [taskId, ...]}`), reset at a conversation's
first `PreInvocation` of a turn.
"""

import json
import os
import re

RECORD_REL = os.path.join(".codeyam", "state", "antigravity-task-polls.json")

_NEXT = (
    "Next valid action: keep working on anything that does not depend on the "
    "task; with nothing left, post one status line and end the turn. The "
    "harness's `Task id \"…\" finished with result:` message will re-invoke you."
)
_SLEEP = re.compile(r"^sleep\s+[\d.]+[smhd]?\s*(?:(?:&&|;)\s*(.*))?$", re.S)
_WAIT_FOR = re.compile(
    r"(?:^|[\s;&|(])(?:\S*codeyam-editor(?:-dev)?|\"?\$\{?CODEYAM_EDITOR_BIN\}?\"?)"
    r"\s+editor\s+wait-for\b"
)


def _call(payload):
    call = payload.get("toolCall") or {}
    if not isinstance(call, dict):
        return "", {}
    args = call.get("args") or {}
    return call.get("name") or "", args if isinstance(args, dict) else {}


def _arg(args, *keys):
    for key in keys:
        if isinstance(args.get(key), str):
            return args[key]
    return ""


def is_bare_wait(command):
    """True for a command that only waits: `sleep N` alone, or followed by a
    `tail` / `cat` of a log or a `command-status` check."""
    m = _SLEEP.match(command.strip())
    if not m:
        return False
    rest = (m.group(1) or "").strip()
    return not rest or rest.split()[0] in ("tail", "cat") or "command-status" in rest


def is_wait_for(command):
    """True for a `codeyam-editor editor wait-for` invocation."""
    return bool(_WAIT_FOR.search(command))


def _read(path):
    try:
        with open(path) as f:
            doc = json.load(f)
    except (OSError, ValueError):
        return {}
    return doc if isinstance(doc, dict) else {}


def reset(project_dir, payload, write_json):
    """Start a fresh turn's record for the payload's conversation."""
    conversation_id = payload.get("conversationId")
    if isinstance(conversation_id, str) and conversation_id.strip():
        write_json(os.path.join(project_dir, RECORD_REL),
                   {"conversationId": conversation_id, "polled": []})


def _second_status_check(project_dir, payload, args, write_json):
    """True when this `manage_task` status call repeats one already made this
    turn; records the first."""
    if _arg(args, "Action", "action").strip().lower() != "status":
        return False
    task_id = _arg(args, "TaskId", "taskId", "task_id")
    conversation_id = payload.get("conversationId") or ""
    if not task_id:
        return False
    path = os.path.join(project_dir, RECORD_REL)
    doc = _read(path)
    polled = doc.get("polled") if doc.get("conversationId") == conversation_id else None
    polled = [p for p in polled or [] if isinstance(p, str)]
    if task_id in polled:
        return True
    write_json(path, {"conversationId": conversation_id, "polled": polled + [task_id]})
    return False


def refusal(project_dir, payload, write_json):
    """The deny reason for a polling-shaped `PreToolUse`, or None to allow."""
    name, args = _call(payload)
    if name == "manage_task" and _second_status_check(project_dir, payload, args, write_json):
        return (
            "BLOCKED: this task's status was already checked this turn, and "
            "checking again only polls.\n" + _NEXT
        )
    if name == "run_command":
        command = _arg(args, "CommandLine", "Command", "command")
        if is_wait_for(command):
            return (
                "BLOCKED: `wait-for` cannot block on Antigravity: it would be "
                "backgrounded after 10 s and only poll.\n" + _NEXT
            )
        if is_bare_wait(command):
            return (
                "BLOCKED: a `sleep` that only waits on a background task is itself "
                "backgrounded after 10 s and only polls.\n" + _NEXT
            )
    return None
