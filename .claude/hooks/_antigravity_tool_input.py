"""Antigravity tool calls translated to the Claude Code shape the shared
`.claude/hooks/` pretool and step hooks speak: the tool name through
TOOL_NAME_MAP and the PascalCase arguments through `to_claude_tool_input`.

Split out of `antigravity-hook.py`, which had grown past its size budget. The
shim imports these names, so `hook.to_claude_tool_input` and friends still
resolve on the shim module.
"""

import json
import os
import sys

# The ask_question translation is installed beside this file. Guarded: without
# it an `ask_question` call keeps its Antigravity question shape.
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
try:
    import _antigravity_ask_question as ask_question
except ImportError:
    ask_question = None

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


def translate_call(payload):
    """The payload's `toolCall` as `(name, claude_name, claude_input)`: its
    Antigravity tool name ("" when absent), the Claude tool name the hooks
    match on, and the Claude-shaped input."""
    call = payload.get("toolCall") or {}
    name = call.get("name") or ""
    return name, TOOL_NAME_MAP.get(name, name), claude_tool_input(name, call.get("args"))
