#!/usr/bin/env python3
"""
Antigravity CLI (`agy`) hook shim for editor mode.

This file is a SHIM, not an implementation. The editor's workflow enforcement
lives in the two scripts beside it:

  - editor-step-hook.py    — step tracking + step-context injection
  - editor-pretool-hook.py — PreToolUse enforcement (exit 2 = block)

Those stay the single source of truth across every build-agent provider, as
they already are for OpenCode's plugin. `.agents/hooks.json` registers this
file once per Antigravity event, passing the event name as argv[1]; the shim
translates Antigravity's stdin payload into the Claude-shaped one those scripts
parse, runs the right one, and translates its answer back.

## Antigravity's contract (antigravity.google/docs/hooks)

  stdin, every event: conversationId, workspacePaths, transcriptPath,
                      artifactDirectoryPath, modelName
  PreToolUse:  + toolCall {name, args}; answers {"decision": "allow"|"deny", "reason"}
  PostToolUse: + toolCall; answers {}
  PreInvocation / SessionStart: answer
                {"injectSteps": [{"systemMessage": {"systemMessage": text}}]}
                to add context. No `metadata` key: a string-valued map there
                panicked agy's hook runner (2026-11-27) and dropped the text.
  Stop: answers {"decision": "continue", "reason"} to keep the agent going

Tool names and PascalCase arguments are translated through TOOL_NAME_MAP and
`to_claude_tool_input`; both generations of `agy` file tools are mapped
(`edit_file` / `write_file` / `read_file` with `Path`, `Target`,
`Replacement`, `Content`, and the older `replace_file_content` /
`write_to_file` / `view_file` with `TargetFile`, `TargetContent`,
`ReplacementContent`, `CodeContent`). An unmapped tool that carries a file
path is logged once per conversation to stderr.

`ask_question` is translated both ways: its bare-string `options` become
Claude's `[{"label"}]` (Gemini's `(Recommended) ` label prefix removed), and on
PostToolUse its answer — `A<n>: <label>` text, read from a result field when
the payload carries one, else from the entry after the call in
`transcriptPath` — becomes `tool_response: {"answers": {question: label}}`,
the shape every answer recorder in the step hook reads.

A refusal is a stdout DOCUMENT, not an exit code — which is the translation
this shim exists for. Antigravity has no UserPromptSubmit; PreInvocation (once
per agent invocation) is where the step context goes. PostToolUse has no
injection slot, so the step hook's per-tool restriction reminder is not shown;
the next PreInvocation carries the step context regardless. A PostToolUse JSON
`additionalContext` (the broken-`editor.json` backstop) is held instead and
injected at the next PreInvocation, which runs before every model invocation. Stop is forwarded
as `{hook_event_name: "Stop", ..., stop_hook_active: false}`; the step hook
classifies it by the event name and runs its turn-end idle-stop check.

## Idle hook

`Stop` (when the turn really ends), the first `PreInvocation` and `PreToolUse`
also POST the matching trigger to the editor's `/api/idle-hook`, as Claude's
settings curl does, so the editor learns the turn state first-hand — and the
run schedule starts its next plan the moment a scheduled plan's turn ends.

## Session record

Every event also records `conversationId` and `transcriptPath` to
`.codeyam/state/antigravity-session.json`, which is how the editor learns the
id to resume with `agy --conversation <id>` (control-api
`antigravity_session.rs`). Recorded only under CODEYAM_EDITOR_ACTIVE, so a
developer's own `agy` in the same folder never overwrites it.

## Conversations

agy's `/clear` starts a second conversation in the same process without
stopping the first. Each event is also recorded per conversation in
`.codeyam/state/agent-conversations.json` (`_antigravity_conversations.py`):
turn open/closed, last event, the command each `PreToolUse` ran, and which
conversation drives the workflow. A second conversation's workflow command
is denied while the driving one is mid-turn, and held notices are kept per
conversation so one for a conversation not on screen waits for `/resume`.

## Subagents

A subagent `invoke_subagent` starts is another conversation in the same
process. `_antigravity_subagents.py` recognises it as a helper of its parent:
it gets a helper banner instead of the step context, its workflow moves are
refused, its edits still go through the pretool guards, and it never posts the
idle hook or overwrites the resume target. A helper in its own git worktree
earns the parent a held notice that its changes must be brought over.

agy background tasks are recorded before dispatch by
`_antigravity_background_tasks.py`, so IDLE STOP counts them as pending.

The shim never fails the agent: any error degrades to an allow / empty answer.
"""

