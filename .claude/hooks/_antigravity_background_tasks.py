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
              "deadlineAt"?, "closedAt"?}]}

An entry opens on a backgrounded `run_command` result and closes on a
`manage_task` result whose `Status:` is not RUNNING, or on a transcript row
saying `Task id "<id>" finished` (scanned at PreInvocation and Stop) whose task
log is quiet. agy can report a task finished while its command is still running
(task-383 on simbiguity-4, 2026-12-19: "finished" at 7m22s, again at 11m11s
when it really ended), so a finished row whose `Log: file://…` was written in
the last LOG_QUIET_SECS leaves the entry open; a later turn closes it once the
log goes quiet. A row with no log, or a log that is gone, closes as before.

A wakeup timer the agent sets ("Task Description: Timer: 20m, Prompt: …") is a
background task too, but agy cancels one linked to a condition when that
condition is met, and a cancelled timer writes no finished row (task-34 on
webyam-3, 2026-12-22: open, and the session read busy, for 38+ minutes at a
closing question). So a timer entry carries `deadlineAt` (its stated duration
plus TIMER_GRACE_SECS) and closes there at the latest, and when the turn ends
(Stop) or the agent puts a question to the user with only timers left open, those
timers close too: the work they guarded is done. Each entry is labelled from its
start row's own `Task Description:`, never from a later command that happened to
find the start row in the transcript. The file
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
_DESCRIPTION = re.compile(r"Task Description:\s*([^\n]+)")
_TIMER = re.compile(r"Timer:\s*(\d+)\s*([smh])\b", re.IGNORECASE)
_TIMER_UNIT_SECS = {"s": 1, "m": 60, "h": 3600}
# A start row's description is cut to this many characters for the label.
DESCRIPTION_CHARS = 120
# A timer can fire a little after its stated duration; past this much more, it
# cannot still be live, so the entry is closed. `deadlineAt` already includes it.
TIMER_GRACE_SECS = 60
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


def timer_secs(description):
    """The duration a `Timer: <N>s|m|h` description states, or None."""
    m = _TIMER.match(description or "")
    return int(m.group(1)) * _TIMER_UNIT_SECS[m.group(2).lower()] if m else None


def started_tasks(texts):
    """`[{"id", "description"}]` for each start line in `texts`, the
    description read from the `Task Description:` after it in the same string
    (before the next start line), or "" when it names none."""
    out = []
    for t in texts:
        found = list(_STARTED.finditer(t))
        for i, m in enumerate(found):
            end = found[i + 1].start() if i + 1 < len(found) else len(t)
            desc = _DESCRIPTION.search(t, m.end(), end)
            out.append({
                "id": m.group(1).rstrip("."),
                "description": desc.group(1).strip()[:DESCRIPTION_CHARS] if desc else "",
            })
    return out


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


def timers_left_alone(doc, conversation_id, closing=()):
    """The ids of `conversation_id`'s open entries when every one of them,
    besides those in `closing`, is a timer; [] when any other task is open.
    At turn end or a question to the user, such timers guard nothing."""
    closing = set(closing)
    rest = [
        t for t in _tasks(doc)
        if t.get("conversationId") == conversation_id
        and t.get("closedAt") is None
        and t["id"] not in closing
    ]
    if any(t.get("deadlineAt") is None for t in rest):
        return []
    return [t["id"] for t in rest]


def new_entry(item, conversation_id, now, description=""):
    """The record entry an opened `item` (a task id, or a `started_tasks`
    dict) starts as at `now`: labelled by its own description, else by
    `description`, and given a `deadlineAt` when it is a timer."""
    task = item if isinstance(item, dict) else {"id": item}
    entry = {
        "id": task["id"],
        "conversationId": conversation_id,
        "startedAt": now,
        "description": task.get("description") or description,
    }
    secs = timer_secs(task.get("description"))
    if secs is not None:
        entry["deadlineAt"] = now + secs + TIMER_GRACE_SECS
    return entry


def apply(doc, conversation_id, now, opened=(), closed=(), description=""):
    """`doc` with `conversation_id` stamped active, each task in `opened`
    added (once), each id in `closed` closed, each entry past its own
    `deadlineAt` closed, and entries past the ceiling pruned. An `opened` item
    is an id or a `started_tasks` dict; its own description wins over
    `description`, and a timer's sets `deadlineAt`."""
    # Copies: `doc` is compared with the result to decide whether to write.
    tasks = [
        dict(t) for t in _tasks(doc) if now - int(t.get("startedAt") or 0) < OPEN_CEILING_SECS
    ]
    known = {t["id"] for t in tasks}
    for item in opened:
        entry = new_entry(item, conversation_id, now, description)
        if entry["id"] not in known:
            known.add(entry["id"])
            tasks.append(entry)
    closed = set(closed)
    for t in tasks:
        if t.get("closedAt") is not None:
            continue
        deadline = t.get("deadlineAt")
        if t["id"] in closed:
            t["closedAt"] = now
        elif isinstance(deadline, int) and deadline <= now:
            t["closedAt"] = deadline
    return {"activeConversationId": conversation_id, "tasks": tasks}


def _command_of(payload):
    args = (payload.get("toolCall") or {}).get("args") or {}
    if not isinstance(args, dict):
        return ""
    for key in ("CommandLine", "Command", "command"):
        if isinstance(args.get(key), str):
            return args[key][:200]
    return ""


def _tool_name(payload):
    call = payload.get("toolCall") or {}
    return call.get("name") if isinstance(call, dict) else None


def post_tool_changes(payload, doc, conversation_id, now):
    """`(opened, closed, description)` a PostToolUse of `run_command` or
    `manage_task` implies."""
    call = payload.get("toolCall") or {}
    name = _tool_name(payload)
    texts = _result_texts(payload)
    if name == "run_command":
        own = started_tasks(texts)
        if own:
            return own, quiet_finished_ids(texts, now), _command_of(payload)
        # The start line came from the transcript, so it may be another
        # tool's (a timer set just before): it is labelled only by its own
        # description, never by this command (task-34 read
        # "codeyam-editor editor push" on webyam-3, 2026-12-22).
        found = started_tasks(
            _transcript_after_newest(payload.get("transcriptPath"), "run_command")
        )
        return found, quiet_finished_ids(texts, now), ""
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
        if event == "Stop":
            closed += timers_left_alone(doc, conversation_id, closed)
    elif event == "PreToolUse" and _tool_name(payload) == "ask_question":
        closed = timers_left_alone(doc, conversation_id)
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
