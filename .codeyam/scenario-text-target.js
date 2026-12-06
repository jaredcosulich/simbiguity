// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.7  protocol: 1  build: d961b14a21549c26f2b199c7fefc6ad6864d384d  source-sha256: 8f41391ed73e13780af4d966a4fd5be293f4b7505dce1865424986c155baa418
// npm/scenario-text-target.js — resolving a step's visible-text target to the
// element the author most likely meant, and explaining a miss in terms the
// author can act on (the page's real candidate labels, or the canvas the label
// is painted into). Split out of scenario-targeting.js, which turns any target
// into the one element to act on and measures where a pointer step lands;
// everything here reads the page and never acts on it.
"use strict";

// The CSS selector for "clickable / interactive" elements — buttons, links,
// role=button, form controls, <summary>, and anything with an onclick. Shared
// by the candidate-label collector (below) and the text-target resolver
// (`resolveTextTarget`), which prefers an interactive element over a plain
// text node when a click/press label matches both.
const INTERACTIVE_SELECTOR =
  "button, a[href], [role=button], input, select, textarea, summary, [onclick]";

// Collect up to 20 distinct visible labels of interactive elements on the
// page — buttons, links, role=button, form controls, <summary>, and anything
// with an onclick. Used to build an ACTIONABLE error when an interaction's
// target matches nothing: the agent reliably knows a label it rendered, so
// listing the real candidates turns a silent blank capture into a "did you
// mean one of these?" hint. Pure read (no clicks); falls back to value /
// aria-label / placeholder when an element has no text.
async function collectInteractiveLabels(frame) {
  return frame.evaluate((selector) => {
    const nodes = Array.from(document.querySelectorAll(selector));
    const labels = nodes
      .map((node) => {
        const text =
          (node.innerText || node.textContent || "").trim() ||
          (typeof node.value === "string" ? node.value.trim() : "") ||
          (node.getAttribute && node.getAttribute("aria-label")) ||
          (node.getAttribute && node.getAttribute("placeholder")) ||
          "";
        return String(text).trim();
      })
      .filter((label) => label.length > 0);
    return Array.from(new Set(labels)).slice(0, 20);
  }, INTERACTIVE_SELECTOR);
}

// How many candidate labels an error message may echo. Deliberately tighter
// than `collectInteractiveLabels`' own 20-label read cap: the labels are the
// USER'S page content, so every one printed is a line of their app leaked into
// the terminal. Enough to answer "did you mean one of these?", not enough to
// transcribe the page.
const CANDIDATE_LABEL_CAP = 8;

// Render the candidate labels for an error message, capped and counted. Shared
// by the no-match and action-failed paths so the echo policy lives in one place.
async function candidateLabelSummary(frame) {
  const candidates = await collectInteractiveLabels(frame);
  if (candidates.length === 0) return "(none found on page)";
  const shown = candidates.slice(0, CANDIDATE_LABEL_CAP);
  const rest = candidates.length - shown.length;
  return rest > 0 ? `${shown.join(", ")} (+${rest} more)` : shown.join(", ");
}

