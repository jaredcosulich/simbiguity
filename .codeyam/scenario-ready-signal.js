// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.31  protocol: 1  build: 41055145ef069e0670c586e0565973480fa92708  source-sha256: ccae72ef47ac8881e2e48b60d588a164afecbedb2bf9f475b6e3171a5940af1e
// npm/scenario-ready-signal.js — the app's declared "ready to shoot" signal.
//
// Split out of scenario-check.js: how a capture learns which readiness it
// waits on (`capture.readySignal` / `capture.readyTimeoutMs` in
// `.codeyam/stack.json`, or a signal injected through config), and the issue
// and warning it reports about that signal. The wait itself
// (`waitForReadySignal`) stays with the other page waits in
// scenario-playwright.js. `crates/control-api/src/capture_ready_signal.rs`
// mirrors `resolveReadySignal` on the editor side.
//
// Stack assumption: browser-captured stacks only — the signal is a JS
// expression polled in the page.

const fs = require("fs");
const path = require("path");
const { createIssue } = require("./scenario-issues");
const { captureClockTimeoutNote } = require("./scenario-capture-clock");

// A cold wasm compile under software WebGL (SwiftShader on a GPU-less VM) is
// slow, so the default wait for an app's ready signal is generous.
const DEFAULT_READY_TIMEOUT_MS = 30000;

// Normalize a declared ready signal: `readySignal` is a JS expression polled in
// the page until truthy; `readyTimeoutMs` bounds the wait. A missing, empty, or
// non-string signal means "no signal declared" (null), and a missing or
// non-positive timeout falls back to the default. A timeout declared with no
// signal bounds nothing, so it is reported back as `ignoredTimeoutMs` for
// `readyTimeoutWithoutSignalWarning`; the key is present only then.
function resolveReadySignal(source) {
  const signal =
    source && typeof source.readySignal === "string" && source.readySignal.trim()
      ? source.readySignal.trim()
      : null;
  const declaredTimeout =
    source && typeof source.readyTimeoutMs === "number" && source.readyTimeoutMs > 0
      ? source.readyTimeoutMs
      : null;
  const timeoutMs = declaredTimeout === null ? DEFAULT_READY_TIMEOUT_MS : declaredTimeout;
  if (signal === null && declaredTimeout !== null) {
    return { signal, timeoutMs, ignoredTimeoutMs: declaredTimeout };
  }
  return { signal, timeoutMs };
}

// The capture warning for a `capture.readyTimeoutMs` declared without a
// `capture.readySignal`: the timeout only bounds the wait for a declared
// signal, so on its own it changes nothing — including a capture that hangs
// in its clock freeze, which is where an author tends to reach for it.
function readyTimeoutWithoutSignalWarning(ignoredTimeoutMs) {
  return (
    `ready-timeout-without-signal: capture.readyTimeoutMs (${ignoredTimeoutMs}ms) is set ` +
    `in .codeyam/stack.json but capture.readySignal is not, so the timeout has no effect — ` +
    `it only bounds the wait for a declared ready signal. Declare capture.readySignal, ` +
    `or remove capture.readyTimeoutMs.`
  );
}

// Read the app's declared readiness from `.codeyam/stack.json`
// (`capture.readySignal` / `capture.readyTimeoutMs`), beside the loading
// markers and for the same reason: only the app knows when a canvas it paints
// into is done — its pixels never move `innerHTML`, so DOM stability cannot
// tell. Never throws; an unreadable stack.json declares no signal.
function readStackReadySignal() {
  return resolveReadySignal(readStackCaptureBlock());
}

// The `capture` block of `.codeyam/stack.json` (relative to `cwd`), or null
// when the file is absent, unparseable, or declares no block. Never throws, so
// every capture setting read through it falls back to its default.
function readStackCaptureBlock(cwd = ".") {
  try {
    const raw = fs.readFileSync(path.join(cwd, ".codeyam", "stack.json"), "utf8");
    const stack = JSON.parse(raw);
    return (stack && stack.capture) || null;
  } catch (_) {
    return null;
  }
}