import json
import os
import subprocess
import sys
import time
import urllib.request

# The ask_question translation is installed beside this file. Guarded: a copy
# of the shim without it still forwards every other event, untranslated.
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
try:
    import _antigravity_ask_question as ask_question
except ImportError:
    ask_question = None
# Per-conversation liveness and workflow ownership (agy's `/clear` forks a
# second live conversation). A copy of the shim without it tracks nothing.
try:
    import _antigravity_conversations as conversations
except ImportError:
    conversations = None
# Subagent (helper) recognition. A copy of the shim without it treats every
# conversation as a build agent, as before.
try:
    import _antigravity_subagents as subagents
except ImportError:
    subagents = None
# agy background tasks, recorded so the turn-end verdict counts them as
# pending. A copy of the shim without it records none, as before.
try:
    import _antigravity_background_tasks as background_tasks
except ImportError:
    background_tasks = None
# Polling refusals (repeat task-status checks, bare sleeps, wait-for). A copy
# of the shim without it refuses none, as before.
try:
    import _antigravity_polling as polling
except ImportError:
    polling = None
# Tool-call translation and the idle-hook report: required, installed beside
# this file like the modules above.
import _antigravity_idle_hook as idle_hook
from _antigravity_idle_hook import post_idle_hook
from _antigravity_tool_input import (  # noqa: F401 (re-exported for the shim's tests)
    TOOL_NAME_MAP,
    _decode,
    claude_tool_input,
    to_claude_tool_input,
    translate_call,
)

SESSION_RECORD_REL = os.path.join(".codeyam", "state", "antigravity-session.json")
UNMAPPED_TOOLS_REL = os.path.join(".codeyam", "state", "antigravity-unmapped-tools.json")
# PostToolUse notices held for the next PreInvocation (see `hold_notice`).
PENDING_NOTICES_REL = os.path.join(".codeyam", "state", "antigravity-pending-notices.json")
# Argument keys that mark a tool call as file-shaped: an unmapped tool carrying
# one is the shape that silently skips the Write/Edit guards.
FILE_ARG_KEYS = ("Path", "TargetFile", "AbsolutePath", "FilePath", "file_path")
SESSION_TOKEN_REL = os.path.join(".codeyam", "session-token")
IDLE_HOOK_TIMEOUT_SECS = 3

# Antigravity tool name -> the Claude Code tool name the Python hooks match on.
# An unmapped name passes through verbatim: guessing would write wrong tracking
# state, and the hooks' allow-lists treat an unknown name conservatively.
#
# Two generations of file tools are mapped. `agy` 1.5.18 edits with
# `edit_file` {Path, Target, Replacement}, creates with `write_file`
# {Path, Content, Overwrite} and reads with `read_file` {Path}; older builds
# used `replace_file_content` / `write_to_file` / `view_file`. An unmapped file
# tool reaches the pretool hook under its own name with no `file_path`, so no
# Write/Edit guard runs on it — see `note_unmapped_file_tool`.
TOOL_NAME_MAP = {
    "run_command": "Bash",
    "write_file": "Write",
    "edit_file": "Edit",
    "read_file": "Read",
    "write_to_file": "Write",
    "replace_file_content": "Edit",
    "multi_replace_file_content": "Edit",
    "view_file": "Read",
    "list_dir": "Glob",
    "find_by_name": "Glob",
    "grep_search": "Grep",
    "search_web": "WebSearch",
    "read_url_content": "WebFetch",
    "ask_question": "AskUserQuestion",
    "invoke_subagent": "Agent",
}


def _decode(value):
    """Antigravity has been observed to double-encode string arguments
    (`"\\"path\\""`). Unwrap one level when a string parses as a JSON string;
    leave everything else alone."""
    if isinstance(value, str) and len(value) >= 2 and value[0] == '"' and value[-1] == '"':
        try:
            decoded = json.loads(value)
            if isinstance(decoded, str):
                return decoded
        except ValueError:
            pass
    return value