// Compose the "no element matched" error, branched on the form the caller
// ACTUALLY passed. Pure and string-returning so both branches are asserted
// without a browser.
//
// The substring advice ("prefer an exact CSS selector") only applies to a text
// label. Printing it at a caller who already passed `#id` contradicts its own
// input and reads as misdirection — the failure mode that sent two sessions
// hunting a selector bug when the page had simply not hydrated. The candidate
// labels ride with the text branch for the same reason: they answer "did you
// mean one of these?", a question only a text match can have asked, and every
// label printed is a line of the user's own page echoed into the terminal.
//
// A text miss on a canvas-dominated page is not a spelling problem: the label
// is painted into the canvas and is not page text at all, so an empty
// candidate list would only send the author hunting a typo. That branch names
// the canvas and the position form instead, plus the accessibility tree that
// would let the text form work (a text target also searches `aria-label`s —
// see `resolveTextTarget`).
function noMatchGuidance({ targetDesc, matchedByText, candidateLabels, canvasDominated = false }) {
  const queryParamHint =
    `Many filter/status/sort states are also reachable directly via a ` +
    `URL query param (e.g. add "?status=active" to the path) with no ` +
    `interaction at all.`;
  if (matchedByText && canvasDominated) {
    return (
      `preview-interact: no element matched ${targetDesc}, and this page is ` +
      `canvas-dominated (it paints its UI into a canvas covering most of the ` +
      `viewport), so the label is painted on the canvas and cannot be matched ` +
      `as text. Target the canvas by position instead: ` +
      `{"selector":"canvas","position":{"x":120,"y":40}} — a point in CSS ` +
      `pixels from the canvas's top-left corner, read off the frame captured ` +
      `just before this step. Or have the app expose an accessibility tree ` +
      `(DOM nodes carrying aria-label, e.g. an AccessKit or semantics ` +
      `overlay): a text target also matches an aria-label.`
    );
  }
  if (matchedByText) {
    return (
      `preview-interact: no element matched ${targetDesc}. ` +
      `Text is matched as a case-insensitive SUBSTRING, so a misspelled or ` +
      `over-specific label matches nothing — prefer an exact/role/testid CSS ` +
      `selector (e.g. {"selector":"[data-testid=\\"save\\"]"}) for a precise ` +
      `target. ${queryParamHint} ` +
      `Candidate interactive labels: ${candidateLabels}`
    );
  }
  return (
    `preview-interact: no element matched ${targetDesc}. ` +
    `That is already an exact CSS selector, so nothing on the page matches ` +
    `it as written — confirm the element is present in THIS state (it may be ` +
    `behind a tab, dialog, or conditional render), that the id/attribute is ` +
    `spelled as the markup emits it, and that the page rendered and hydrated ` +
    `at all. ${queryParamHint}`
  );
}

// The redirect a text wait on a canvas page gets: why it cannot work, and the
// three forms that do. The wait-side sibling of `noMatchGuidance`'s canvas
// branch — both answer "this label is painted, not page text".
function canvasTextWaitGuidance() {
  return (
    `cannot be awaited: this page is canvas-dominated (it paints into a ` +
    `canvas with no visible page text), and canvas-painted words are never ` +
    `in the DOM, so a text wait could only time out. Instead: wait for the ` +
    `painted frame to stop changing with {"waitFor":{"canvas":true,"timeoutMs":8000}}; ` +
    `click by position on the canvas ` +
    `({"click":{"selector":"canvas","position":{"x":120,"y":40}}}, CSS pixels ` +
    `from its top-left, read off the frame captured just before the step); or ` +
    `drop the wait and capture — the capture already settles on pixels.`
  );
}

// Describe the elements a substring text match resolved, so an ambiguity
// warning can name the competing controls (e.g. the preset button "Bet" vs the
// disclosure button "…or bet on"). Reads each matched element's inner text via
// Playwright's `allInnerTexts`, caps the list at 5, and trims each to a single
// short line. Pure read; degrades to a count-only description if the locator
// API or the page can't produce texts.
async function describeMatchCandidates(baseLocator, matchCount) {
  const CAP = 5;
  const MAX_LEN = 60;
  let texts = [];
  try {
    if (typeof baseLocator.allInnerTexts === "function") {
      texts = await baseLocator.allInnerTexts();
    }
  } catch (_) {
    texts = [];
  }
  const described = texts
    .map((t) => String(t).replace(/\s+/g, " ").trim())
    .filter((t) => t.length > 0)
    .slice(0, CAP)
    .map((t) => (t.length > MAX_LEN ? `${t.slice(0, MAX_LEN)}…` : t))
    .map((t) => `"${t}"`);
  if (described.length === 0) {
    return [`${matchCount} elements (text unavailable)`];
  }
  if (matchCount > described.length) {
    described.push(`…and ${matchCount - described.length} more`);
  }
  return described;
}