// The readiness this capture waits on: a `readySignal` injected through config
// (unit tests, and any caller that knows better) wins; otherwise stack.json's.
function resolveCaptureReadiness(config, readStack = readStackReadySignal) {
  return config && typeof config.readySignal === "string"
    ? resolveReadySignal(config)
    : readStack();
}

// `resolveCaptureReadiness`, plus the one thing worth telling the author about
// it before the wait: a declared timeout with no signal to bound, pushed onto
// `warnings` as `readyTimeoutWithoutSignalWarning`.
function captureReadinessNoting(config, warnings, readStack = readStackReadySignal) {
  const readiness = resolveCaptureReadiness(config, readStack);
  if (readiness.ignoredTimeoutMs) {
    warnings.push(readyTimeoutWithoutSignalWarning(readiness.ignoredTimeoutMs));
  }
  return readiness;
}

// Playwright's own default time limit for one `page.screenshot`, which every
// capture shot ran on before a project could declare its own.
const DEFAULT_SCREENSHOT_TIMEOUT_MS = 30000;

// The time limit for one capture screenshot. An explicit positive
// `declaredMs` (`capture.screenshotTimeoutMs`) wins. Otherwise it follows the
// ready wait of a declared signal, never below Playwright's 30 s: a page slow
// enough to need a long ready wait is the page whose frames are slow to
// rasterize (WebGL on SwiftShader). With no signal it stays at 30 s.
// `crates/control-api/src/capture_screenshot_budget.rs` mirrors this rule.
function resolveScreenshotTimeoutMs(declaredMs, readiness) {
  if (typeof declaredMs === "number" && declaredMs > 0) return declaredMs;
  if (readiness && readiness.signal) {
    return Math.max(DEFAULT_SCREENSHOT_TIMEOUT_MS, readiness.timeoutMs);
  }
  return DEFAULT_SCREENSHOT_TIMEOUT_MS;
}

// `capture.screenshotTimeoutMs` from `.codeyam/stack.json`, or null when it is
// absent or the file is unreadable. Never throws.
function readStackScreenshotTimeoutMs() {
  const capture = readStackCaptureBlock();
  const declared = capture && capture.screenshotTimeoutMs;
  return typeof declared === "number" ? declared : null;
}

// The screenshot time limit this capture uses: a `screenshotTimeoutMs`
// injected through config wins, otherwise stack.json's, resolved against the
// capture's `readiness` (so `recapture-stale --ready-timeout-secs`, which
// injects a longer ready wait, raises it too).
function captureScreenshotTimeoutMs(config, readiness, readStack = readStackScreenshotTimeoutMs) {
  const declared =
    config && typeof config.screenshotTimeoutMs === "number"
      ? config.screenshotTimeoutMs
      : readStack();
  return resolveScreenshotTimeoutMs(declared, readiness);
}

// The failure for a ready signal that never turned truthy. Names the expression
// and the wait, and points at the one thing the author controls: their app
// never set the signal (or the expression/timeout in stack.json is wrong).
// When the capture clock ran (`readiness.clock`, from `waitForReadySignal`),
// it also reports virtual vs real time, and — when virtual time fell under
// half of real — names the clock as the bottleneck and the ways out.
function readySignalTimeoutIssue(readiness, url) {
  return createIssue(
    "ready-signal",
    `App never signalled ready: \`${readiness.signal}\` was still falsy after ${readiness.timeoutMs}ms. Your app never set its ready signal — set it once the first frame is painted, or fix capture.readySignal / capture.readyTimeoutMs in .codeyam/stack.json${captureClockTimeoutNote(readiness.clock)}`,
    { url },
  );
}

module.exports = {
  DEFAULT_READY_TIMEOUT_MS,
  DEFAULT_SCREENSHOT_TIMEOUT_MS,
  resolveScreenshotTimeoutMs,
  captureScreenshotTimeoutMs,
  resolveReadySignal,
  readyTimeoutWithoutSignalWarning,
  readStackReadySignal,
  readStackCaptureBlock,
  resolveCaptureReadiness,
  captureReadinessNoting,
  readySignalTimeoutIssue,
};

// Pixel-path script: its code and this number both feed the capture pipeline
// id. Bump the number for a change that alters pixels without changing code.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
