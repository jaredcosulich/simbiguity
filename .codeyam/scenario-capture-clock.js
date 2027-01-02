// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.31  protocol: 1  build: 41055145ef069e0670c586e0565973480fa92708  source-sha256: 5ca4ff348339594e557372cac67e930580fc57313800aaf9b94059de2f571564
// npm/scenario-capture-clock.js — deterministic time for a browser capture.
//
// A page that animates (a running simulation, a clock, a live chart) used to
// be shot at whatever moment the screenshot landed, so every recapture of the
// same scenario produced different pixels. This module gives the capture one
// defined instant instead:
//
//   1. Before the first navigation the context's clock is installed and held
//      at a fixed epoch (`installCaptureClock`), and a lockstep driver in each
//      frame (`captureClockDriverInit`) advances it one 16 ms step per real
//      16 ms, firing every timer and animation frame in order. Time keeps
//      moving, so the app's own timers (debounces, polling, a query library's
//      setTimeout(0)) behave as they do today while the page settles — but no
//      animation frame is ever skipped, so frames-run-per-virtual-instant is
//      the same on every capture.
//   2. Right before the shot each frame's driver is stopped and the clock run
//      forward to the next multiple of `CAPTURE_CLOCK_QUANTUM_MS` of that
//      frame's own time (`freezeCaptureClock`). Two captures that settled at
//      different real moments inside the same quantum land on the same virtual
//      instant, with the same number of animation frames run.
//   3. What the clock cannot reach (a CSS animation, a loop driven by
//      something other than timers) still moves. `chooseCapturedFrame`, in
//      scenario-frame-choice.js, takes a second shot when the new frame
//      differs from the committed one, and a frame that changes between two
//      shots of a paused clock is reported as non-deterministic, with the
//      committed frame kept, not recommitted.
//
// Stack assumption: browser-captured stacks only (Playwright's `clock` API).
// Native-simulator and TUI captures have their own deterministic paths and
// never load this module.

const fs = require("fs");
const path = require("path");
const { logCaptureTiming } = require("./scenario-capture-timing");

// The instant every frozen capture starts from. Fixed, so a page that prints
// the date or "N minutes ago" renders the same text on every capture.
const CAPTURE_CLOCK_EPOCH_MS = Date.UTC(2026, 0, 1, 12, 0, 0);

// The virtual-time grid a frozen frame is shot on. A capture settles in a few
// real seconds, so most captures of a scenario fall inside one quantum and
// share its boundary; a larger quantum makes that likelier but runs more of
// the page's animation frames before each shot.
const CAPTURE_CLOCK_QUANTUM_MS = 5000;

// Virtual milliseconds the lockstep driver advances per real step — one
// animation frame of Playwright's 16 ms frame grid.
const CAPTURE_CLOCK_STEP_MS = 16;

// Virtual milliseconds a capture runs after a scenario's last interaction
// before it shoots (see `advanceCaptureClock`). Long enough for a JS-driven
// open animation to finish; shorter than the common 2 s reset of a transient
// confirmation ("Copied ✓", a toast), so that state is what gets captured.
const POST_INTERACTION_BUDGET_MS = 1000;

// Real milliseconds one frame's in-page clock work (the freeze's run to the
// grid, a post-interaction advance) may take before the capture gives up on it
// and shoots on the clock where it stands. A page that keeps rescheduling a
// zero-delay timer (a GPU fence poll) advances virtual time 1 ms per real
// event-loop turn, so running 5000 virtual ms to the grid can outlast the 60 s
// capture timeout; this bound keeps it well inside.
const CAPTURE_CLOCK_FREEZE_DEADLINE_MS = 5000;

// Real milliseconds a frame gets, after its deadline, to notice the abort flag
// and return. The stepped run checks it every `CAPTURE_CLOCK_STEP_MS`, so this
// is ample; a frame still busy past it is abandoned, never awaited.
const CAPTURE_CLOCK_ABORT_GRACE_MS = 1000;

// Whether `.codeyam/stack.json` opts the whole project out of the frozen clock
// (`capture.realClock: true`), for an app that genuinely depends on real time.
// Never throws: an unreadable stack.json opts nothing out.
function readStackRealClock() {
  try {
    const raw = fs.readFileSync(path.join(".codeyam", "stack.json"), "utf8");
    const stack = JSON.parse(raw);
    return !!(stack && stack.capture && stack.capture.realClock === true);
  } catch (_) {
    return false;
  }
}