def to_claude_tool_input(args):
    """Layer Claude-shaped aliases over Antigravity's PascalCase arguments.

    The original keys are kept so nothing is lost; a hook that reads
    `file_path` off an object that only has `TargetFile` would see an empty
    string and wave the call through."""
    if isinstance(args, str):
        try:
            args = json.loads(args)
        except ValueError:
            args = {}
    if not isinstance(args, dict):
        args = {}
    a = {k: _decode(v) for k, v in args.items()}

    def first(*keys):
        for key in keys:
            value = a.get(key)
            if isinstance(value, str) and value:
                return value
        return None

    out = dict(a)
    for alias, keys in (
        ("command", ("CommandLine", "command")),
        ("file_path", ("TargetFile", "AbsolutePath", "FilePath", "Path", "file_path")),
        ("content", ("CodeContent", "Content", "content")),
        ("old_string", ("TargetContent", "Target", "old_string")),
        ("new_string", ("ReplacementContent", "Replacement", "new_string")),
        ("path", ("DirectoryPath", "SearchPath", "path")),
        ("pattern", ("Query", "Pattern", "pattern")),
        ("url", ("Url", "url")),
    ):
        value = first(*keys)
        if value is not None:
            out[alias] = value
    return out


def claude_tool_input(name, args):
    """`to_claude_tool_input`, plus the `ask_question` question shape (see
    `_antigravity_ask_question.claude_questions`)."""
    out = to_claude_tool_input(args)
    if name == "ask_question" and ask_question is not None:
        out = ask_question.claude_questions(out)
    return out


def project_dir_from(payload):
    paths = payload.get("workspacePaths")
    if isinstance(paths, list) and paths and isinstance(paths[0], str) and paths[0]:
        return paths[0]
    return os.getcwd()


def record_session(project_dir, payload):
    if not os.environ.get("CODEYAM_EDITOR_ACTIVE"):
        return
    conversation_id = payload.get("conversationId")
    if not isinstance(conversation_id, str) or not conversation_id.strip():
        return
    record = {
        "conversationId": conversation_id,
        "transcriptPath": payload.get("transcriptPath") or None,
        "recordedAt": int(time.time()),
    }
    _write_json_atomic(os.path.join(project_dir, SESSION_RECORD_REL), record)


def _write_json_atomic(path, doc):
    """Write `doc` to `path` through a temp file and a rename, so a reader never
    sees a half-written file. Returns False when the write failed; a state file
    the shim cannot write must never fail the agent's turn."""
    try:
        os.makedirs(os.path.dirname(path), exist_ok=True)
        tmp = path + ".tmp"
        with open(tmp, "w") as f:
            json.dump(doc, f)
        os.replace(tmp, path)
    except OSError:
        return False
    return True


def _post_idle_hook_once(port, body, token):
    request = urllib.request.Request(
        f"http://127.0.0.1:{port}/api/idle-hook",
        data=body,
        method="POST",
        headers={"content-type": "application/json"},
    )
    if token:
        request.add_header("Authorization", f"Bearer {token}")
    try:
        with urllib.request.urlopen(request, timeout=IDLE_HOOK_TIMEOUT_SECS) as response:
            return 200 <= response.status < 300
    except (OSError, ValueError):
        return False


def _live_control_port():
    try:
        result = subprocess.run(
            ["codeyam-editor", "editor", "control-port"],
            capture_output=True,
            text=True,
            timeout=10,
        )
    except (OSError, subprocess.SubprocessError):
        return ""
    return result.stdout.strip() if result.returncode == 0 else ""


def _hook_session_id():
    """The id the editor registered this PTY's idle-hook channel under: the
    hook id, falling back to the session id. Empty when neither is set."""
    return os.environ.get("CODEYAM_EDITOR_HOOK_ID") or os.environ.get(
        "CODEYAM_EDITOR_SESSION_ID", ""
    )


def _read_session_token(project_dir):
    """The editor's bearer token, read fresh each call (a server restart
    rotates it). Empty when the file is absent or unreadable."""
    try:
        with open(os.path.join(project_dir, SESSION_TOKEN_REL)) as f:
            return f.read().strip()
    except OSError:
        return ""


def post_idle_hook(project_dir, trigger):
    """Report a turn transition to the editor's `/api/idle-hook` — the same
    request Claude's settings curl sends (`install.rs::idle_hook_command`), so
    the run schedule's next plan starts the moment this turn ends.

    Same contract as that curl: only inside an editor PTY, the hook id falling
    back to the session id, the token read fresh from `.codeyam/session-token`,
    and one retry on the live port when `CODEYAM_EDITOR_PORT` has gone stale.
    Silent on every failure — the server's TTY detector is the backstop."""
    if not os.environ.get("CODEYAM_EDITOR_ACTIVE"):
        return
    session_id = _hook_session_id()
    if not session_id:
        return
    body = json.dumps({"trigger": trigger, "sessionId": session_id}).encode()
    token = _read_session_token(project_dir)
    port = os.environ.get("CODEYAM_EDITOR_PORT", "")
    if port and _post_idle_hook_once(port, body, token):
        return
    live = _live_control_port()
    if live and live != port:
        _post_idle_hook_once(live, body, token)


