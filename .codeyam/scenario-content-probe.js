// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.7  protocol: 1  build: d961b14a21549c26f2b199c7fefc6ad6864d384d  source-sha256: 57783a95510681d523caaa225a480ae3100eabc74de6836d77093dce860bca87
// npm/scenario-content-probe.js — read-only measurements of what a frame is
// showing: its content state, the length of its painted text, and whether its
// UI is painted into a canvas. Split out of scenario-playwright.js, which owns
// page loading, settling and interactions and re-exports these names. Also the
// canvas blank judgments: whether a captured frame's canvases painted anything.
const path = require("node:path");
const {
  isCanvasDominated,
  canvasCoversViewport,
  isDecodedFrame,
  frameHasVisualContent,
  frameContentStats,
} = require("./scenario-metrics");
const { createIssue } = require("./scenario-issues");

async function collectContentState(target) {
  return target.evaluate(() => {
    const root = document.getElementById("root");
    const imgs = Array.from(document.images || []);
    const loadedImageCount = imgs.filter(
      (img) => img.complete && img.naturalWidth > 0,
    ).length;
    // Media is counted inside open shadow roots too. `querySelectorAll` stops
    // at a shadow boundary, and an app that paints inside a web component —
    // Flutter web draws its canvas under <flutter-view>'s shadow root — would
    // otherwise read as zero media and zero text, failing the blank gate on a
    // fully rendered frame.
    const scopes = [document];
    for (let i = 0; i < scopes.length; i++) {
      for (const el of scopes[i].querySelectorAll("*")) {
        if (el.shadowRoot) scopes.push(el.shadowRoot);
      }
    }
    const mediaSelectors = ["svg", "canvas", "video"];
    let mediaBboxCount = 0;
    for (const selector of mediaSelectors) {
      const nodes = scopes.flatMap((scope) =>
        Array.from(scope.querySelectorAll(selector)),
      );
      for (const node of nodes) {
        const rect = node.getBoundingClientRect();
        if (rect.width > 0 && rect.height > 0) {
          mediaBboxCount += 1;
        }
      }
    }
    // Each visible canvas's content box (border excluded), clipped to the
    // viewport, in CSS px of this frame. The per-canvas blank check crops
    // these out of the screenshot: a canvas inside a DOM page never reaches
    // the frame-level pixel check, so its own region is the only honest test.
    const canvasRects = [];
    const viewportWidth = window.innerWidth;
    const viewportHeight = window.innerHeight;
    for (const node of scopes.flatMap((scope) => Array.from(scope.querySelectorAll("canvas")))) {
      const style = window.getComputedStyle(node);
      if (style.display === "none" || style.visibility === "hidden") continue;
      if (parseFloat(style.opacity) === 0) continue;
      const rect = node.getBoundingClientRect();
      const left = Math.max(0, rect.left + node.clientLeft);
      const top = Math.max(0, rect.top + node.clientTop);
      const right = Math.min(viewportWidth, rect.left + node.clientLeft + node.clientWidth);
      const bottom = Math.min(viewportHeight, rect.top + node.clientTop + node.clientHeight);
      if (right <= left || bottom <= top) continue;
      const classes = (node.getAttribute("class") || "").trim().split(/\s+/).filter(Boolean);
      const hint = node.id
        ? `#${node.id}`
        : classes.length
          ? `canvas.${classes[0]}`
          : `canvas[${canvasRects.length}]`;
      canvasRects.push({ hint, x: left, y: top, width: right - left, height: bottom - top });
    }
    return {
      bodyTextLength: document.body ? document.body.innerText.trim().length : 0,
      rootChildCount: root ? root.childElementCount : 0,
      rootTextLength: root ? (root.textContent || "").trim().length : 0,
      imageCount: imgs.length,
      loadedImageCount,
      mediaBboxCount,
      canvasRects,
      viewportWidth,
      viewportHeight,
    };
  });
}

