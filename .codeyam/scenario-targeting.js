// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.7  protocol: 1  build: d961b14a21549c26f2b199c7fefc6ad6864d384d  source-sha256: 42d30de52876c42eef8954c43a53abdf51211d3df6d03d289a50a1f6ed9befd6
// Interaction targeting for the capture harness: turn a step's visible-text or
// CSS-selector target into the one element to act on, explain a miss in terms
// the author can act on, and measure where a pointer step lands inside its
// target. Split out of scenario-playwright.js, which drives the interactions
// themselves; everything here reads the page and never acts on it. Resolving a
// visible-text target, and explaining its miss, lives in scenario-text-target.js.

const {
  receivableSize,
  canvasBackingScaleOf,
  canvasBackingScaleNote,
} = require("./scenario-canvas-backing");
const {
  candidateLabelSummary,
  noMatchGuidance,
  describeMatchCandidates,
  resolveTextTarget,
  pickBestCandidate,
} = require("./scenario-text-target");

// The page that owns `frame` — its `mouse` and `keyboard` are page-level, and a
// locator's `boundingBox()` is already in that page's viewport coordinates, so
// a point measured from the box can be handed to `page.mouse` unchanged.
function pageOf(frame) {
  return typeof frame.page === "function" ? frame.page() : frame;
}

// `drag` / `wheel` need the target's box to turn a target-relative point into a
// viewport point. A target that is not rendered has no box, and acting at
// (0,0) instead would silently drive whatever is in the corner.
async function targetBox(locator, targetDesc) {
  if (typeof locator.scrollIntoViewIfNeeded === "function") {
    await locator.scrollIntoViewIfNeeded().catch(() => {});
  }
  const box = await locator.boundingBox();
  if (!box) {
    throw new Error(`${targetDesc} has no bounding box (not rendered or not visible)`);
  }
  return box;
}

// A target-relative point resolved to viewport coordinates, plus whether it
// lies inside the box. Positions are CSS pixels from the target's top-left, so
// a point measured off a device-pixel screenshot overshoots the box and would
// drive whatever sits beside the target; `inside` lets the caller refuse it.
// No point means the centre, which is always inside.
//
// `backingScale` (from `canvasBackingScaleOf`) below 1 shrinks the area the
// app can receive input in to the box's top-left `backingScale` fraction, so a
// point past it counts as outside too.
function pointIn(box, point, backingScale = null) {
  if (point && typeof point.x === "number" && typeof point.y === "number") {
    const { width, height } = receivableSize(box, backingScale);
    const inside = point.x >= 0 && point.y >= 0 && point.x < width && point.y < height;
    return { x: box.x + point.x, y: box.y + point.y, inside };
  }
  return { x: box.x + box.width / 2, y: box.y + box.height / 2, inside: true };
}

// The page's device pixel ratio — how many screenshot pixels make one CSS
// pixel. `null` when the frame cannot answer, so a report never guesses.
async function devicePixelRatioOf(frame) {
  try {
    const ratio = await frame.evaluate(() => window.devicePixelRatio);
    return typeof ratio === "number" && ratio > 0 ? ratio : null;
  } catch (_) {
    return null;
  }
}

// Why a point is not where its author thought: name the target's real CSS size
// and, when screenshots are scaled, the divisor that converts a coordinate
// measured off one into the CSS pixels a position is written in.
//
// A point inside the box but past a mismatched canvas's receivable area
// (`backingScale` below 1) is named as such: the target is the right size, the
// app just cannot hear input there.
function outsideTargetMessage(label, point, targetDesc, box, devicePixelRatio, backingScale) {
  if (typeof backingScale === "number" && backingScale < 1 && pointIn(box, point).inside) {
    const { width, height } = receivableSize(box, backingScale);
    return (
      `${label} (${point.x},${point.y}) is outside the area ${targetDesc} receives input in ` +
      `(${Math.round(width)}×${Math.round(height)} CSS px of ${Math.round(box.width)}×${Math.round(box.height)}; ` +
      `${canvasBackingScaleNote(box, backingScale)}, so the capture browser's device scale ` +
      `does not match what the canvas sized itself for)`
    );
  }
  const scale =
    devicePixelRatio && devicePixelRatio !== 1
      ? `screenshots are ${devicePixelRatio}× device pixels — divide screenshot coordinates by ${devicePixelRatio}`
      : "positions are CSS pixels from the target's top-left";
  const size = `${Math.round(box.width)}×${Math.round(box.height)} CSS px`;
  return `${label} (${point.x},${point.y}) is outside ${targetDesc} (${size}; ${scale})`;
}

