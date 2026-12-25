"""
Antigravity (`agy`) background tasks, recorded for the editor's turn-end
verdicts.

agy backgrounds every `run_command` that outlives its 10 s `WaitMsBeforeAsync`
cap ("Tool is running as a background task with task id: <id>") and
re-invokes the agent with `Task id "<id>" finished with result:` when it
exits. codeyam's own status records cannot see such a task, so the IDLE STOP
nudge told the agent "nothing will re-invoke you" while one ran (12 of 14 on
80c8-1, 2026-12-10).

This module keeps `.codeyam/state/harness-background-tasks.json`:

  {"activeConversationId": "<conversation now firing hooks>",
   "tasks": [{"id", "conversationId", "startedAt", "description",
              "closedAt"?}]}

An entry opens on a backgrounded `run_command` result and closes on a
`manage_task` result whose `Status:` is not RUNNING, or on a transcript row
saying `Task id "<id>" finished` (scanned at PreInvocation and Stop) whose task
log is quiet. agy can report a task finished while its command is still running
(task-383 on simbiguity-4, 2026-12-19: "finished" at 7m22s, again at 11m11s
when it really ended), so a finished row whose `Log: file://…` was written in
the last LOG_QUIET_SECS leaves the entry open; a later turn closes it once the
log goes quiet. A row with no log, or a log that is gone, closes as before. The file
and its fields name no harness, so another harness's adapter can feed the same
record; `crates/codeyam-editor/src/commands/editor/harness_background_tasks.rs`
reads it.
"""

import json
import os
import re
import sys
import time
from urllib.parse import unquote

RECORD_REL = os.path.join(".codeyam", "state", "harness-background-tasks.json")
# An entry stops counting, and is pruned, this long after it started: a
# completion the shim never saw must not silence the nudge forever. Must match
# `OPEN_CEILING_SECS` in harness_background_tasks.rs.
OPEN_CEILING_SECS = 2 * 60 * 60
# The transcript tail scanned for completions. A completion lands after its
# start, so the tail holds every completion of a task still open.
TRANSCRIPT_TAIL_BYTES = 2 * 1024 * 1024

_STARTED = re.compile(r"running as a background task with task id:\s*([^\s\"'`,;]+)")
_FINISHED = re.compile(r'Task id "([^"]+)" finished')
_STATUS = re.compile(r"Status:\s*([A-Za-z_]+)")
_TASK_ID = re.compile(r"[0-9A-Za-z-]+/task-\d+")
_LOG = re.compile(r"Log:\s*file://(\S+?\.log)")
# A task log written this recently means the command is still running, whatever
# a finished row says. codeyam commands heartbeat about every 10 s.
LOG_QUIET_SECS = 30
# Where a PostToolUse payload may carry the tool's output (same keys the
# ask_question translation reads).
RESULT_KEYS = ("toolResult", "toolOutput", "result", "output", "response")


def _strings_in(value):
    """Every string leaf of a JSON value, depth-first."""
    if isinstance(value, str):
        return [value]
    if isinstance(value, dict):
        return [s for v in value.values() for s in _strings_in(v)]
    if isinstance(value, list):
        return [s for v in value for s in _strings_in(v)]
    return []


def _line_strings(line):
    """A transcript line's string leaves, so a quoted result whose quotes are
    escaped on disk decodes; a line that is not JSON contributes itself."""
    try:
        return _strings_in(json.loads(line))
    except ValueError:
        return [line]


def started_ids(texts):
    """The background task ids the `run_command` results in `texts` name."""
    return [m.rstrip(".") for t in texts for m in _STARTED.findall(t)]


def finished_with_logs(texts):
    """`[(task_id, log_path_or_None)]` for each finished message in `texts`,
    paired with the nearest `Log: file://…` after it in the same string and
    before the next finished message."""
    out = []
    for t in texts:
        found = list(_FINISHED.finditer(t))
        for i, m in enumerate(found):
            end = found[i + 1].start() if i + 1 < len(found) else len(t)
            log = _LOG.search(t, m.end(), end)
            out.append((m.group(1), unquote(log.group(1)) if log else None))
    return out


def still_writing(log_path, now):
    """True when `log_path` exists and changed in the last LOG_QUIET_SECS."""
    if not log_path:
        return False
    try:
        return now - os.path.getmtime(log_path) < LOG_QUIET_SECS
    except OSError:
        return False


def quiet_finished_ids(texts, now):
    """The finished task ids in `texts` that may close: none of their finished
    rows points at a log that is still being written."""
    pairs = finished_with_logs(texts)
    held = {task_id for task_id, log in pairs if still_writing(log, now)}
    return [task_id for task_id, _ in pairs if task_id not in held]


def _result_texts(payload):
    call = payload.get("toolCall") or {}
    out = []
    for source in (payload, call if isinstance(call, dict) else {}):
        for key in RESULT_KEYS:
            out.extend(_strings_in(source.get(key)))
    return out