// Whether this capture freezes time: on by default, off when the scenario
// (`config.realClock`, the per-scenario allowance) or the stack opts out.
function resolveCaptureClock(config, readStack = readStackRealClock) {
  const optedOut = !!(config && config.realClock === true) || readStack();
  return { frozen: !optedOut };
}

// Install the fixed clock on `target` — a fresh capture context — before its
// first navigation, with the lockstep driver ahead of it (see
// `captureClockDriverInit`). A target with no `clock` (a mock, or the
// page-scoped warm target, whose clock would outlive this capture on the
// persistent context) installs nothing. Returns whether a clock was installed.
async function installCaptureClock(target, plan) {
  if (!plan.frozen || !target || !target.clock) return false;
  if (typeof target.clock.install !== "function") return false;
  // Order matters: the driver must save the browser's real timer before the
  // clock's own init script replaces it.
  await target.addInitScript(captureClockDriverInit, CAPTURE_CLOCK_STEP_MS);
  await target.clock.install({ time: CAPTURE_CLOCK_EPOCH_MS });
  // Held at the epoch until the driver's first step, so every document's
  // scripts start at the same virtual instant — a real-time gap here would
  // shift the page's animation-frame grid by a capture-dependent amount.
  await target.clock.pauseAt(CAPTURE_CLOCK_EPOCH_MS);
  return true;
}

// Init script (page function): drive this frame's installed clock in lockstep,
// `stepMs` of virtual time per `stepMs` of real time, from the document's
// DOMContentLoaded (the first macrotask, for a document already parsed) until
// the freeze stops it.
//
// Why not leave the clock on Playwright's real-time sync: that sync moves the
// clock to the present BEFORE it fires the timers that fell due, so a late
// animation frame asks for its successor on the grid slot after "now" and the
// slots in between are skipped. How many are skipped depends on how busy the
// main thread was, so a page that counts its frames rendered a different count
// on every capture. `runFor` fires every due timer at its own instant, in
// order, so under the driver the frames run per virtual millisecond are fixed.
// Virtual time keeps moving the whole while, so a `setTimeout(0)` still fires
// (a clock paused from navigation would stall it). Virtual time may lag real
// time on a busy page — the frame count per virtual instant is what must hold.
//
// Stack assumption: same Playwright internal as `freezeFrameClockInPage`; when
// it is absent the driver stops at once and the page keeps the real-time sync.
function captureClockDriverInit(stepMs) {
  const realSetTimeout = globalThis.setTimeout.bind(globalThis);
  // `virtualMs` / `steps` record how far the driver has moved virtual time, so
  // a ready timeout can say whether the clock (slow frames) or the app is the
  // bottleneck (`readClockDriverProgress`).
  const driver = {
    started: false,
    running: true,
    idle: Promise.resolve(),
    virtualMs: 0,
    steps: 0,
  };
  globalThis.__codeyamClockDriver = driver;
  const start = async () => {
    const clock = globalThis.__pwClock && globalThis.__pwClock.controller;
    if (!clock || !driver.running) {
      driver.running = false;
      return;
    }
    // No pause here: `installCaptureClock` already holds the clock at the
    // epoch. A `pauseAt(Date.now())` would floor the clock's fractional time to
    // a whole millisecond without moving its ticks, shifting the date against
    // the frame grid by a capture-dependent fraction.
    driver.started = true;
    while (driver.running) {
      driver.idle = clock.runFor(stepMs);
      await driver.idle;
      driver.virtualMs += stepMs;
      driver.steps += 1;
      await new Promise((resolve) => realSetTimeout(resolve, stepMs));
    }
  };
  // Hold virtual time until the document has parsed. Stepping from the first
  // macrotask let a page's first script start a load-dependent number of steps
  // in (16-26 ms measured on a loaded host), shifting its animation frames
  // against the grid by one, so the same frozen instant showed a different
  // frame count. Parsing waits on no timer, so nothing stalls on the hold.
  const doc = globalThis.document;
  if (doc && doc.readyState === "loading") {
    doc.addEventListener("DOMContentLoaded", () => realSetTimeout(start, 0), { once: true });
  } else {
    realSetTimeout(start, 0);
  }
}