// A start point outside the target can never act on it, so it is refused —
// loudly, like a target that matches nothing. Flagged so `performInteraction`
// rethrows it without the candidate-labels hint, which is about a missing
// target, not a misplaced point.
async function outsideTargetError(frame, action, label, point, targetDesc, box, backingScale) {
  const error = new Error(
    `preview-interact: action "${action}" refused: ` +
      outsideTargetMessage(
        label,
        point,
        targetDesc,
        box,
        await devicePixelRatioOf(frame),
        backingScale,
      ),
  );
  error.outsideTarget = true;
  return error;
}

// Where a pointer step landed, in the target's own CSS-pixel frame, beside the
// target's size — what a report needs to answer "where did the pointer go?"
// without opening a captured frame. `end` is a drag's release point.
//
// A mismatched canvas target (`backingScale` non-null) also carries
// `canvasBackingScale` and its `canvasBackingNote`, so the step line says why
// a step past the receivable area did nothing.
function pointerGeometry(box, start, end, backingScale = null) {
  const relative = (p) => ({ x: Math.round(p.x - box.x), y: Math.round(p.y - box.y) });
  const geometry = {
    targetBox: { width: Math.round(box.width), height: Math.round(box.height) },
    landedAt: relative(start),
  };
  if (end) geometry.landedTo = relative(end);
  if (typeof backingScale === "number") {
    geometry.canvasBackingScale = backingScale;
    geometry.canvasBackingNote = canvasBackingScaleNote(box, backingScale);
  }
  return geometry;
}

// `click` / `hover` hand `position` to Playwright, which does not check that it
// lies inside the target — so measure the box first and refuse a point outside
// it. A position-less step aims at the centre; its box is best-effort (no box
// means no geometry, and Playwright's own actionability error stands).
async function locatorPointGeometry(frame, locator, targetDesc, action, position) {
  if (!position) {
    if (typeof locator.boundingBox !== "function") return undefined;
    const box = await locator.boundingBox().catch(() => null);
    if (!box) return undefined;
    return pointerGeometry(box, pointIn(box), null, await canvasBackingScaleOf(locator));
  }
  const box = await targetBox(locator, targetDesc);
  const backingScale = await canvasBackingScaleOf(locator);
  const at = pointIn(box, position, backingScale);
  if (!at.inside) {
    throw await outsideTargetError(
      frame,
      action,
      "position",
      position,
      targetDesc,
      box,
      backingScale,
    );
  }
  return pointerGeometry(box, at, null, backingScale);
}

// A step's own `timeoutMs` when it sets a positive one, else the caller's
// default — so a heavy WebGL page can ask for longer than the 5s default.
function stepTimeoutMs(interaction, fallbackMs) {
  const own = interaction && interaction.timeoutMs;
  return typeof own === "number" && own > 0 ? own : fallbackMs;
}

// The Playwright options for a pointer verb. `holdMs` becomes `delay`, the gap
// between press and release, so a UI that samples input once per frame sees
// the press; `force` skips the actionability hit-test. Only keys the step set,
// so an absent field never reaches Playwright as an explicit `undefined`.
function pointerOptionsFor(interaction, timeoutMs) {
  const { position, button, holdMs, force } = interaction || {};
  const opts = { timeout: timeoutMs };
  if (position) opts.position = { x: position.x, y: position.y };
  if (button) opts.button = button;
  if (typeof holdMs === "number" && holdMs > 0) opts.delay = holdMs;
  if (force === true) opts.force = true;
  return opts;
}

