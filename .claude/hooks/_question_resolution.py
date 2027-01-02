"""How the agent's last question ended, and who or what ended it.

Mirrors `crates/control-api/src/question_resolution.rs`: the step hook is the
only place that sees an answer's PostToolUse and its source, so it writes the
same record the server writes at its own clear points. The rank and merge
rule are pinned against one shared fixture table
(`tests/fixtures/question_resolution_merge.json`) on both sides.

Imported by `editor-step-hook.py`, the way it imports `_step_metadata`.
"""

import json
import os
from datetime import datetime, timezone

QUESTION_RESOLUTION = os.path.join(".codeyam", "run", "last-question-resolution.json")
AWAITING_USER = os.path.join(".codeyam", "run", "awaiting-user.json")
QUESTION_TEXT_MAX_CHARS = 300
REPLIED_REMOTE_WINDOW_MS = 10_000
RESOLUTION_RANK = {
    "answered-terminal": 6,
    "answered-remote": 6,
    "answered-injected": 6,
    "dismissed-terminal": 5,
    "dismissed-remote": 5,
    "replied-terminal": 4,
    "replied-remote": 4,
    "turn-ended": 3,
    "screen-cleared": 2,
    "unknown": 1,
}


def _parse_ts(value):
    """An RFC 3339 string as an aware datetime, or None."""
    try:
        return datetime.fromisoformat(str(value).replace("Z", "+00:00"))
    except (TypeError, ValueError):
        return None


def resolution_merge(existing, new):
    """The record to store after `new` lands on `existing`, or None to keep
    `existing` — the Rust `question_resolution::merge`, rule for rule."""
    if not isinstance(existing, dict):
        return new
    old_at, new_at = _parse_ts(existing.get("askedAt")), _parse_ts(new.get("askedAt"))
    if old_at is None or new_at is None:
        return new
    if new_at < old_at:
        return None
    if new_at != old_at or existing.get("questionId") != new.get("questionId"):
        return new
    if RESOLUTION_RANK.get(new.get("how"), 0) <= RESOLUTION_RANK.get(existing.get("how"), 0):
        return None
    merged = dict(new)
    merged["resolvedAt"] = existing.get("resolvedAt", new.get("resolvedAt"))
    if not merged.get("question") and existing.get("question"):
        merged["question"] = existing["question"]
    return merged


def resolution_record(marker, how, choice, by, now):
    """The record for the awaiting-user `marker` closed at `now` by `how`, or
    None when the marker names no question (no `askedAt`)."""
    if not isinstance(marker, dict) or not marker.get("askedAt"):
        return None
    questions = marker.get("questions") or []
    first = questions[0] if questions and isinstance(questions[0], dict) else {}
    record = {
        "questionId": marker.get("questionId"),
        "askedAt": marker["askedAt"],
        "resolvedAt": now.astimezone(timezone.utc).isoformat().replace("+00:00", "Z"),
        "how": how,
    }
    if choice:
        record["choice"] = choice
    if by:
        record["by"] = by
    text = first.get("question")
    if isinstance(text, str) and text:
        record["question"] = text[:QUESTION_TEXT_MAX_CHARS]
    return record


def record_question_resolution(project_dir, how, choice=None, by=None):
    """Record that the open question (the awaiting-user marker) ended by
    `how`. Must run before the marker is removed; a no-op without one.
    Best-effort: never raises."""
    try:
        with open(os.path.join(project_dir, AWAITING_USER)) as f:
            marker = json.load(f)
        new = resolution_record(marker, how, choice, by, datetime.now(timezone.utc))
        if new is None:
            return
        path = os.path.join(project_dir, QUESTION_RESOLUTION)
        try:
            with open(path) as f:
                existing = json.load(f)
        except (OSError, ValueError):
            existing = None
        merged = resolution_merge(existing, new)
        if merged is None:
            return
        tmp = path + ".tmp"
        with open(tmp, "w") as f:
            json.dump(merged, f)
        os.replace(tmp, path)
    except Exception:
        pass


def chosen_labels(event_data, answers):
    """The answers chosen for each asked question, in question order; an
    unanswered or blank question adds nothing."""
    questions = (event_data.get("tool_input", {}) or {}).get("questions", []) or []
    choice = []
    for question in questions:
        answer = answers.get(question.get("question", "") if isinstance(question, dict) else "")
        if isinstance(answer, str) and answer:
            choice.append(answer)
    return choice


def answer_resolution(event_data, injected, remote_marker):
    """`(how, choice, by)` for an AskUserQuestion PostToolUse. No answers is
    a dismissal (remote when a dismiss marker explains it); otherwise the
    answer's source names it, with the chosen labels in question order."""
    response = event_data.get("tool_response")
    answers = response.get("answers") if isinstance(response, dict) else None
    if not isinstance(answers, dict) or not answers:
        if remote_marker and remote_marker[1] == "dismiss":
            return "dismissed-remote", None, remote_marker[0] or None
        return "dismissed-terminal", None, None
    choice = chosen_labels(event_data, answers) or None
    if injected:
        return "answered-injected", choice, injected[0]
    if remote_marker and remote_marker[1] == "answer":
        return "answered-remote", choice, remote_marker[0] or None
    return "answered-terminal", choice, None


def prompt_resolution(stamp, now_ms):
    """`replied-remote` when the editor-input `stamp` says `agent-send` typed
    the last Enter within the window before `now_ms`, else
    `replied-terminal`."""
    if not isinstance(stamp, dict):
        return "replied-terminal"
    at_ms = stamp.get("lastEnterAtMs")
    recent = isinstance(at_ms, (int, float)) and 0 <= now_ms - at_ms <= REPLIED_REMOTE_WINDOW_MS
    if recent and stamp.get("lastEnterSource") == "agent-send":
        return "replied-remote"
    return "replied-terminal"