// Page function: stop this frame's installed clock where it stands, then run
// it — every due timer and animation frame, in order — to the next multiple of
// `quantumMs` of the frame's own time. A running lockstep driver is stopped and
// its in-flight step awaited (between steps the clock is already paused);
// without one, the real-time sync is paused. Stopping and reading the time in
// the page is what makes it exact: a pause sent from outside would land a few
// milliseconds late and skip the frames in between. Returns false when no
// Playwright clock is installed in this frame.
//
// Before the run, the wall clock is re-anchored to `epochMs` plus the frame's
// ticks. Playwright keeps the two apart, and the offset between them picks up
// a capture-dependent fraction of a millisecond before the page's scripts run,
// so a page printing the time read 09.999 on one capture and 10.000 on the
// next. Re-anchored, the date at the boundary is exactly `epochMs + boundary`.
// Setting the wall clock moves no timer: timers are keyed on ticks.
//
// The run goes in `stepMs` chunks toward the absolute boundary, with a real
// event-loop turn between chunks, and stops early when the capture sets
// `globalThis.__codeyamClockAbort` (its deadline passed, see `inEveryFrame`).
// One `runFor` to the boundary fires the same timers in the same order — each
// timer moves the clock to its own instant either way — but cannot be
// interrupted: a page that keeps rescheduling a zero-delay timer (a GPU fence
// poll) moves it 1 virtual ms per real turn, so 5000 virtual ms outlasted the
// capture's 60 s timeout. A frame stopped early is still paused, just short
// of the grid.
//
// Stack assumption: reaches `globalThis.__pwClock.controller`, the in-page half
// of Playwright's clock (pinned at 1.58.2), and `__pwClock.builtins.setTimeout`,
// the browser's real timer it saved. Their absence is a no-op (no clock) or an
// unyielded chunk (no builtins), never an error, so a Playwright that renames
// them degrades to today's behavior.
async function freezeFrameClockInPage({ quantumMs, epochMs, stepMs }) {
  const clock = globalThis.__pwClock && globalThis.__pwClock.controller;
  if (!clock) return false;
  globalThis.__codeyamClockAbort = false;
  const driver = globalThis.__codeyamClockDriver;
  if (driver) driver.running = false;
  if (driver && driver.started) await driver.idle;
  else await clock.pauseAt(Date.now());
  const ticks = performance.now();
  clock.setSystemTime(epochMs + ticks);
  const target = Math.ceil((ticks + 1) / quantumMs) * quantumMs;
  const builtins = globalThis.__pwClock.builtins;
  const realSetTimeout = builtins && builtins.setTimeout;
  while (!globalThis.__codeyamClockAbort) {
    const remaining = target - performance.now();
    // `!(> 0)`, not `<= 0`: a NaN (a malformed argument) ends the run too.
    if (!(remaining > 0)) break;
    await clock.runFor(Math.min(stepMs, remaining));
    if (realSetTimeout) await new Promise((resolve) => realSetTimeout(resolve, 0));
  }
  return true;
}

// Page function: stop this frame's clock where it stands (as
// `freezeFrameClockInPage` does, without the run to the grid), then run it —
// every due timer and animation frame, in order — `ms` further, and leave it
// stopped. A frame already held just runs on; a document that loaded after the
// hold (the interaction navigated) has its fresh driver stopped first, so no
// frame keeps moving into the shot. Returns false when no Playwright clock is
// installed in this frame. Runs in `stepMs` chunks and honours the abort flag,
// as `freezeFrameClockInPage` does and for the same reason.
//
// Stack assumption: same Playwright internals as `freezeFrameClockInPage`.
async function advanceFrameClockInPage({ ms, stepMs }) {
  const clock = globalThis.__pwClock && globalThis.__pwClock.controller;
  if (!clock) return false;
  globalThis.__codeyamClockAbort = false;
  const driver = globalThis.__codeyamClockDriver;
  if (driver) driver.running = false;
  if (driver && driver.started) await driver.idle;
  else await clock.pauseAt(Date.now());
  const target = performance.now() + ms;
  const builtins = globalThis.__pwClock.builtins;
  const realSetTimeout = builtins && builtins.setTimeout;
  while (!globalThis.__codeyamClockAbort) {
    const remaining = target - performance.now();
    if (!(remaining > 0)) break; // NaN ends the run, as in the freeze
    await clock.runFor(Math.min(stepMs, remaining));
    if (realSetTimeout) await new Promise((resolve) => realSetTimeout(resolve, 0));
  }
  return true;
}

// Page function: tell this frame's stepped clock run to stop at its next step.
function abortFrameClockInPage() {
  globalThis.__codeyamClockAbort = true;
  return true;
}

// Page function: let this frame's clock run in real time again.
function resumeFrameClockInPage() {
  const clock = globalThis.__pwClock && globalThis.__pwClock.controller;
  if (!clock) return false;
  clock.resume();
  return true;
}

