// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.31  protocol: 1  build: 41055145ef069e0670c586e0565973480fa92708  source-sha256: f5cf6ceffd919db041570d659af33cbb05beeffc90dfdd8c133ba050800ac65f
// Replaying a scenario's persisted `interactions` list on every capture: drive
// the steps in order, refuse a sequence whose steps changed nothing, and pin
// the captured instant to a fixed virtual budget after the last step. Split
// out of scenario-playwright.js, which supplies the single-step driver and the
// settle/pixel primitives this composes.

const {
  waitForStablePage,
  isCanvasInteraction,
  performInteraction,
  pixelSnapshot,
  samePixels,
  waitForPixelStable,
} = require("./scenario-playwright");
const { finalStepClockFor, clockFreezeTimeoutWarning } = require("./scenario-capture-clock");

// Whether step `i` of `interactions` runs on a held capture clock: only the
// LAST step, only when the caller supplied a `finalStepClock`, and never a
// `waitFor` — a trailing `waitFor` already names the instant the author wants,
// so it is left on the running clock.
function holdsFinalStepClock(interactions, i, finalStepClock) {
  return (
    !!finalStepClock &&
    i === interactions.length - 1 &&
    (interactions[i] || {}).action !== "waitFor"
  );
}

// Drive an ordered sequence of interactions against the settled frame, settling
// the page between each so a later step sees the DOM the earlier one produced.
// This is the persisted-scenario path (`scenario.interactions`): unlike the
// single fire-and-forget `preview-interact`, the whole sequence is replayed on
// every capture and recapture. Any step that matches nothing throws (with the
// candidate-labels hint from `performInteraction`), and the caller turns that
// into a failed capture — never a silent resting-state screenshot for a
// sequence that didn't fully run.
// A step that matches SOMETHING but changes nothing is the other half: after a
// redesign a text target can still resolve to an inert label, and a canvas
// click at a stale position lands on empty paint. So the viewport is
// snapshotted before the first step and after each step until one changes it,
// and a sequence that was meant to change the page but in which no step did
// fails too (see `deadInteractionSequenceMessage`). A sequence that changes the
// page and then undoes it is not dead, even though it ends where it began. A pure `waitFor` sequence is exempt — it
// asserts state, it does not change it. A snapshot that could not be taken
// (null) never fails the capture.
// `settle`, `pixelSettle` and `snapshot` are injectable so unit tests that
// drive a mock frame stay network-free and fast; production callers use the
// real `waitForStablePage` re-settle and a full-viewport `pixelSnapshot`.
//
// `finalStepClock` (`{ hold, advance }`, each resolving to a frame count) pins
// the captured instant to the last step (see `holdsFinalStepClock`): `hold`
// stops the capture clock before it and `advance` runs a fixed virtual budget
// after it, leaving the clock stopped. The frame the caller shoots is then "the
// page N virtual ms after the last interaction" however busy the host was, so a
// state that lasts a couple of seconds (a "Copied" confirmation, a toast) is
// captured every time instead of only when virtual time happened to lag.
// Returns how many frames' clocks are held (0 when nothing was held); the
// caller must not re-freeze those before its shot.
async function performInteractionSequence(
  page,
  frame,
  interactions,
  {
    timeoutMs = 5000,
    appearTimeoutMs = timeoutMs,
    settleMs = 5000,
    loadingMarkers,
    settle = waitForStablePage,
    pixelSettle = waitForPixelStable,
    snapshot = pixelSnapshot,
    warnings,
    finalStepClock = null,
  } = {},
) {
  const expectsEffect = interactions.some((step) => (step || {}).action !== "waitFor");
  // The frame the next step is judged against, and whether any step so far
  // changed it. Judging each step against its predecessor (not the last frame
  // against the first) lets a sequence that undoes itself — select then clear,
  // open then close — pass, while one where no step did anything still fails.
  let previous = expectsEffect ? await snapshot(page, null) : null;
  let changed = false;
  let heldFrames = 0;
  for (let i = 0; i < interactions.length; i += 1) {
    if (holdsFinalStepClock(interactions, i, finalStepClock)) {
      heldFrames = await finalStepClock.hold();
    }
    try {
      await performInteraction(frame, interactions[i], {
        timeoutMs,
        appearTimeoutMs,
        warnings,
      });
    } catch (err) {
      // Prefix the failing step's index so a miss in a multi-step sequence is
      // locatable, matching the model-side `interactions[i]` validator.
      throw new Error(`interactions[${i}]: ${err.message}`);
    }
    if (heldFrames > 0) heldFrames = await finalStepClock.advance();
    await settle(page, frame, settleMs, loadingMarkers);
    if (isCanvasInteraction(interactions[i])) {
      await pixelSettle(page, { timeoutMs: settleMs });
    }
    // Once any step changed the frame there is nothing left to prove, so the
    // remaining steps take no snapshot. A null snapshot is unknown, and
    // `samePixels` reads it as "changed" so it never fails a capture.
    if (expectsEffect && !changed) {
      const current = await snapshot(page, null);
      changed = !samePixels(previous, current);
      previous = current;
    }
  }
  if (expectsEffect && !changed) {
    throw new Error(deadInteractionSequenceMessage(interactions));
  }
  return heldFrames;
}