def _transcript_lines(path):
    """The transcript's tail lines, or [] when it cannot be read."""
    try:
        with open(path, "rb") as f:
            f.seek(0, os.SEEK_END)
            size = f.tell()
            f.seek(max(0, size - TRANSCRIPT_TAIL_BYTES))
            raw = f.read().decode("utf-8", errors="replace")
    except (OSError, TypeError, ValueError):
        return []
    lines = raw.splitlines()
    # A seek into the middle of the file starts on a partial line.
    return lines[1:] if size > TRANSCRIPT_TAIL_BYTES else lines


def _transcript_after_newest(path, needle):
    """String leaves of the transcript entries from the newest one mentioning
    `needle` on — the fallback when the payload carries no result."""
    lines = _transcript_lines(path)
    for i in range(len(lines) - 1, -1, -1):
        if needle in lines[i]:
            return [s for line in lines[i:] for s in _line_strings(line)]
    return []


def read_doc(path):
    try:
        with open(path) as f:
            doc = json.load(f)
    except (OSError, ValueError):
        return {}
    return doc if isinstance(doc, dict) else {}


def _tasks(doc):
    return [t for t in doc.get("tasks") or [] if isinstance(t, dict) and t.get("id")]


def has_open(doc, conversation_id):
    return any(
        t.get("conversationId") == conversation_id and t.get("closedAt") is None
        for t in _tasks(doc)
    )


def apply(doc, conversation_id, now, opened=(), closed=(), description=""):
    """`doc` with `conversation_id` stamped active, each id in `opened` added
    (once), each in `closed` closed, and entries past the ceiling pruned."""
    # Copies: `doc` is compared with the result to decide whether to write.
    tasks = [
        dict(t) for t in _tasks(doc) if now - int(t.get("startedAt") or 0) < OPEN_CEILING_SECS
    ]
    known = {t["id"] for t in tasks}
    for task_id in opened:
        if task_id not in known:
            known.add(task_id)
            tasks.append({
                "id": task_id,
                "conversationId": conversation_id,
                "startedAt": now,
                "description": description,
            })
    closed = set(closed)
    for t in tasks:
        if t["id"] in closed and t.get("closedAt") is None:
            t["closedAt"] = now
    return {"activeConversationId": conversation_id, "tasks": tasks}


def _command_of(payload):
    args = (payload.get("toolCall") or {}).get("args") or {}
    if not isinstance(args, dict):
        return ""
    for key in ("CommandLine", "Command", "command"):
        if isinstance(args.get(key), str):
            return args[key][:200]
    return ""


def post_tool_changes(payload, doc, conversation_id, now):
    """`(opened, closed, description)` a PostToolUse of `run_command` or
    `manage_task` implies."""
    call = payload.get("toolCall") or {}
    name = call.get("name") if isinstance(call, dict) else None
    texts = _result_texts(payload)
    if name == "run_command":
        opened = started_ids(texts) or started_ids(
            _transcript_after_newest(payload.get("transcriptPath"), "run_command")
        )
        return opened, quiet_finished_ids(texts, now), _command_of(payload)
    if name == "manage_task":
        if not texts:
            texts = _transcript_after_newest(payload.get("transcriptPath"), "manage_task")
        statuses = [s.upper() for t in texts for s in _STATUS.findall(t)]
        closed = quiet_finished_ids(texts, now)
        if statuses and statuses[-1] != "RUNNING":
            named = set(_TASK_ID.findall(" ".join(_strings_in(call.get("args")) + texts)))
            closed += [
                t["id"] for t in _tasks(doc)
                if t["id"] in named and t.get("conversationId") == conversation_id
            ]
        return [], closed, ""
    return [], [], ""


def note_event(project_dir, event, payload, write_json):
    """Update the record for `event`. Writes only when the record exists or a
    task opened, so a conversation that never backgrounds anything never
    creates the file. Returns the document written, or None."""
    conversation_id = payload.get("conversationId")
    if not isinstance(conversation_id, str) or not conversation_id.strip():
        return None
    path = os.path.join(project_dir, RECORD_REL)
    exists = os.path.exists(path)
    doc = read_doc(path)
    now = int(time.time())
    opened, closed, description = [], [], ""
    if event == "PostToolUse":
        opened, closed, description = post_tool_changes(payload, doc, conversation_id, now)
    elif event in ("PreInvocation", "Stop") and has_open(doc, conversation_id):
        closed = quiet_finished_ids(
            [s for line in _transcript_lines(payload.get("transcriptPath"))
             for s in _line_strings(line)],
            now,
        )
    if not exists and not opened:
        return None
    new = apply(doc, conversation_id, now, opened, closed, description)
    if new != doc:
        write_json(path, new)
    return new


def note_event_if_active(project_dir, event, payload, write_json):
    """`note_event` under CODEYAM_EDITOR_ACTIVE only (like the shim's session
    record), never raising: a record bug must not cost the event its answer."""
    if not os.environ.get("CODEYAM_EDITOR_ACTIVE"):
        return None
    try:
        return note_event(project_dir, event, payload, write_json)
    except Exception as e:
        sys.stderr.write(f"antigravity-hook: background tasks: {e}\n")
        return None