// Resolve with `TIMED_OUT` after `ms` real milliseconds, or with `promise`'s
// value if it settles first. The timer is cleared either way, so a fast frame
// leaves nothing keeping the process alive.
const TIMED_OUT = Symbol("timed-out");
async function withinRealMs(promise, ms) {
  let timer;
  const expiry = new Promise((resolve) => {
    timer = setTimeout(() => resolve(TIMED_OUT), ms);
  });
  try {
    return await Promise.race([promise, expiry]);
  } finally {
    clearTimeout(timer);
  }
}

// A frame's URL for a timeout record; a detached frame answers "".
function frameUrlOf(frame) {
  try {
    return typeof frame.url === "function" ? frame.url() : "";
  } catch (_) {
    return "";
  }
}

// Run `fn` in every frame of `page`, counting the frames where it returned
// true. A frame that cannot be evaluated (detached, mid-navigation) is skipped:
// a missed freeze costs determinism, never the capture. That holds for a frame
// that never returns too: past `deadlineMs` of real time the frame is told to
// abort its stepped clock run (`abortFrameClockInPage`), given `graceMs`
// (`CAPTURE_CLOCK_ABORT_GRACE_MS`) to come back — and counted if it does,
// since its clock is then paused where it stopped — and otherwise abandoned.
// Each frame that hit the deadline is pushed onto `timedOut` (when given) as
// `{ frameUrl, timedOut: true }`, for the caller's warning.
async function inEveryFrame(
  page,
  fn,
  arg,
  {
    deadlineMs = CAPTURE_CLOCK_FREEZE_DEADLINE_MS,
    graceMs = CAPTURE_CLOCK_ABORT_GRACE_MS,
    timedOut = null,
  } = {},
) {
  let count = 0;
  for (const frame of page.frames()) {
    let run;
    try {
      run = Promise.resolve(frame.evaluate(fn, arg)).catch(() => false);
    } catch (_) {
      continue; // skipped — see above
    }
    let result = await withinRealMs(run, deadlineMs);
    if (result === TIMED_OUT) {
      if (timedOut) timedOut.push({ frameUrl: frameUrlOf(frame), timedOut: true });
      try {
        await withinRealMs(
          Promise.resolve(frame.evaluate(abortFrameClockInPage)).catch(() => false),
          graceMs,
        );
      } catch (_) {
        /* best effort: the frame is abandoned below either way */
      }
      result = await withinRealMs(run, graceMs);
    }
    if (result !== TIMED_OUT && result) count += 1;
  }
  return count;
}

// Freeze every frame's clock on the quantum grid. Returns how many froze;
// frames that hit the real-time deadline are pushed onto `timedOut`.
function freezeCaptureClock(page, quantumMs = CAPTURE_CLOCK_QUANTUM_MS, { timedOut } = {}) {
  return inEveryFrame(
    page,
    freezeFrameClockInPage,
    { quantumMs, epochMs: CAPTURE_CLOCK_EPOCH_MS, stepMs: CAPTURE_CLOCK_STEP_MS },
    { timedOut },
  );
}

// The capture warning for frames whose clock could not reach its target within
// the deadline. Names the likely cause and the knob that actually applies
// (`capture.realClock`); `readyTimeoutMs` bounds only a declared ready signal,
// so it is deliberately never suggested.
function clockFreezeTimeoutWarning(timedOut, deadlineMs = CAPTURE_CLOCK_FREEZE_DEADLINE_MS) {
  const urls = timedOut.map((entry) => entry.frameUrl).filter(Boolean);
  const where = urls.length > 0 ? ` (${urls.join(", ")})` : "";
  return (
    `clock-freeze-timeout: the capture clock could not run to its target instant ` +
    `within ${deadlineMs}ms in ${timedOut.length} frame(s)${where} — the page kept ` +
    `scheduling timers (a GPU fence poll from setTimeout does this); shot on the ` +
    `clock where it stood. If this page depends on real time, set ` +
    `\`capture.realClock: true\` in .codeyam/stack.json.`
  );
}

// Report a freeze whose frames hit the deadline: one `clockFreezeTimeoutWarning`
// on the capture's `warnings`, and a `clock-freeze` timing row naming the
// frames and the real time the freeze took. Nothing when none timed out.
function reportClockFreezeTimeout(timedOut, elapsedMs, warnings, log = logCaptureTiming) {
  if (timedOut.length === 0) return;
  warnings.push(clockFreezeTimeoutWarning(timedOut));
  log("clock-freeze", {
    outcome: "timed-out",
    frames: timedOut.map((entry) => entry.frameUrl),
    elapsedMs,
  });
}