// Sum the length of text that is actually PAINTED to the frame — text whose
// element ancestor chain is not hidden by `display:none` / `visibility:hidden`
// and is not collapsed to `opacity:0`, and which occupies a non-zero box. This
// is the signal the blank-frame gate uses to catch a reveal-suppressed capture:
// a frame whose DOM rendered text (so `bodyTextLength > 0`) but whose every
// section is still sitting at the `opacity:0` start of an entrance animation
// that never fired, leaving the screenshot blank. Counts text mid-transition
// (any opacity above exactly 0) as visible, so a reveal that has begun is not
// flagged. Returns `undefined` when the DOM-walking / computed-style APIs are
// unavailable (e.g. a stubbed test target) so callers fall back to the legacy
// DOM-presence behavior rather than treating an un-measurable frame as blank.
async function collectVisibleTextLength(target) {
  return target.evaluate(() => {
    if (
      typeof document.createTreeWalker !== "function" ||
      typeof window.getComputedStyle !== "function" ||
      typeof NodeFilter === "undefined"
    ) {
      return undefined;
    }
    const root = document.body || document.documentElement;
    if (!root) return 0;
    const isHidden = (el) => {
      for (
        let node = el;
        node && node.nodeType === 1;
        node = node.parentElement
      ) {
        const style = window.getComputedStyle(node);
        if (!style) continue;
        if (style.display === "none" || style.visibility === "hidden")
          return true;
        if (parseFloat(style.opacity) === 0) return true;
      }
      return false;
    };
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    let total = 0;
    let node;
    while ((node = walker.nextNode())) {
      const text = (node.nodeValue || "").trim();
      if (!text) continue;
      const el = node.parentElement;
      if (!el || isHidden(el)) continue;
      const rect = el.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) continue;
      // Only text whose box intersects the viewport is painted into the
      // full-viewport shot. Text laid out entirely off-screen (a component
      // pushed past the left edge) leaves the frame blank, so it must not
      // count toward "this capture has content".
      if (
        rect.right <= 0 ||
        rect.bottom <= 0 ||
        rect.left >= window.innerWidth ||
        rect.top >= window.innerHeight
      ) {
        continue;
      }
      total += text.length;
    }
    return total;
  });
}

// Is the frame canvas-dominated right now — visible canvas/svg/video and no
// visible text? Reads the same content state the blank gate classifies on.
// Best-effort: a frame that cannot be measured reads as NOT canvas, so the
// caller keeps its ordinary DOM behavior instead of refusing on a guess.
async function probeCanvasDominated(frame) {
  try {
    const state = await collectContentState(frame);
    const visible = await collectVisibleTextLength(frame);
    if (typeof visible === "number") state.visibleTextLength = visible;
    return isCanvasDominated(state);
  } catch (_) {
    return false;
  }
}

// The largest visible canvas's area beside the viewport's, in CSS px², for
// `canvasCoversViewport`. `null` when the frame cannot be measured.
async function collectCanvasGeometry(frame) {
  try {
    return await frame.evaluate(() => {
      let largestCanvasArea = 0;
      const canvases = document.querySelectorAll("canvas");
      for (let i = 0; i < canvases.length; i++) {
        const r = canvases[i].getBoundingClientRect();
        const cs = getComputedStyle(canvases[i]);
        if (cs.visibility === "hidden" || cs.display === "none") continue;
        const w = Math.max(0, Math.min(r.right, window.innerWidth) - Math.max(r.left, 0));
        const h = Math.max(0, Math.min(r.bottom, window.innerHeight) - Math.max(r.top, 0));
        largestCanvasArea = Math.max(largestCanvasArea, w * h);
      }
      return { largestCanvasArea, viewportArea: window.innerWidth * window.innerHeight };
    });
  } catch (_) {
    return null;
  }
}

// The canvas probe for a TEXT MISS, deliberately wider than
// `probeCanvasDominated`: a painted UI often keeps a little DOM text (a title
// bar, a hidden IME input's label, a version badge), which makes the page not
// canvas-dominated and sent every painted-UI miss to the "check your spelling"
// branch. A miss is already a miss, so naming the canvas when one covers most
// of the viewport cannot turn a working step into a failing one. The text
// WAIT keeps the strict probe, because it refuses up front.
async function probeCanvasTextMiss(frame) {
  if (await probeCanvasDominated(frame)) return true;
  return canvasCoversViewport(await collectCanvasGeometry(frame));
}

// Decode a PNG screenshot buffer to `{ width, height, data }` (RGBA) with the
// pngjs codec Playwright already bundles, resolved through the same
// `playwright` install capture launches — so the uniform-frame check adds no
// dependency. Returns null when the codec or the frame cannot be read; the
// caller then skips the pixel check rather than failing a capture on a
// decoder problem.
function decodeScreenshotPng(buffer) {
  try {
    const playwrightDir = path.dirname(require.resolve("playwright/package.json"));
    const { PNG } = require(
      require.resolve("playwright-core/lib/utilsBundle", { paths: [playwrightDir] }),
    );
    return PNG.sync.read(buffer);
  } catch (_) {
    return null;
  }
}