// Drive a single user-style interaction against the settled frame before the
// screenshot, so an interactive state (expanded accordion, open modal, filled
// field) can be captured without editing app source.
//
// The target is matched by visible `text` (preferred — the agent reliably
// knows the label it rendered) or a CSS `selector`. `action` is click / fill /
// press; `value` carries the text for `fill` or the key for `press` (e.g.
// `Enter`). On a no-match target this THROWS with the list of candidate
// interactive labels — the capture script's outer catch turns that into a
// failed capture with an actionable message, never a silent blank screenshot.
//
// Resolve a visible-text target to the element most likely intended, instead
// of blindly taking the first substring hit. A bare
// `getByText(text, { exact: false })` is a case-insensitive SUBSTRING match, so
// a label can land on a plain text node or a placeholder rather than the chip /
// button the agent meant (observed: a `"Japan"` click hit placeholder text, not
// the chip; a `"Bet"` click hit a disclosure button described "or bet on"). We
// try increasingly-loose locators in priority order and take the first that
// matches anything:
//   1. exact + interactive   (for click/press)
//   2. exact
//   3. substring + interactive   (for click/press)
//   4. substring
// so an exact, clickable element wins over a substring plain-text node. Returns
// the winning tier's locator plus its match count; when nothing matches at all,
// returns the substring locator (count 0) so the caller's zero-match error path
// still fires with its candidate-label hint.
async function resolveTextTarget(frame, text, action) {
  const preferInteractive = action === "click" || action === "press";
  const exactBase = frame.getByText(text, { exact: true });
  const substrBase = frame.getByText(text, { exact: false });

  const tiers = [];
  // `.and()` (Playwright ≥1.34) intersects two locators to the elements
  // matching both — here, the text element that is ALSO interactive. Guard on
  // its presence so a locator without `.and` degrades to text-only tiers.
  if (preferInteractive && typeof exactBase.and === "function") {
    const interactive = frame.locator(INTERACTIVE_SELECTOR);
    tiers.push(exactBase.and(interactive));
    tiers.push(exactBase);
    tiers.push(substrBase.and(interactive));
    tiers.push(substrBase);
  } else {
    tiers.push(exactBase);
    tiers.push(substrBase);
  }

  // Accessible-name tiers, tried only after every text tier missed, so a page
  // whose label is real text resolves exactly as before. A canvas-drawn UI
  // (egui, Flutter web) has no text to find, but a semantics layer it
  // publishes names its controls with `aria-label` on positioned DOM nodes;
  // matching that name lets the click land on the node's centre instead of a
  // guessed pixel. An icon button labelled only by `aria-label` benefits too.
  if (typeof frame.getByLabel === "function") {
    tiers.push(frame.getByLabel(text, { exact: true }));
    tiers.push(frame.getByLabel(text, { exact: false }));
  }

  for (const loc of tiers) {
    const count = await loc.count();
    if (count > 0) {
      return { baseLocator: loc, matchCount: count };
    }
  }
  return { baseLocator: substrBase, matchCount: 0 };
}

// Pick the single element to act on from a resolved locator. When more than one
// candidate remains within the winning tier, prefer a VISIBLE element over a
// hidden one rather than acting on raw `.first()` (a hidden duplicate — an
// off-screen menu clone, an aria-hidden mirror — is almost never the intended
// target). Degrades to `.first()` when the locator API lacks a visible filter
// or no candidate is visible.
async function pickBestCandidate(baseLocator, matchCount) {
  if (matchCount <= 1) {
    return baseLocator.first();
  }
  try {
    if (typeof baseLocator.filter === "function") {
      const visible = baseLocator.filter({ visible: true });
      if ((await visible.count()) > 0) {
        return visible.first();
      }
    }
  } catch (_) {
    // Locator API without a `{ visible: true }` filter — fall through.
  }
  return baseLocator.first();
}

module.exports = {
  INTERACTIVE_SELECTOR,
  collectInteractiveLabels,
  candidateLabelSummary,
  canvasTextWaitGuidance,
  noMatchGuidance,
  describeMatchCandidates,
  resolveTextTarget,
  pickBestCandidate,
};

// Pixel-path script: its code and this number both feed the capture pipeline
// id. Bump the number for a change that alters pixels without changing code.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
