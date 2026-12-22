// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.30  protocol: 1  build: 2cd6f9e5bb833b6462622f5f8d273d83f2611ae2  source-sha256: 1e3fb8cc5d4a11f87f7bae9b17f11bb5adedc4bc45508a9fc4981bb72117424a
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
//      something other than timers) still moves. `chooseCapturedFrame` takes a
//      second shot when the new frame differs from the committed one, and a
//      frame that changes between two shots of a paused clock is reported as
//      non-deterministic, with the committed frame kept, not recommitted.
//
// Stack assumption: browser-captured stacks only (Playwright's `clock` API).
// Native-simulator and TUI captures have their own deterministic paths and
// never load this module.

const fs = require("fs");
const path = require("path");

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

// How long the non-determinism check waits between its two shots. Long enough
// for a CSS animation or a free-running loop to move a visible amount.
const NONDETERMINISM_RESHOOT_DELAY_MS = 300;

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
// Stack assumption: reaches `globalThis.__pwClock.controller`, the in-page half
// of Playwright's clock (pinned at 1.58.2). Its absence is a no-op, never an
// error, so a Playwright that renames it degrades to today's behavior.
async function freezeFrameClockInPage({ quantumMs, epochMs }) {
  const clock = globalThis.__pwClock && globalThis.__pwClock.controller;
  if (!clock) return false;
  const driver = globalThis.__codeyamClockDriver;
  if (driver) driver.running = false;
  if (driver && driver.started) await driver.idle;
  else await clock.pauseAt(Date.now());
  const ticks = performance.now();
  clock.setSystemTime(epochMs + ticks);
  await clock.runFor(Math.ceil((ticks + 1) / quantumMs) * quantumMs - ticks);
  return true;
}

// Page function: stop this frame's clock where it stands (as
// `freezeFrameClockInPage` does, without the run to the grid), then run it —
// every due timer and animation frame, in order — `ms` further, and leave it
// stopped. A frame already held just runs on; a document that loaded after the
// hold (the interaction navigated) has its fresh driver stopped first, so no
// frame keeps moving into the shot. Returns false when no Playwright clock is
// installed in this frame.
//
// Stack assumption: same Playwright internal as `freezeFrameClockInPage`.
async function advanceFrameClockInPage(ms) {
  const clock = globalThis.__pwClock && globalThis.__pwClock.controller;
  if (!clock) return false;
  const driver = globalThis.__codeyamClockDriver;
  if (driver) driver.running = false;
  if (driver && driver.started) await driver.idle;
  else await clock.pauseAt(Date.now());
  await clock.runFor(ms);
  return true;
}

// Page function: let this frame's clock run in real time again.
function resumeFrameClockInPage() {
  const clock = globalThis.__pwClock && globalThis.__pwClock.controller;
  if (!clock) return false;
  clock.resume();
  return true;
}

// Run `fn` in every frame of `page`, counting the frames where it returned
// true. A frame that cannot be evaluated (detached, mid-navigation) is skipped:
// a missed freeze costs determinism, never the capture.
async function inEveryFrame(page, fn, arg) {
  let count = 0;
  for (const frame of page.frames()) {
    try {
      if (await frame.evaluate(fn, arg)) count += 1;
    } catch (_) {
      /* skipped — see above */
    }
  }
  return count;
}

// Freeze every frame's clock on the quantum grid. Returns how many froze.
function freezeCaptureClock(page, quantumMs = CAPTURE_CLOCK_QUANTUM_MS) {
  return inEveryFrame(page, freezeFrameClockInPage, {
    quantumMs,
    epochMs: CAPTURE_CLOCK_EPOCH_MS,
  });
}

// Run every frame's clock `ms` of virtual time past where it was held, and
// leave it stopped there for the settle check and the shot. Paired with a
// `freezeCaptureClock` just before a scenario's last interaction, the captured
// frame is the page exactly `ms` after that interaction on every capture.
// Returns how many frames advanced.
function advanceCaptureClock(page, ms = POST_INTERACTION_BUDGET_MS) {
  return inEveryFrame(page, advanceFrameClockInPage, ms);
}

// The `{ hold, advance }` pair that pins a capture's shot to a fixed virtual
// budget after its last interaction, or null when the scenario runs on real
// time — there is no virtual clock to hold, so the shot keeps its old timing.
function finalStepClockFor(page, config, readStack = readStackRealClock) {
  if (!resolveCaptureClock(config, readStack).frozen) return null;
  return {
    hold: () => freezeCaptureClock(page),
    advance: () => advanceCaptureClock(page),
  };
}

// Hand every frame its real-time clock back after the shot, so anything that
// runs afterwards (a flow's next step, a post-shot probe) sees a live page.
function resumeCaptureClock(page) {
  return inEveryFrame(page, resumeFrameClockInPage);
}

// Whether the RGBA pixel starting at byte offset `i` differs between two
// decoded frames of the same size. Alpha counts: a fade is a visible change.
function pixelDiffers(left, right, i) {
  return (
    left.data[i] !== right.data[i] ||
    left.data[i + 1] !== right.data[i + 1] ||
    left.data[i + 2] !== right.data[i + 2] ||
    left.data[i + 3] !== right.data[i + 3]
  );
}