// Run every frame's clock `ms` of virtual time past where it was held, and
// leave it stopped there for the settle check and the shot. Paired with a
// `freezeCaptureClock` just before a scenario's last interaction, the captured
// frame is the page exactly `ms` after that interaction on every capture.
// Returns how many frames advanced; frames that hit the real-time deadline are
// pushed onto `timedOut`.
function advanceCaptureClock(page, ms = POST_INTERACTION_BUDGET_MS, { timedOut } = {}) {
  return inEveryFrame(
    page,
    advanceFrameClockInPage,
    { ms, stepMs: CAPTURE_CLOCK_STEP_MS },
    { timedOut },
  );
}

// The `{ hold, advance }` pair that pins a capture's shot to a fixed virtual
// budget after its last interaction, or null when the scenario runs on real
// time — there is no virtual clock to hold, so the shot keeps its old timing.
// Frames either call timed out on are pushed onto `timedOut`.
function finalStepClockFor(page, config, readStack = readStackRealClock, { timedOut } = {}) {
  if (!resolveCaptureClock(config, readStack).frozen) return null;
  return {
    hold: () => freezeCaptureClock(page, CAPTURE_CLOCK_QUANTUM_MS, { timedOut }),
    advance: () => advanceCaptureClock(page, POST_INTERACTION_BUDGET_MS, { timedOut }),
  };
}

// Hand every frame its real-time clock back after the shot, so anything that
// runs afterwards (a flow's next step, a post-shot probe) sees a live page.
function resumeCaptureClock(page) {
  return inEveryFrame(page, resumeFrameClockInPage);
}

// How far the capture clock driver (`captureClockDriverInit`) moved virtual
// time, against `realMs` of real time: `{virtualMs, realMs, steps}`, or null
// when no driver ever started in `target` (a `realClock` scenario, a page
// without Playwright's clock) or the page cannot answer (closed, crashed).
// Best-effort by design: it only enriches a timeout message.
async function readClockDriverProgress(target, realMs) {
  try {
    const progress = await target.evaluate(() => {
      const driver = globalThis.__codeyamClockDriver;
      return driver && driver.started
        ? { virtualMs: driver.virtualMs, steps: driver.steps }
        : null;
    });
    return progress && typeof progress.virtualMs === "number"
      ? { virtualMs: progress.virtualMs, realMs, steps: progress.steps }
      : null;
  } catch (_) {
    return null;
  }
}

// The ready-timeout addendum for a capture that ran under the capture clock;
// empty without clock data. Virtual time under half of real means each frame
// took over twice its 16 ms budget, so the clock, not the app, ran out.
// Matches `nondeterministicWarning`'s `realClock` wording.
function captureClockTimeoutNote(clock) {
  if (!clock || typeof clock.virtualMs !== "number" || typeof clock.realMs !== "number") {
    return "";
  }
  const secs = (ms) => `${(ms / 1000).toFixed(1)}s`;
  const progress = `. The capture clock reached ${secs(clock.virtualMs)} of virtual time in ${secs(clock.realMs)} real (${clock.steps} frames)`;
  if (clock.virtualMs >= clock.realMs / 2) return progress;
  return (
    `${progress}. Frames are slower than real time here, so the clock, not the app, ran out: ` +
    `set \`realClock: true\` on the scenario (or \`capture.realClock\` in .codeyam/stack.json), ` +
    `or raise capture.readyTimeoutMs — see docs/stack-json-schema.md#the-capture-clock-and-realclock`
  );
}

module.exports = {
  CAPTURE_CLOCK_EPOCH_MS,
  CAPTURE_CLOCK_QUANTUM_MS,
  CAPTURE_CLOCK_STEP_MS,
  POST_INTERACTION_BUDGET_MS,
  CAPTURE_CLOCK_FREEZE_DEADLINE_MS,
  CAPTURE_CLOCK_ABORT_GRACE_MS,
  TIMED_OUT,
  readStackRealClock,
  resolveCaptureClock,
  installCaptureClock,
  captureClockDriverInit,
  freezeFrameClockInPage,
  resumeFrameClockInPage,
  freezeCaptureClock,
  advanceFrameClockInPage,
  abortFrameClockInPage,
  withinRealMs,
  frameUrlOf,
  inEveryFrame,
  advanceCaptureClock,
  clockFreezeTimeoutWarning,
  reportClockFreezeTimeout,
  finalStepClockFor,
  resumeCaptureClock,
  readClockDriverProgress,
  captureClockTimeoutNote,
};

// Pixel-path script: its code and this number both feed the capture pipeline
// id. Bump the number for a change that alters pixels without changing code.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
