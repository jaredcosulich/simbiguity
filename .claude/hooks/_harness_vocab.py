"""Per-harness vocabulary shared by the Claude hooks.

The hooks also run under Antigravity (`agy`, Gemini) through
`antigravity-hook.py`, which stamps `harness: "antigravity"` on every payload.
Claude Code sends no marker, so an absent or unknown marker keeps Claude's
wording — every existing payload reads exactly as before.

Imported by `editor-pretool-hook.py` (refusal recoveries) and
`editor-step-hook.py` (the SessionStart block), the way both import
`_step_metadata`.
"""

# --- Per-harness edit vocabulary --------------------------------------------
#
# The scripted-rewrite refusals tell the agent what to do instead, and that
# answer is a tool call. Claude Code's tool is `Edit` with `old_string` /
# `new_string` / `replace_all`; Antigravity's is `edit_file` with `Target` /
# `Replacement` and no replace-all. Naming Claude's parameters to a Gemini agent
# hands it a recovery it cannot perform — on VM-2 (2026-11-26) one run was
# refused ~15 times and followed each with a failed `edit_file`. The harness is
# read from the payload's `harness` marker (the Antigravity shim stamps it);
# Claude Code sends none, so an absent or unknown marker keeps Claude's wording.
#
#   tool    — how the recovery names the edit tool
#   batch   — the answer to "batching is why I scripted it"
#   anchor  — how to append: the tool's own parameter names
#   replace — the replace-every-occurrence advice; a harness with no
#             replace-all says "one edit per occurrence" instead
_EDIT_VOCAB = {
    "claude": {
        "tool": "the Edit tool",
        "batch": "several Edit calls in ONE message run in parallel",
        "anchor": (
            "`old_string` is that construct verbatim, `new_string` is that same "
            "construct followed by the new content"
        ),
        "replace": "use Edit with `replace_all: true`",
    },
    "antigravity": {
        "tool": "your file-edit tool (`edit_file`, with `Target` / `Replacement`)",
        "batch": "make one `edit_file` call per change, several in one turn",
        "anchor": (
            "`Target` is that construct verbatim, `Replacement` is that same "
            "construct followed by the new content"
        ),
        "replace": "make one `edit_file` call per occurrence",
    },
}


def edit_vocab(harness):
    """The `_EDIT_VOCAB` row for `harness` — Claude's when it is absent or
    unknown, so a payload without a marker reads exactly as before. Pure."""
    return _EDIT_VOCAB.get(harness or "claude", _EDIT_VOCAB["claude"])


# --- Per-harness session-start facts ------------------------------------------
#
# The SessionStart block tells a fresh context how this harness records step
# tasks, asks questions, waits on long commands and plans. Claude's text named
# `ToolSearch`, `Monitor` and `AskUserQuestion` and called `wait-for` the
# same-turn blocking path — and went out verbatim to agy, which has none of
# those tools and backgrounds every command still running after 10 s (60 agy
# SessionStarts on three VMs, 2026-12-10/11).
#
#   tool_search — the harness has `ToolSearch`, so the Task*/Monitor preload
#                 and the per-prompt `<tool-loading-protocol>` apply
#   tasks       — how step tasks are recorded (None: the preload decides)
#   wait        — how a long command reports completion
#   question    — the question tool
#   planner     — the harness's own planner and its limit (None: no advice)
#   edit, write — the tool names the scripted-edit reminder uses
#   edit_batch  — that reminder's batching / replace-everywhere advice
_SESSION_VOCAB = {
    "claude": {
        "tool_search": True,
        "tasks": None,
        "wait": (
            "Monitor is for watching a CONDITION the harness will not notify you "
            "about; a backgrounded long command (refresh-tests, session-finalize) is "
            "not that — its completion notification arrives on its own, and "
            "`codeyam-editor editor wait-for` is the same-turn blocking path."
        ),
        "question": (
            "(AskUserQuestion is already resident in editor sessions, so it needs "
            "no preload.)"
        ),
        "planner": None,
        "edit": "Edit",
        "write": "Write",
        "edit_batch": (
            "Several Edits in one message run in parallel, and `replace_all` covers "
            "a true replace-everywhere."
        ),
    },
    "antigravity": {
        "tool_search": False,
        "tasks": (
            "Record each step's task with `codeyam-editor editor track-step "
            "created|completed` — this harness has no task tool, so do not look "
            "for one."
        ),
        "wait": (
            "Long commands: any command still running after 10 s is moved to the "
            "background, and its `Task id … finished` message re-invokes you when "
            "it exits. Keep working on anything that does not depend on the "
            "result; do not poll it or `sleep`."
        ),
        "question": (
            "Ask every clarifying question with `ask_question`, giving 2-4 "
            "concrete options."
        ),
        "planner": (
            "Keep your `update_steps` plan to one item per workflow step, at most "
            "12 items; update it when the step changes, never after every command."
        ),
        "edit": "`edit_file`",
        "write": "`write_file`",
        "edit_batch": (
            "Several `edit_file` calls in one turn are fine; a replace-everywhere "
            "is one `edit_file` call per occurrence."
        ),
    },
}


def session_vocab(harness):
    """The `_SESSION_VOCAB` row for `harness` — Claude's when it is absent or
    unknown. Pure."""
    return _SESSION_VOCAB.get(harness or "claude", _SESSION_VOCAB["claude"])