// The bounding box of the pixels that differ between two decoded frames, or
// null when they cannot be compared (undecodable, or different sizes — then
// the whole frame is the region).
function differingRegion(a, b, decode) {
  const left = decode(a);
  const right = decode(b);
  if (!left || !right) return null;
  if (left.width !== right.width || left.height !== right.height) {
    return { x: 0, y: 0, width: right.width, height: right.height, differingPixels: null };
  }
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -1;
  let maxY = -1;
  let differingPixels = 0;
  for (let y = 0; y < left.height; y++) {
    for (let x = 0; x < left.width; x++) {
      if (pixelDiffers(left, right, (y * left.width + x) * 4)) {
        differingPixels += 1;
        if (x < minX) minX = x;
        if (y < minY) minY = y;
        if (x > maxX) maxX = x;
        if (y > maxY) maxY = y;
      }
    }
  }
  if (differingPixels === 0) return null;
  return { x: minX, y: minY, width: maxX - minX + 1, height: maxY - minY + 1, differingPixels };
}

// The options every capture screenshot is taken with. A focused input,
// textarea or contenteditable blinks its text caret on a timer the browser
// owns: not a CSS animation, so `reducedMotion` does not stop it, and not a
// page timer, so the capture clock does not drive it. Shot as-is, two
// captures of one scenario differ by the caret alone and the frame never
// settles. `caret: "hide"` is Playwright's default today; it is pinned here so
// a scenario's determinism never rests on a library default. App-drawn
// cursors (a canvas terminal's block cursor) are outside its reach; those
// components must honour `prefers-reduced-motion` themselves.
const CAPTURE_SCREENSHOT_OPTIONS = Object.freeze({ fullPage: false, caret: "hide" });

// Decide which bytes this capture keeps. `shoot()` takes one screenshot and
// returns its PNG buffer; `committed` is the frame on disk before the capture
// (null for a first capture).
//
// A shot equal to the committed frame, or a first capture, is kept as is. A
// shot that differs gets a second one `delayMs` later: equal means the change
// is real and the new frame is kept; different means the page is still moving
// with its clock paused, so the change is noise — the committed bytes are kept
// and the verdict names the region that moved.
async function chooseCapturedFrame({
  shoot,
  committed,
  decode,
  delayMs = NONDETERMINISM_RESHOOT_DELAY_MS,
  wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
}) {
  const first = await shoot();
  if (!committed || first.equals(committed)) return { bytes: first, nondeterministic: null };
  await wait(delayMs);
  const second = await shoot();
  if (first.equals(second)) return { bytes: first, nondeterministic: null };
  return {
    bytes: committed,
    nondeterministic: { region: differingRegion(first, second, decode) },
  };
}

// The record beside a screenshot saying its last capture was non-deterministic
// and the committed frame was kept. The editor reads it after the capture to
// keep the frame's sidecar as it was and report the scenario.
function nondeterministicRecordPath(outputPath) {
  return `${outputPath}.nondeterministic.json`;
}

// The committed frame at `outputPath` before this capture overwrites it, or
// null for a first capture.
function readCommittedFrame(outputPath, fsApi = fs) {
  return fsApi.existsSync(outputPath) ? fsApi.readFileSync(outputPath) : null;
}

// The capture warning for a frame that would not hold still, naming the
// region that moved and the two ways out.
function nondeterministicWarning(region) {
  return (
    `nondeterministic: the frame kept changing with the capture clock stopped ` +
    `(region ${JSON.stringify(region)}); the committed screenshot was kept. ` +
    `A CSS animation, a loop not driven by timers, or a blinking cursor the app ` +
    `draws itself (text carets are already hidden) keeps moving — pause it ` +
    `under capture or honour prefers-reduced-motion, or set \`realClock\` if ` +
    `the scenario shows a time-dependent value.`
  );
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

// Persist `chosen` (from `chooseCapturedFrame`) for the screenshot at
// `outputPath`. A deterministic frame is written as the screenshot; a
// non-deterministic one leaves the committed PNG untouched and writes the
// record beside it instead. Returns the warning to report, or null.
function commitChosenFrame(outputPath, chosen, fsApi = fs) {
  if (!chosen.nondeterministic) {
    fsApi.writeFileSync(outputPath, chosen.bytes);
    return null;
  }
  fsApi.writeFileSync(
    nondeterministicRecordPath(outputPath),
    JSON.stringify(chosen.nondeterministic),
  );
  return nondeterministicWarning(chosen.nondeterministic.region);
}

module.exports = {
  CAPTURE_CLOCK_EPOCH_MS,
  CAPTURE_CLOCK_QUANTUM_MS,
  CAPTURE_CLOCK_STEP_MS,
  POST_INTERACTION_BUDGET_MS,
  NONDETERMINISM_RESHOOT_DELAY_MS,
  CAPTURE_SCREENSHOT_OPTIONS,
  readStackRealClock,
  resolveCaptureClock,
  installCaptureClock,
  captureClockDriverInit,
  freezeFrameClockInPage,
  resumeFrameClockInPage,
  freezeCaptureClock,
  advanceFrameClockInPage,
  advanceCaptureClock,
  finalStepClockFor,
  resumeCaptureClock,
  pixelDiffers,
  differingRegion,
  chooseCapturedFrame,
  nondeterministicRecordPath,
  readCommittedFrame,
  nondeterministicWarning,
  commitChosenFrame,
  readClockDriverProgress,
  captureClockTimeoutNote,
};

// Pixel-path script: its code and this number both feed the capture pipeline
// id. Bump the number for a change that alters pixels without changing code.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
