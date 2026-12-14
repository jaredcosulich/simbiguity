"""The Antigravity shim's turn-transition report to the editor's
`/api/idle-hook` — the same request Claude's settings curl sends
(`install.rs::idle_hook_command`).

Split out of `antigravity-hook.py`, which had grown past its size budget.
"""

import json
import os
import subprocess
import urllib.request

SESSION_TOKEN_REL = os.path.join(".codeyam", "session-token")
IDLE_HOOK_TIMEOUT_SECS = 3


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
