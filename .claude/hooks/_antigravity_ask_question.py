"""
Antigravity `ask_question` <-> Claude `AskUserQuestion` translation.

Imported by `antigravity-hook.py` (the Antigravity shim) from its own
directory. Antigravity's `ask_question` differs from Claude's tool in both
directions, and every answer observer in `editor-step-hook.py` (question copy,
acceptance-row, quality-setting, audience) reads the Claude shape:

  call args:  {"questions": [{"question", "options": ["(Recommended) A", "B"],
               "is_multi_select"}]}
              -> options become [{"label": "A"}, {"label": "B"}], multiSelect
  result:     text, one `A<n>: <label>` line per question
              -> tool_response {"answers": {question: label}}

Without the second half no Antigravity answer ever reached an approval
recorder, so an approved `required` acceptance-row edit stayed refused and a
Gemini VM dead-ended (2026-12-08).
"""

import json
import re
import sys

# Gemini decorates its own recommended option's label with this prefix; it is
# not part of the label the editor rendered, so an exact-text recorder
# (`acceptance-row-approval`) would never match it.
RECOMMENDED_PREFIX = "(Recommended) "
# `ask_question`'s result text: one `A<n>: <label>` line per question, in order.
ANSWER_LINE = re.compile(r"^\s*A(\d+):\s*(.*?)\s*$")
# Where a PostToolUse payload may carry the tool's output. Antigravity's hook
# docs do not name one; the transcript fallback is the observed source.
RESULT_KEYS = ("toolResult", "toolOutput", "result", "output", "response")


def _strip_recommended(label):
    label = label.strip()
    return label[len(RECOMMENDED_PREFIX):].strip() if label.startswith(RECOMMENDED_PREFIX) else label


def claude_questions(tool_input):
    """`tool_input` with its `questions` in Claude's shape: bare-string
    `options` become `[{"label"}]` (Gemini's prefix removed) and
    `is_multi_select` gains a `multiSelect` alias. Anything not shaped like a
    question list is returned unchanged."""
    if not isinstance(tool_input.get("questions"), list):
        return tool_input
    questions = []
    for q in tool_input["questions"]:
        if not isinstance(q, dict):
            continue
        q = dict(q)
        q["options"] = [
            {"label": _strip_recommended(o)} if isinstance(o, str) else o
            for o in (q.get("options") or [])
        ]
        if "is_multi_select" in q and "multiSelect" not in q:
            q["multiSelect"] = bool(q["is_multi_select"])
        questions.append(q)
    return dict(tool_input, questions=questions)


def _strings_in(value):
    """Every string leaf of a JSON value, depth-first."""
    if isinstance(value, str):
        return [value]
    if isinstance(value, dict):
        return [s for v in value.values() for s in _strings_in(v)]
    if isinstance(value, list):
        return [s for v in value for s in _strings_in(v)]
    return []


def answers_from_text(texts, questions):
    """Map `A<n>: <label>` lines in `texts` onto the question texts, in order,
    with Gemini's `(Recommended) ` decoration removed (from each part of a
    multi-select answer too). {} when no line names an asked question."""
    answers = {}
    for text in texts:
        for line in text.splitlines():
            m = ANSWER_LINE.match(line)
            if not m:
                continue
            i = int(m.group(1)) - 1
            if 0 <= i < len(questions) and questions[i] not in answers:
                answers[questions[i]] = ", ".join(_strip_recommended(p) for p in m.group(2).split(", "))
    return answers


def _transcript_answer_texts(path, first_question):
    """The string leaves of the transcript entries that follow the newest one
    carrying `first_question`'s `ask_question` call, nearest first."""
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            lines = f.readlines()
    except (OSError, TypeError):
        return []
    needle = json.dumps(first_question)[1:-1]
    for i in range(len(lines) - 1, -1, -1):
        if "ask_question" in lines[i] and needle in lines[i]:
            texts = []
            for later in lines[i + 1:]:
                try:
                    texts.extend(_strings_in(json.loads(later)))
                except ValueError:
                    continue
            return texts
    return []


def ask_question_response(payload, tool_input):
    """Claude's `{"answers": {question: label}}` for an answered `ask_question`,
    or None. Read from the payload's result field when Antigravity carries one,
    else from the answer line after the call in `transcriptPath`."""
    questions = [
        q.get("question") for q in tool_input.get("questions") or []
        if isinstance(q, dict) and isinstance(q.get("question"), str)
    ]
    if not questions:
        return None
    call = payload.get("toolCall") or {}
    for source in (payload, call):
        for key in RESULT_KEYS:
            value = source.get(key)
            if isinstance(value, dict) and isinstance(value.get("answers"), dict):
                return {"answers": value["answers"]}
            answers = answers_from_text(_strings_in(value), questions)
            if answers:
                return {"answers": answers}
    answers = answers_from_text(
        _transcript_answer_texts(payload.get("transcriptPath"), questions[0]), questions
    )
    if answers:
        return {"answers": answers}
    # Loud, not silent: every approval recorder needs this answer, and the
    # payload's keys are what tell a maintainer where Antigravity put it.
    sys.stderr.write(
        "antigravity-hook: could not read the user's ask_question answer from the "
        f"PostToolUse payload (keys: {sorted(payload)}; toolCall keys: "
        f"{sorted(call) if isinstance(call, dict) else []}) or the transcript, so no "
        "approval recorder saw it.\n"
    )
    return None
