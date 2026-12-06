// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.7  protocol: 1  build: d961b14a21549c26f2b199c7fefc6ad6864d384d  source-sha256: 9e5b99a8b56444df8b021ed3fc0de868c98f4e4fff55fe2d09bacedcb4c50da9
const fs = require("fs");

// PROTOTYPE (improve35 capture diagnostics): append a per-phase timing line to
// a file so we can see WHERE a slow/timed-out capture spends its budget — even
// when the editor kills this script on timeout (stderr is lost then, but the
// file survives because each line is flushed synchronously). The cwd is the
// project dir (scenario_check.rs sets `.current_dir(project_dir)`), so this
// lands at `<project>/.codeyam/logs/capture-timing.log`. Diagnostics only —
// never throws, never affects the capture result.
//
// The directory is created on every call: `.codeyam/logs/` is gitignored, so a
// fresh checkout (CI) has no such directory and every append used to be
// swallowed by the catch below, recording nothing. Not cached behind a flag:
// the path is cwd-relative, so a flag set under one cwd would skip the mkdir
// under the next (a test that chdirs to a fresh temp dir).
const TIMING_LOG_DIR = ".codeyam/logs";
const TIMING_LOG_PATH = `${TIMING_LOG_DIR}/capture-timing.log`;

function logCaptureTiming(phase, data) {
  try {
    const line = `[${new Date().toISOString()}] [capture-timing] phase=${phase} ${JSON.stringify(
      data,
    )}\n`;
    fs.mkdirSync(TIMING_LOG_DIR, { recursive: true });
    fs.appendFileSync(TIMING_LOG_PATH, line);
  } catch (_) {
    /* diagnostics must never break a capture */
  }
}

module.exports = { logCaptureTiming };

// Diagnostic script: only this number feeds the capture pipeline id. Bump it
// for a change that alters what a capture reports.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