// A decoder for `shot` that decodes at most once, however many checks call it.
// The frame check and the per-canvas check both read the same pixels, and a
// full-page PNG decode is the expensive part of either.
function memoizedDecode(shot, decode = decodeScreenshotPng) {
  let decoded;
  return () => {
    if (decoded === undefined) decoded = decode(shot);
    return decoded;
  };
}

// The largest share of the frame a painted region may cover and still read as
// a small widget rather than a frame that painted broadly but flatly.
const MINIMAL_RENDER_MAX_PAINTED_FRACTION = 0.05;

// A blank issue for a canvas-dominated capture whose frame is one flat color,
// or null. A canvas-dominated page passes the DOM blank gate on its canvas's
// bounding box alone, so the pixels it actually painted are checked here.
// DOM-rendered pages never reach the pixel check, `allowMinimalRender` is the
// deliberate opt-out for a scenario whose intended frame is empty, and a frame
// that cannot be decoded is not judged (null) rather than failed.
//
// A flat-looking frame is not always an unpainted one: a small, pale widget
// averages away in the luma grid. So the failure measures what was painted and
// names `allowMinimalRender` first when a small region was — the widget drew,
// and waiting longer for a first paint (readySignal) would fail the same way.
function canvasBlankIssue(
  shot,
  contentState,
  { allowMinimalRender = false, url = null, decode = decodeScreenshotPng } = {},
) {
  if (allowMinimalRender || !isCanvasDominated(contentState)) return null;
  const decoded = decode(shot);
  if (!decoded || frameHasVisualContent(decoded)) return null;
  const { paintedPixels, bbox } = frameContentStats(decoded);
  const region = bbox
    ? `${paintedPixels} px painted in a ${bbox.width}×${bbox.height} region`
    : null;
  if (
    region &&
    paintedPixels <= decoded.width * decoded.height * MINIMAL_RENDER_MAX_PAINTED_FRACTION
  ) {
    return createIssue(
      "blank",
      `Minimal render detected: ${region} at low contrast — this looks like a small widget, not a blank canvas; set "allowMinimalRender": true on the scenario.`,
      { url },
    );
  }
  const stats = region ? ` (${region} at low contrast.)` : "";
  return createIssue(
    "blank",
    `Canvas painted nothing: the page is a canvas with no visible text, and the captured frame is a single flat color. The app has not drawn its first frame (or drew it to a buffer that was never presented). Declare capture.readySignal in .codeyam/stack.json so capture waits for the first paint; if this scenario is meant to be empty, set allowMinimalRender.${stats}`,
    { url },
  );
}

// The smallest share of the viewport a canvas must cover before its region is
// pixel-checked on its own. Matches the minimal-render fraction, so a sparkline
// or an icon-sized canvas is left alone and only a real view (a 3D scene, a
// plot, a game area) can fail the capture for painting nothing.
const SIZEABLE_CANVAS_MIN_FRACTION = 0.05;

// Edge inset, in frame pixels, applied to each canvas crop so rounding at a
// fractional device-pixel boundary never pulls a neighbouring pixel in.
const CANVAS_CROP_INSET = 1;

// The canvases worth pixel-checking: those covering at least
// SIZEABLE_CANVAS_MIN_FRACTION of the viewport. Pure: `rects` are CSS-px
// `{ hint, x, y, width, height }` and `viewportArea` is CSS px². An
// unmeasurable viewport yields nothing, so the check never runs on a guess.
function sizeableCanvasRects(rects, viewportArea) {
  if (!Array.isArray(rects) || !(viewportArea > 0)) return [];
  return rects.filter(
    (r) =>
      r && r.width > 0 && r.height > 0 && r.width * r.height >= viewportArea * SIZEABLE_CANVAS_MIN_FRACTION,
  );
}

// Crop `rect` (CSS px, already offset into the screenshot's coordinate space)
// out of a decoded RGBA frame, scaling by `scale` frame pixels per CSS px and
// insetting CANVAS_CROP_INSET on each edge. Returns a decoded frame, or null
// when the crop falls outside the frame or collapses to nothing.
function cropFrame(image, rect, scale = 1) {
  if (!isDecodedFrame(image) || !rect || !(scale > 0)) return null;
  const x0 = Math.max(0, Math.ceil(rect.x * scale) + CANVAS_CROP_INSET);
  const y0 = Math.max(0, Math.ceil(rect.y * scale) + CANVAS_CROP_INSET);
  const x1 = Math.min(image.width, Math.floor((rect.x + rect.width) * scale) - CANVAS_CROP_INSET);
  const y1 = Math.min(image.height, Math.floor((rect.y + rect.height) * scale) - CANVAS_CROP_INSET);
  const width = x1 - x0;
  const height = y1 - y0;
  if (width <= 0 || height <= 0) return null;
  const data = new Uint8Array(width * height * 4);
  for (let y = 0; y < height; y += 1) {
    const start = ((y0 + y) * image.width + x0) * 4;
    data.set(image.data.subarray(start, start + width * 4), y * width * 4);
  }
  return { width, height, data };
}