def run_hook(project_dir, script, payload):
    """Run a sibling hook with `payload` on stdin. None when it or a python
    interpreter is unavailable — absence is not an error."""
    hook = os.path.join(os.path.dirname(os.path.abspath(__file__)), script)
    if not os.path.isfile(hook):
        return None
    env = dict(os.environ)
    env["CLAUDE_PROJECT_DIR"] = project_dir
    try:
        result = subprocess.run(
            [sys.executable, hook],
            input=json.dumps(payload),
            capture_output=True,
            text=True,
            cwd=project_dir,
            env=env,
            timeout=25,
        )
    except (OSError, subprocess.SubprocessError):
        return None
    if result.stderr:
        sys.stderr.write(result.stderr)
    return result


def injected_text(stdout):
    """The context a Claude hook asked to inject: `additionalContext` from a
    JSON answer, or the raw text Claude would add to context."""
    text = (stdout or "").strip()
    if not text:
        return ""
    try:
        doc = json.loads(text)
    except ValueError:
        return text
    if isinstance(doc, dict):
        specific = doc.get("hookSpecificOutput")
        if isinstance(specific, dict) and isinstance(specific.get("additionalContext"), str):
            return specific["additionalContext"].strip()
        if isinstance(doc.get("additionalContext"), str):
            return doc["additionalContext"].strip()
        return ""
    return text


def inject(text):
    # Exactly {"systemMessage": {"systemMessage": text}} — no `metadata` map.
    # agy decodes `metadata` as a proto map of messages; a string value made it
    # panic in `utils.scrubMessage` ("cannot convert string to message") on
    # every PreInvocation / SessionStart (VM-4, 2026-11-27), and agy carries on
    # without the injected text, so Gemini never saw the step context.
    if not text:
        return {}
    return {"injectSteps": [{"systemMessage": {"systemMessage": text}}]}


def base_payload(event, payload):
    # `harness` lets the Claude hooks word a recovery in this harness's own tool
    # names (`edit_file` / `Target` / `Replacement`, not `Edit` / `old_string`);
    # Claude Code sends no such key, so its absence means Claude.
    return {
        "harness": "antigravity",
        "hook_event_name": event,
        "session_id": payload.get("conversationId") or "",
        "transcript_path": payload.get("transcriptPath") or "",
        "cwd": project_dir_from(payload),
    }


def note_unmapped_file_tool(project_dir, payload, name, tool_input):
    """Write one stderr line for an unmapped tool that carries a file path.

    Such a call reaches the pretool hook under its own name, so every
    Write/Edit guard misses it, which is how a whole `agy` rename went
    unnoticed. The shim's stderr lands in `.codeyam/logs/editor-hook-stderr.log`,
    so one line there makes the gap visible on a field VM. It is written once
    per tool name per conversation (tracked in UNMAPPED_TOOLS_REL) so the log
    is not flooded. Returns True when it wrote the line."""
    if not is_unmapped_file_tool(name, tool_input):
        return False
    conversation_id = payload.get("conversationId") or ""
    path = os.path.join(project_dir, UNMAPPED_TOOLS_REL)
    seen = _seen_unmapped_tools(path, conversation_id)
    if name in seen:
        return False
    sys.stderr.write(
        f"antigravity-hook: unmapped file tool `{name}` passed through without a "
        "Claude tool name, so no Write/Edit guard checked it. Map it in "
        "TOOL_NAME_MAP (.claude/hooks/antigravity-hook.py).\n"
    )
    _write_json_atomic(path, {"conversationId": conversation_id, "names": seen + [name]})
    return True


def is_unmapped_file_tool(name, tool_input):
    """True for a tool name TOOL_NAME_MAP does not translate whose input names a
    file: the shape that reaches the pretool hook with no Write/Edit guard."""
    if not name or name in TOOL_NAME_MAP:
        return False
    return any(isinstance(tool_input.get(k), str) and tool_input.get(k) for k in FILE_ARG_KEYS)


