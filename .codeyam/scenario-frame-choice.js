// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.31  protocol: 1  build: 41055145ef069e0670c586e0565973480fa92708  source-sha256: a63000a628aef52f691139021630a69ac1fbb5646da1e9fbacaff4cd844da374
// npm/scenario-frame-choice.js — which bytes a browser capture keeps.
//
// Split out of scenario-capture-clock.js: that module freezes the page's
// clock before the shot; this one takes the shot, compares it with the
// committed frame, and decides what is written. What the clock cannot reach (a
// CSS animation, a loop driven by something other than timers) still moves, so
// `chooseCapturedFrame` takes a second shot when the new frame differs from the
// committed one, and a frame that changes between two shots of a paused clock
// is reported as non-deterministic, with the committed frame kept, not
// recommitted.
//
// Stack assumption: browser-captured stacks only (a Playwright page's
// `screenshot`). Native-simulator and TUI captures never load this module.

const fs = require("fs");

// How long the non-determinism check waits between its two shots. Long enough
// for a CSS animation or a free-running loop to move a visible amount.
const NONDETERMINISM_RESHOOT_DELAY_MS = 300;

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

// `CAPTURE_SCREENSHOT_OPTIONS` with the per-shot time limit `timeoutMs`
// (`captureScreenshotTimeoutMs` in scenario-ready-signal.js). Without one,
// `page.screenshot` runs on Playwright's fixed 30 s default, which a 2×
// software-rendered WebGL frame on a GPU-less host overruns after the page
// already signalled ready in time. Every shot a capture takes — flow frames
// and the final frame, which `chooseCapturedFrame` may take twice — uses it.
function captureScreenshotOptions(timeoutMs) {
  return { ...CAPTURE_SCREENSHOT_OPTIONS, timeout: timeoutMs };
}

// Where the capture frame sits in the page screenshot, in CSS px: the origin
// for the main frame, the iframe element's box for an app loaded in the
// harness iframe. Best-effort — an unmeasurable frame reads as the origin.
async function captureFrameOffset(page, frame) {
  try {
    if (!frame || frame === page || frame === page.mainFrame()) return { x: 0, y: 0 };
    const element = await frame.frameElement();
    const box = element && (await element.boundingBox());
    return box ? { x: box.x, y: box.y } : { x: 0, y: 0 };
  } catch (_) {
    return { x: 0, y: 0 };
  }
}

// The page screenshot's width in CSS px — the page viewport's — or null when
// the page cannot say, so the caller falls back to the frame's own viewport.
function screenshotCssWidth(page) {
  if (!page || typeof page.viewportSize !== "function") return null;
  return (page.viewportSize() || {}).width || null;
}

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
  NONDETERMINISM_RESHOOT_DELAY_MS,
  CAPTURE_SCREENSHOT_OPTIONS,
  captureScreenshotOptions,
  captureFrameOffset,
  screenshotCssWidth,
  pixelDiffers,
  differingRegion,
  chooseCapturedFrame,
  nondeterministicRecordPath,
  readCommittedFrame,
  nondeterministicWarning,
  commitChosenFrame,
};

// Pixel-path script: its code and this number both feed the capture pipeline
// id. Bump the number for a change that alters pixels without changing code.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