// Replay the scenario's PERSISTED interaction sequence (if any) in order,
// settling between steps, so a declared interactive state — an expanded
// section, a revealed hover bar, an open modal — is reproduced on every
// capture and recapture, not just in a one-off `preview-interact`. A step
// that matches nothing throws, and the caller records a failed capture, so a
// sequence that didn't fully run never persists a resting-state screenshot.
// With the capture clock frozen, the last step runs on a held clock (see
// `finalStepClockFor`). Returns how many frames' clocks are held, which the
// shot must not run on to its grid instant; 0 when nothing ran or was held.
// A hold or advance that hit the clock's real-time deadline (a page that keeps
// scheduling timers) adds one `clockFreezeTimeoutWarning` to `warnings`.
// `perform`, `readStack` and `clockFor` are injectable so a unit test can
// observe the wiring without a page, the host's `.codeyam/stack.json`, or a
// real-time deadline.
async function replayPersistedInteractions(
  page,
  frame,
  config,
  {
    loadingMarkers,
    warnings,
    perform = performInteractionSequence,
    readStack,
    clockFor = finalStepClockFor,
  } = {},
) {
  if (!Array.isArray(config.interactions) || config.interactions.length === 0) return 0;
  const timedOut = [];
  const heldFrames = await perform(page, frame, config.interactions, {
    settleMs: 5000,
    loadingMarkers,
    warnings,
    finalStepClock: clockFor(page, config, readStack, { timedOut }),
  });
  if (timedOut.length > 0 && Array.isArray(warnings)) {
    warnings.push(clockFreezeTimeoutWarning(timedOut));
  }
  return heldFrames;
}

// The stable head of the dead-sequence failure. `recapture-stale` matches it
// (with the no-match wording) to report a sweep's dead targets as one cause.
const DEAD_INTERACTION_MARKER = "interactions had no visible effect";

// One step as the operator wrote it: `click text "Save"`, `click selector
// "canvas" at (120, 40)`, `key "Enter"`.
function describeInteractionStep(step) {
  const { action, text, selector, position, value } = step || {};
  let target = "";
  if (typeof text === "string" && text) target = ` text "${text}"`;
  else if (typeof selector === "string" && selector) target = ` selector "${selector}"`;
  else if (typeof value === "string" && value) target = ` "${value}"`;
  const at =
    position && typeof position.x === "number" && typeof position.y === "number"
      ? ` at (${position.x}, ${position.y})`
      : "";
  return `${action || "?"}${target}${at}`;
}

// Why a sequence whose frame did not change fails, naming every step so the
// scenario author can see which targets the current UI no longer honors.
function deadInteractionSequenceMessage(interactions) {
  const steps = interactions
    .map((step, i) => `[${i}] ${describeInteractionStep(step)}`)
    .join("; ");
  return (
    `${DEAD_INTERACTION_MARKER}: the viewport is pixel-identical before and ` +
    `after each of all ${interactions.length} step(s) (${steps}). Each step resolved a ` +
    `target, but nothing it did changed the page, so this frame would be the ` +
    `scenario's resting screen, not the state it declares. The usual cause is a ` +
    `UI change that moved or renamed the control a step aims at (a text label ` +
    `that now matches inert copy, or a canvas position that is now empty). ` +
    `Update the scenario's interactions to target the current control.`
  );
}

module.exports = {
  holdsFinalStepClock,
  performInteractionSequence,
  replayPersistedInteractions,
  DEAD_INTERACTION_MARKER,
  describeInteractionStep,
};

// Pixel-path script: its code and this number both feed the capture pipeline
// id. Bump the number for a change that alters pixels without changing code.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