def _seen_unmapped_tools(path, conversation_id):
    """The unmapped tool names already reported in this conversation. A record
    from another conversation, or an unreadable one, counts as none seen."""
    try:
        with open(path) as f:
            doc = json.load(f)
    except (OSError, ValueError):
        return []
    if not isinstance(doc, dict) or doc.get("conversationId") != conversation_id:
        return []
    return [n for n in doc.get("names") or [] if isinstance(n, str)]


def pre_tool_use(project_dir, payload):
    call = payload.get("toolCall") or {}
    name = call.get("name") or ""
    claude = base_payload("PreToolUse", payload)
    claude["tool_name"] = TOOL_NAME_MAP.get(name, name)
    claude["tool_input"] = claude_tool_input(name, call.get("args"))
    note_unmapped_file_tool(project_dir, payload, name, claude["tool_input"])
    command = claude["tool_input"].get("command") if claude["tool_name"] == "Bash" else None
    refusal = track_conversation(project_dir, "PreToolUse", payload, command)
    if refusal:
        return {"decision": "deny", "reason": refusal}
    refusal = polling.refusal(project_dir, payload, _write_json_atomic) if polling else None
    if refusal:
        return {"decision": "deny", "reason": refusal}
    return run_pretool(project_dir, claude)


def run_pretool(project_dir, claude):
    """`editor-pretool-hook.py`'s verdict on the Claude-shaped `claude`
    payload, as an Antigravity answer."""
    result = run_hook(project_dir, "editor-pretool-hook.py", claude)
    if result is None:
        return {"decision": "allow"}
    if result.returncode == 2:
        reason = (result.stderr or "").strip() or (
            "Blocked by the CodeYam editor workflow at the current step."
        )
        return {"decision": "deny", "reason": reason}
    try:
        doc = json.loads(result.stdout or "")
    except ValueError:
        doc = None
    specific = doc.get("hookSpecificOutput") if isinstance(doc, dict) else None
    if isinstance(specific, dict) and specific.get("permissionDecision") == "deny":
        reason = specific.get("permissionDecisionReason") or "Blocked by the CodeYam editor workflow."
        return {"decision": "deny", "reason": reason}
    return {"decision": "allow"}


def post_tool_use(project_dir, payload):
    call = payload.get("toolCall") or {}
    name = call.get("name") or ""
    claude = base_payload("PostToolUse", payload)
    claude["tool_name"] = TOOL_NAME_MAP.get(name, name)
    claude["tool_input"] = claude_tool_input(name, call.get("args"))
    if name == "ask_question":
        # The step hook's answer observers (question copy, acceptance-row,
        # quality-setting, audience) read Claude's `tool_response.answers`;
        # without it no Antigravity approval was ever recorded.
        # A parse bug must not also cost the step hook's run, so it degrades
        # to no response, as before this translation existed.
        try:
            response = ask_question.ask_question_response(payload, claude["tool_input"])
        except Exception as e:
            sys.stderr.write(f"antigravity-hook: ask_question answer: {e}\n")
            response = None
        if response is not None:
            claude["tool_response"] = response
    result = run_hook(project_dir, "editor-step-hook.py", claude)
    hold_notice(project_dir, payload, post_tool_context(result.stdout if result else ""))
    return {}


def post_tool_context(stdout):
    """The `additionalContext` of a PostToolUse JSON answer, else "". Only the
    JSON form is held: the plain-text step reminder stays unshown, as before,
    because the next PreInvocation carries the step context anyway."""
    try:
        doc = json.loads((stdout or "").strip())
    except ValueError:
        return ""
    specific = doc.get("hookSpecificOutput") if isinstance(doc, dict) else None
    if isinstance(specific, dict) and isinstance(specific.get("additionalContext"), str):
        return specific["additionalContext"].strip()
    return ""


def hold_notice(project_dir, payload, text):
    """Keep a PostToolUse notice for the next PreInvocation. Antigravity's
    PostToolUse has no injection slot, and PreInvocation runs before every model
    invocation, so the next one is the earliest the agent can read it (an
    `editor.json` left unparseable by a shell command, say)."""
    if not text:
        return
    conversation_id = payload.get("conversationId") or ""
    path = os.path.join(project_dir, PENDING_NOTICES_REL)
    notices = _held_notices(path, conversation_id)
    _write_json_atomic(path, {"conversationId": conversation_id, "notices": notices + [text]})


def take_held_notices(project_dir, payload):
    """The notices held for this conversation, removing them. A record from
    another conversation is dropped unread: its agent is gone."""
    path = os.path.join(project_dir, PENDING_NOTICES_REL)
    notices = _held_notices(path, payload.get("conversationId") or "")
    try:
        os.remove(path)
    except OSError:
        pass
    return notices


