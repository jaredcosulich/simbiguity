// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.31  protocol: 1  build: 41055145ef069e0670c586e0565973480fa92708  source-sha256: 3661a8720cc55a1f12f97ceef2828cc7e8db9fe5f351571589c816f82f9a0392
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
const { AsyncLocalStorage } = require("async_hooks");

const TIMING_LOG_DIR = ".codeyam/logs";
const TIMING_LOG_PATH = `${TIMING_LOG_DIR}/capture-timing.log`;

// Which capture a line belongs to. Several captures interleave in one file
// (`--concurrency`, or one worker serving many), so a line with no owner
// cannot be attributed to the slug that timed out. The owner is the capture's
// `outputPath`, set once at capture start and carried by the async context,
// so no caller threads it through and concurrent captures in one process
// never stamp each other's lines.
const captureIdentity = new AsyncLocalStorage();

function runWithCaptureIdentity(outputPath, fn) {
  if (!outputPath) return fn();
  return captureIdentity.run(outputPath, fn);
}

function logCaptureTiming(phase, data) {
  try {
    const capture = captureIdentity.getStore();
    const stamped = capture ? { capture, ...data } : data;
    const line = `[${new Date().toISOString()}] [capture-timing] phase=${phase} ${JSON.stringify(
      stamped,
    )}\n`;
    fs.mkdirSync(TIMING_LOG_DIR, { recursive: true });
    fs.appendFileSync(TIMING_LOG_PATH, line);
  } catch (_) {
    /* diagnostics must never break a capture */
  }
}

// Bracket one phase with a `started` line and an end line (`endOutcome`, or
// `failed` with its error, which is rethrown). A capture killed inside the
// phase leaves the `started` line with no end, and the editor reads that open
// line as the phase the capture stalled in.
async function timedPhase(phase, data, run, endOutcome = "ended") {
  const started = Date.now();
  logCaptureTiming(phase, { ...data, outcome: "started" });
  try {
    const result = await run();
    logCaptureTiming(phase, { ...data, outcome: endOutcome, elapsedMs: Date.now() - started });
    return result;
  } catch (error) {
    logCaptureTiming(phase, {
      ...data,
      outcome: "failed",
      elapsedMs: Date.now() - started,
      error: String((error && error.message) || error),
    });
    throw error;
  }
}

// One screenshot call as `phase=screenshot`: without it a capture stuck
// rasterizing its frame was indistinguishable from a hung server.
function timedScreenshot(shot, take) {
  return timedPhase("screenshot", { shot }, take);
}

// A `shoot` function for a capture that may take several shots of one frame:
// each call is a `timedScreenshot` numbered 1, 2, … so the editor can name
// which shot stalled.
function timedShooter(take) {
  let shot = 0;
  return () => timedScreenshot(++shot, take);
}

module.exports = {
  logCaptureTiming,
  runWithCaptureIdentity,
  timedPhase,
  timedScreenshot,
  timedShooter,
};

// Diagnostic script: only this number feeds the capture pipeline id. Bump it
// for a change that alters what a capture reports.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