// How often a not-yet-rendered interaction target is looked up again.
const TARGET_APPEAR_POLL_MS = 250;

// Resolve a step's target to the single element to act on. The capture
// script's `resolveInteractionTarget` wraps this with its canvas probe; callers
// that need the target's box BEFORE acting (the pixel-effect signal clips its
// before/after shots to it) reach it through that wrapper.
//
// A target that is not there yet is re-polled until `appearTimeoutMs` is
// spent: a page that keeps polling never reaches network idle, so the settle
// before a step can time out while a fetch-gated control is still on its way.
// The default of 0 keeps a single look for callers that only need geometry.
// `canvasProbe` answers whether a text miss happened on a canvas-dominated
// page, so the miss can say the words are painted rather than absent.
async function locateInteractionTarget(
  frame,
  interaction,
  {
    warnings,
    canvasProbe,
    appearTimeoutMs = 0,
    sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
    now = Date.now,
  } = {},
) {
  const { action, selector, text } = interaction || {};

  let matchedByText;
  let targetDesc;
  if (typeof text === "string" && text.length > 0) {
    matchedByText = true;
    targetDesc = `text "${text}"`;
  } else if (typeof selector === "string" && selector.length > 0) {
    matchedByText = false;
    targetDesc = `selector "${selector}"`;
  } else {
    throw new Error(
      "preview-interact: interaction requires a `text` or `selector` target",
    );
  }

  const lookUp = async () => {
    if (matchedByText) return resolveTextTarget(frame, text, action);
    const locator = frame.locator(selector);
    return { baseLocator: locator, matchCount: await locator.count() };
  };
  const deadline = now() + appearTimeoutMs;
  let { baseLocator, matchCount } = await lookUp();
  while (matchCount === 0 && now() < deadline) {
    await sleep(TARGET_APPEAR_POLL_MS);
    ({ baseLocator, matchCount } = await lookUp());
  }

  if (matchCount === 0) {
    // Candidate labels are collected ONLY for the text branch — see
    // `noMatchGuidance` for why a CSS-selector miss neither needs them nor
    // should echo the user's page content back at them.
    throw new Error(
      noMatchGuidance({
        targetDesc,
        matchedByText,
        candidateLabels: matchedByText
          ? await candidateLabelSummary(frame)
          : null,
        canvasDominated: matchedByText && canvasProbe ? await canvasProbe(frame) : false,
      }),
    );
  }

  const locator = await pickBestCandidate(baseLocator, matchCount);

  // Ambiguity warning: a text target that still resolves >1 element within the
  // winning tier acts on the best visible candidate, which may not be the one
  // intended. Name the competing elements instead of silently proceeding. Only
  // fires for text matches — an explicit selector that matches many is the
  // caller's deliberate choice.
  if (matchedByText && matchCount > 1 && Array.isArray(warnings)) {
    warnings.push(
      `preview-interact: ${targetDesc} matched ${matchCount} elements — acting on the best visible candidate. ` +
        `Text resolution prefers an exact, interactive match, but several remain, so this may not be the element you meant. ` +
        `Candidates: ${(await describeMatchCandidates(baseLocator, matchCount)).join(" | ")}. ` +
        `Use an exact/role/testid selector to disambiguate.`,
    );
  }

  return { locator, targetDesc };
}

module.exports = {
  pageOf,
  targetBox,
  pointIn,
  devicePixelRatioOf,
  outsideTargetMessage,
  outsideTargetError,
  pointerGeometry,
  locatorPointGeometry,
  stepTimeoutMs,
  pointerOptionsFor,
  locateInteractionTarget,
};

// Pixel-path script: its code and this number both feed the capture pipeline
// id. Bump the number for a change that alters pixels without changing code.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