def _held_notices(path, conversation_id):
    try:
        with open(path) as f:
            doc = json.load(f)
    except (OSError, ValueError):
        return []
    if not isinstance(doc, dict) or doc.get("conversationId") != conversation_id:
        return []
    return [n for n in doc.get("notices") or [] if isinstance(n, str) and n]


def with_injected(answer, texts):
    """`answer` with one more injected step carrying `texts`, joined."""
    if not texts:
        return answer
    steps = list(answer.get("injectSteps") or [])
    steps.append({"systemMessage": {"systemMessage": "\n\n".join(texts)}})
    return {**answer, "injectSteps": steps}


def context_event(project_dir, payload, claude_event):
    claude = base_payload(claude_event, payload)
    if claude_event == "UserPromptSubmit":
        # Antigravity's PreInvocation carries no prompt text.
        claude["prompt"] = ""
    result = run_hook(project_dir, "editor-step-hook.py", claude)
    return inject(injected_text(result.stdout if result else ""))


def stop(project_dir, payload):
    claude = base_payload("Stop", payload)
    # Antigravity has no re-entry signal; the step hook's per-step one-shot
    # claim is the real loop guard. Send Claude's field explicitly anyway, so
    # the payload matches the shape `emit_wedge_block` documents.
    claude["stop_hook_active"] = False
    result = run_hook(project_dir, "editor-step-hook.py", claude)
    try:
        doc = json.loads((result.stdout if result else "") or "")
    except ValueError:
        doc = None
    if isinstance(doc, dict) and doc.get("decision") == "block" and doc.get("reason"):
        return {"decision": "continue", "reason": doc["reason"]}
    # Only a turn that really ends is reported: a `continue` keeps the agent
    # working, and reporting it would start the next scheduled plan on top.
    post_idle_hook(project_dir, "stop")
    return {}


def main():
    event = sys.argv[1] if len(sys.argv) > 1 else ""
    try:
        raw = sys.stdin.read()
        payload = json.loads(raw) if raw.strip() else {}
        if not isinstance(payload, dict):
            payload = {}
    except ValueError:
        payload = {}
    project_dir = project_dir_from(payload)
    try:
        # A worktree helper's workspace is its worktree; the record it is
        # classified against lives in the project the worktree belongs to.
        state_dir = subagents.main_project_dir(project_dir) if subagents else project_dir
        parent = helper_parent(state_dir, payload, event)
        if not parent:
            record_session(project_dir, payload)
            if background_tasks:  # before dispatch: the Stop verdict reads it
                background_tasks.note_event_if_active(
                    project_dir, event, payload, _write_json_atomic)
        if parent:
            answer = helper_answer(event, project_dir, payload, parent)
        elif event == "PreToolUse":
            post_idle_hook(project_dir, "pre-tool-use")
            answer = pre_tool_use(project_dir, payload)
        elif event == "PostToolUse":
            answer = post_tool_use(project_dir, payload)
        elif event == "PreInvocation":
            # `invocationNum` counts model invocations within one execution;
            # only the first stands in for UserPromptSubmit, or the step
            # context would be re-injected on every step of the turn.
            # Every invocation, not only the first: each model step is a sign
            # of life for the liveness window.
            first = payload.get("invocationNum", 0) in (0, None)
            track_conversation(project_dir, "PreInvocation", payload, first_invocation=first)
            if first:
                if polling:  # a new turn may check each task's status once again
                    polling.reset(project_dir, payload, _write_json_atomic)
                post_idle_hook(project_dir, "user-prompt-submit")
                answer = context_event(project_dir, payload, "UserPromptSubmit")
            else:
                answer = {}
            # Held PostToolUse notices go out on EVERY invocation: the one
            # after a tool call is the first the agent can read.
            answer = with_injected(answer, take_held_notices(project_dir, payload))
        elif event == "SessionStart":
            answer = context_event(project_dir, payload, "SessionStart")
        elif event == "Stop":
            answer = stop(project_dir, payload)
        else:
            answer = {}
    except Exception as e:  # never fail the agent over a shim bug
        sys.stderr.write(f"antigravity-hook: {e}\n")
        answer = {"decision": "allow"} if event == "PreToolUse" else {}
    print(json.dumps(answer))


if __name__ == "__main__":
    main()