// How many of the page's own console / pageerror messages a per-canvas blank
// issue quotes. A broken WebGL view usually logs its cause; one or two lines
// name it, more bury the canvas the message is about.
const CANVAS_BLANK_QUOTED_ERRORS = 2;

// The messages of the capture's console / pageerror issues, in order — the
// page's own account of what went wrong, for a blank-canvas message to quote.
function pageErrorMessages(issues) {
  if (!Array.isArray(issues)) return [];
  return issues
    .filter((i) => i && (i.kind === "console" || i.kind === "pageerror"))
    .map((i) => i.message);
}

// The sentence a per-canvas blank issue ends its diagnosis with: the first
// CANVAS_BLANK_QUOTED_ERRORS page errors, quoted, or — when the page logged
// none — where to look for the WebGL error it did not surface.
function canvasBlankErrorNote(pageErrors) {
  const quoted = (pageErrors || []).slice(0, CANVAS_BLANK_QUOTED_ERRORS);
  return quoted.length
    ? ` The page logged: ${quoted.map((m) => `"${m}"`).join("; ")}.`
    : " Check the browser console for WebGL errors.";
}

// One blank issue per sizeable canvas whose own region of the frame is a single
// flat color, on a page that is NOT canvas-dominated (that case is the frame
// check's, `canvasBlankIssue`). A canvas inside a DOM page — a demo beside a
// form, a chart under a heading — passes the DOM blank gate on the page's text,
// so its pixels are checked here, each on its own crop. A region with any
// painted pixel passes: a faint plot line is content, and only a canvas that
// drew nothing at all fails. `allowMinimalRender` opts the whole scenario out;
// an undecodable frame or an unmeasurable viewport is not judged.
//
// `offset` is the capture frame's position in the screenshot (non-zero when
// the app runs in a harness iframe) and `screenshotCssWidth` the screenshot's
// width in CSS px, from which the device-pixel scale is derived.
function canvasRegionBlankIssues(
  shot,
  contentState,
  {
    allowMinimalRender = false,
    url = null,
    decode = decodeScreenshotPng,
    offset = { x: 0, y: 0 },
    screenshotCssWidth = null,
    pageErrors = [],
  } = {},
) {
  if (allowMinimalRender || !contentState || isCanvasDominated(contentState)) return [];
  const viewportArea = (contentState.viewportWidth || 0) * (contentState.viewportHeight || 0);
  const rects = sizeableCanvasRects(contentState.canvasRects, viewportArea);
  if (rects.length === 0) return [];
  const decoded = decode(shot);
  const cssWidth = screenshotCssWidth || contentState.viewportWidth;
  if (!decoded || !(cssWidth > 0)) return [];
  const scale = decoded.width / cssWidth;
  const errorNote = canvasBlankErrorNote(pageErrors);
  const issues = [];
  for (const rect of rects) {
    const crop = cropFrame(
      decoded,
      { x: rect.x + offset.x, y: rect.y + offset.y, width: rect.width, height: rect.height },
      scale,
    );
    if (!crop || frameHasVisualContent(crop)) continue;
    if (frameContentStats(crop).paintedPixels > 0) continue;
    const size = `${Math.round(rect.width)}×${Math.round(rect.height)}`;
    issues.push(
      createIssue(
        "blank",
        `Canvas ${rect.hint} (${size}) painted nothing: its region of the frame is a single flat color although the rest of the page rendered. The app's canvas view is blank in the capture browser.${errorNote} If this state is meant to be empty, set allowMinimalRender on the scenario.`,
        { url },
      ),
    );
  }
  return issues;
}

module.exports = {
  collectContentState,
  collectVisibleTextLength,
  probeCanvasDominated,
  collectCanvasGeometry,
  probeCanvasTextMiss,
  decodeScreenshotPng,
  memoizedDecode,
  canvasBlankIssue,
  sizeableCanvasRects,
  cropFrame,
  SIZEABLE_CANVAS_MIN_FRACTION,
  pageErrorMessages,
  canvasBlankErrorNote,
  canvasRegionBlankIssues,
};

// Pixel-path script: collectContentState feeds the blank gate and settling, so
// its code and this number both feed the capture pipeline id.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
