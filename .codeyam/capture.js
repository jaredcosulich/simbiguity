#!/usr/bin/env node
// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.7  protocol: 1  build: dc66171758a855274591780b01f7bc52da48ad83  source-sha256: 41339d5934c15c0bc0edf3841b0a72a95a58fa4e2500d21fc4d5075928df578b

// Render environment (colorScheme, deviceScaleFactor, userAgent, locale,
// timezoneId, reduceMotion, forcedColors) is read from config when present
// and passed to browser.newContext(). This is what makes screenshots match
// the Live Preview iframe's host browser — see docs/rendering.md.
//
// iframeBackground is forwarded to buildIframeHarness so the capture paints
// the user's editor-shell background (or whatever the UI detected) behind
// the iframe instead of a hardcoded white.

const fs = require("fs");
const path = require("path");
const {
  launchChromiumWithSelfHeal,
  launchScaleOf,
  createWarmContext,
  pageScopedCaptureTarget,
} = require("./scenario-launch");
const {
  DEV_SERVER_DOWN_HEADER,
  classifyInteractionEffect,
  resolvePixelClip,
  interactionEffectSignal,
  fingerprintHtml,
  getDOMFingerprint,
  mergeVisibleTextLength,
  isCrossOriginRequest,
  isCaptureFatalRequestFailure,
  isDevServerPlaceholderResponse,
  buildCaptureContextOptions,
  attachCaptureCollectors,
  navigationStatusIssue,
  resolveSettleBudgets,
  collectRenderedContent,
  scenarioErrorMarkerIssue,
  driveSingleInteraction,
  decorateCaptureResult,
  wasmCompileTimingInit,
  readWasmLoadTimings,
} = require("./scenario-check-run");
const {
  resolveCaptureClock,
  installCaptureClock,
  freezeCaptureClock,
  resumeCaptureClock,
  chooseCapturedFrame,
  nondeterministicRecordPath,
  readCommittedFrame,
  commitChosenFrame,
} = require("./scenario-capture-clock");

const {
  buildSettleAdvisory,
  stripStateSelector,
  collectCssRuleMatches,
} = require("./scenario-metrics");

const {
  canvasBlankIssue,
  canvasRegionBlankIssues,
  decodeScreenshotPng,
  memoizedDecode,
  pageErrorMessages,
} = require("./scenario-content-probe");

const {
  createIssue,
  pushIssue,
  buildResult,
  RELOADED_AFTER_READY,
  retryOnLiveReload,
} = require("./scenario-issues");

const { attachHttpMocks, recordInPageMockHits } = require("./scenario-mocks");
const { PAGE_STATE_TEXT_NODE_CAP, dumpPageState } = require("./scenario-page-state");
const { resolveRenderHubFiles } = require("./scenario-check-hub-functions");
const {
  resolveRenderedSourcesAttribution,
  armRenderedSourcesAttribution,
  renderedSourcesRecordPath,
  recordRenderedSources,
  renderedSourcesFromOutcome,
} = require("./scenario-check-attribution");
const { runArmedWithDeadline } = require("./scenario-check-attribution-retry");

const {
  assertAppPortReachable,
  defaultReadServerState,
  loadScenarioInIframe,
  loadScenarioTopLevel,
  resolveHarnessOrigin,
} = require("./scenario-navigation");
const { logCaptureTiming } = require("./scenario-capture-timing");
const {
  waitForStablePage,
  waitForReadySignal,
  watchNavigationAfterReady,
  createNetworkTracker,
  waitForNetworkQuiet,
  scrollThroughDocument,
  forceFinalVisualState,
  centerCaptureWrapper,
  isCanvasInteraction,
  performInteraction,
  pixelSnapshot,
  samePixels,
  waitForPixelStable,
  waitForPredicate,
  performInteractionSequence,
  assertIsolatedComponentResolved,
} = require("./scenario-playwright");
const { devicePixelRatioOf } = require("./scenario-targeting");

// Name of the cookie the editor's control-API accepts the session token in —
// must match `SESSION_COOKIE` in crates/control-api/src/origin_guard.rs. On a
// non-loopback (cloud) bind the control-API requires this token on the harness
// route (`/__codeyam_harness`); without it the top-level harness navigation 401s
// and `#scenario-frame` never attaches, so EVERY capture times out. The browser
// UI carries this cookie automatically; the headless capturer does not, so we
// inject it here from the on-box 0600 token file.
const SESSION_COOKIE = "cy_session";

// The loopback names the editor can be addressed by. A cookie is scoped by
// HOST, and the jar does NOT treat these as interchangeable: a cookie stored for
// `localhost` is simply not sent to `127.0.0.1`. That matters because the two
// token-gated capture routes resolve their origin differently — the harness
// route via `resolveHarnessOrigin()` (typically `localhost`), the preview-proxy
// route via `PROXY_CAPTURE_LOOPBACK` in handlers.rs, which is deliberately
// IPv4-pinned to `127.0.0.1` so it matches the forwarder's own pinning. Scoping
// the cookie to `localhost` alone therefore authenticated the harness route and
// left every `/__codeyam_preview` capture with no credential, so `preview-verify`
// / `preview-interact` / `preview-flow` all 401'd on a non-loopback bind.
// Emitting one cookie per alias is the fix: same token, same on-box editor,
// whichever name the capture URL happens to use.
const LOOPBACK_COOKIE_DOMAINS = ["localhost", "127.0.0.1"];

// Extract the host from an origin string, or null when it is unparseable.
function originHost(origin) {
  try {
    return new URL(origin).hostname;
  } catch (_) {
    return null;
  }
}

// Read the on-box `.codeyam/session-token` (0600), or `null` when there is
// none. Every control-API call the capture makes is token-gated on a
// non-loopback bind, and its three callers were each re-deriving this path;
// one reader means a capture cannot authenticate one route and silently fail
// to authenticate another. Never throws — an unreadable file reads as absent,
// which degrades to the un-credentialed behavior a loopback bind is happy with.
function readSessionToken() {
  try {
    const p = path.join(process.cwd(), ".codeyam", "session-token");
    return fs.existsSync(p) ? fs.readFileSync(p, "utf8").trim() || null : null;
  } catch (_) {
    return null;
  }
}

// Build the Playwright cookie array that authenticates the capture context to
// the editor's token-gated control-API. Reads the on-box `.codeyam/session-token`
// (0600) and emits a `cy_session` cookie for every host the capture might address
// the editor by (see `LOOPBACK_COOKIE_DOMAINS`); cookies are port-agnostic, so
// one per host covers the harness origin on the control port, the preview-proxy
// route, and any `/api` call on the app-proxy port. A non-loopback harness origin
// (a cloud tunnel domain) additionally gets its own host, since no loopback alias
// would match it. Returns `[]` — a no-op — when there is no token file (a
// loopback bind that never persisted one) or no resolvable harness origin, so a
// laptop capture is completely unaffected. `deps` is injectable so the builder is
// unit-testable without disk.
function buildSessionTokenCookies({
  readTokenFile = readSessionToken,
  harnessOrigin = resolveHarnessOrigin(),
} = {}) {
  try {
    const token = readTokenFile();
    if (!token || !harnessOrigin) return [];
    const host = originHost(harnessOrigin);
    const domains = [...LOOPBACK_COOKIE_DOMAINS];
    // A tunnelled/cloud harness origin is not a loopback alias, so it needs its
    // own entry or the harness navigation goes out uncredentialed.
    if (host && !domains.includes(host)) domains.push(host);
    return domains.map((domain) => ({
      name: SESSION_COOKIE,
      value: token,
      domain,
      path: "/",
      httpOnly: true,
      sameSite: "Lax",
    }));
  } catch (_) {
    // A missing/unreadable token file must never break capture on a loopback
    // bind where the token isn't required anyway — degrade to no cookie.
    return [];
  }
}

// True when a non-empty on-box `.codeyam/session-token` exists (the same
// 0600 file `buildSessionTokenCookies` reads). Used by the capability-skew
// guard to tell "no token, loopback bind, nothing to inject" (fine) apart from
// "a token exists but the capture produced no cookie" (a stale capture script
// heading into a guaranteed 401). Never throws — an unreadable file reports
// absent, degrading to today's behavior.
function onBoxSessionTokenExists() {
  return readSessionToken() !== null;
}

// Pure predicate behind the capability-skew guard: true when the capture WILL
// use the token-gated harness route (an origin resolved) yet produced NO
// `cy_session` cookie despite an on-box token existing — the signature of a
// generated `.codeyam/capture.js` stale relative to the harness route, heading
// into a guaranteed 401. Separated from the throw so the decision is
// unit-testable without a browser context. Returns false the moment any leg is
// absent (loopback bind with no harness origin, no token, or a cookie was
// produced), so a healthy capture never trips it.
function captureAuthSkewDetected({ harnessOrigin, cookieCount, tokenExists }) {
  return Boolean(harnessOrigin) && cookieCount === 0 && Boolean(tokenExists);
}

const { getInitScript } = require("./scenario-handlers");

const {
  buildCounterpartProbe,
  subpathHydrationEscalation,
  waitForHydration,
} = require("./scenario-interactivity");

// The content frame's own URL, or `null` when it cannot answer.
//
// `frame.url()` is the only correct source for the URL a hydration verdict is
// ABOUT. `page.url()` is the top-level document, which under the iframe harness
// is the wrapper — carrying the real route only percent-encoded inside its
// `?src=` parameter. `loadScenarioTopLevel` / `loadScenarioInIframe` both
// document the returned frame as uniformly usable, and its URL is right in every
// load shape: a top-level navigation (redirects followed, which is why
// `page.url()` was preferred originally), the harness iframe, the degraded
// `setContent` harness whose ancestor is `about:blank`, and a frame re-pointed
// by a `navigate` step — where a decoded `?src=` would be stale.
//
// A frame detached by a navigation mid-capture throws or returns `""`, and a
// reporting detail must never cost the capture, so every caller falls back to
// exactly the behavior that shipped before this existed.
function safeFrameUrl(frame) {
  try {
    const value = frame && frame.url();
    return typeof value === "string" && value ? value : null;
  } catch (_) {
    return null;
  }
}

// Resolve where the subpath-hydration verdict is POSTed and what headers carry
// it, or `null` when there is no reachable control port to report to. Pure.
//
// Split out of `reportSubpathHydrationFailure` because the AUTH half is where
// the real defect lives and the network half is what makes it untestable. Every
// control-API route is session-token-gated; this call is made from Node rather
// than from the browser context, so it carries no `cy_session` cookie and the
// token must ride as a Bearer header. Omit it and the POST is refused, the
// escalation silently never happens, and the capture still reports success —
// exactly the invisible failure this whole feature exists to end. As a pure
// function that contract is asserted with no server running.
//
// A loopback bind that never persisted a token yields no header, which the
// editor accepts; that is why the token is optional rather than required.
function subpathHydrationReportTarget({ controlPort, token }) {
  if (!(controlPort > 0)) return null;
  const headers = { "Content-Type": "application/json" };
  if (token) headers.Authorization = `Bearer ${token}`;
  return {
    url: `http://127.0.0.1:${controlPort}/api/editor-preview-subpath-hydration`,
    headers,
  };
}

// Tell the editor that this route proved dead under the `/__codeyam_preview`
// mount and alive at the app's own origin, so `/api/config` can escalate the
// preview off the subpath for the rest of the session.
//
// The verdict is worthless unless it reaches the decision-maker, and the
// capture process is the only thing that ever runs the two-origin experiment.
// It travels over the editor's control plane rather than a file so it is read
// on the next `/api/config` resolution — a launch-time channel could not vary
// per route.
//
// FAIL-SOFT ON EVERY LEG. A missing state file, a control port that is not
// listening, a non-2xx, a timeout: none of them may change the capture's
// outcome. The capture's job is to report what it saw, and it has already done
// that by the time this runs; a reporting failure costs the escalation, never
// the finding.
async function reportSubpathHydrationFailure(
  escalation,
  { readServerState = defaultReadServerState, readToken = readSessionToken } = {},
) {
  try {
    const state = readServerState();
    const target = subpathHydrationReportTarget({
      controlPort: state && state.controlPort,
      token: readToken(),
    });
    if (!target) return false;
    const response = await fetch(target.url, {
      method: "POST",
      headers: target.headers,
      body: JSON.stringify({
        failedUrl: escalation.failedUrl,
        counterpartUrl: escalation.counterpartUrl,
      }),
      signal: AbortSignal.timeout(5000),
    });
    return response.ok;
  } catch (_) {
    return false;
  }
}

// Decide-and-report the subpath-hydration escalation for one hydration verdict.
//
// Two call sites now run this exact sequence — the top-level wait in
// `runScenarioCheck` and the per-`navigate` wait in `runFlowSteps` — and both
// must read the verdict the same way, since a difference between them would be
// a route that escalates at the top level and silently does not one navigation
// deep. Hoisted once the second call site made the duplication real.
//
// Returns the escalation payload (or `null`) rather than a boolean, so the
// decision is assertable without a control port or a browser; `reportSubpath
// HydrationFailure` is already fail-soft on every leg, so a reporting failure
// costs the escalation and never the capture.
//
// Deliberately does NOT touch the caller's issue list: whether the finding is
// reported as an issue is the CALLER's concern and the two sites differ on it.
//
// `report` is injectable for the same reason `reportSubpathHydrationFailure`
// takes its own readers: the real one POSTs to the live control port, which a
// unit test must never do.
async function escalateSubpathHydration(
  hydration,
  { report = reportSubpathHydrationFailure } = {},
) {
  const escalation = subpathHydrationEscalation({
    crossOrigin: hydration.crossOrigin,
    url: hydration.issue && hydration.issue.url,
    counterpartUrl: hydration.counterpartUrl,
  });
  if (escalation) {
    await report(escalation);
  }
  return escalation;
}

// Read project-specific loading markers from `.codeyam/stack.json`
// (`capture.loadingMarkers`). The capture script runs with cwd = project dir
// (scenario_check.rs sets `.current_dir(project_dir)`), so this relative path
// resolves to the project's own config. An app's loading copy ("Loading…",
// "Please wait") is app-specific, so it lives in stack.json rather than being
// hardcoded into the shared harness; the codeyam-harness defaults in
// scenario-metrics.js always apply on top. Never throws — a missing or
// malformed stack.json just yields no extra markers.
function readStackLoadingMarkers() {
  try {
    const raw = fs.readFileSync(path.join(".codeyam", "stack.json"), "utf8");
    const stack = JSON.parse(raw);
    const markers = stack && stack.capture && stack.capture.loadingMarkers;
    return Array.isArray(markers)
      ? markers.filter((m) => typeof m === "string" && m.length > 0)
      : [];
  } catch (_) {
    return [];
  }
}

// A cold wasm compile under software WebGL (SwiftShader on a GPU-less VM) is
// slow, so the default wait for an app's ready signal is generous.
const DEFAULT_READY_TIMEOUT_MS = 30000;

// Normalize a declared ready signal: `readySignal` is a JS expression polled in
// the page until truthy; `readyTimeoutMs` bounds the wait. A missing, empty, or
// non-string signal means "no signal declared" (null), and a missing or
// non-positive timeout falls back to the default.
function resolveReadySignal(source) {
  const signal =
    source && typeof source.readySignal === "string" && source.readySignal.trim()
      ? source.readySignal.trim()
      : null;
  const timeoutMs =
    source && typeof source.readyTimeoutMs === "number" && source.readyTimeoutMs > 0
      ? source.readyTimeoutMs
      : DEFAULT_READY_TIMEOUT_MS;
  return { signal, timeoutMs };
}

// Read the app's declared readiness from `.codeyam/stack.json`
// (`capture.readySignal` / `capture.readyTimeoutMs`), beside the loading
// markers and for the same reason: only the app knows when a canvas it paints
// into is done — its pixels never move `innerHTML`, so DOM stability cannot
// tell. Never throws; an unreadable stack.json declares no signal.
function readStackReadySignal() {
  try {
    const raw = fs.readFileSync(path.join(".codeyam", "stack.json"), "utf8");
    const stack = JSON.parse(raw);
    return resolveReadySignal(stack && stack.capture);
  } catch (_) {
    return resolveReadySignal(null);
  }
}

// Read the app's declared rendered-sources signal from `.codeyam/stack.json`
// (`capture.renderedSourcesSignal`): a JS expression returning the source paths
// of the widgets the app actually drew. A canvas app routes every scenario
// through one entry, so static analysis cannot tell which widgets a seed
// reaches; only the running app can. Never throws; an unreadable stack.json or
// a missing/empty value declares no signal (null).
function readStackRenderedSourcesSignal() {
  try {
    const raw = fs.readFileSync(path.join(".codeyam", "stack.json"), "utf8");
    const stack = JSON.parse(raw);
    return normalizeRenderedSourcesSignal(stack && stack.capture);
  } catch (_) {
    return null;
  }
}

function normalizeRenderedSourcesSignal(source) {
  return source &&
    typeof source.renderedSourcesSignal === "string" &&
    source.renderedSourcesSignal.trim()
    ? source.renderedSourcesSignal.trim()
    : null;
}

// The rendered-sources signal this capture evaluates: one injected through
// config (unit tests) wins; otherwise stack.json's.
function resolveRenderedSourcesSignal(config, readStack = readStackRenderedSourcesSignal) {
  return config && typeof config.renderedSourcesSignal === "string"
    ? normalizeRenderedSourcesSignal(config)
    : readStack();
}

// The readiness this capture waits on: a `readySignal` injected through config
// (unit tests, and any caller that knows better) wins; otherwise stack.json's.
function resolveCaptureReadiness(config, readStack = readStackReadySignal) {
  return config && typeof config.readySignal === "string"
    ? resolveReadySignal(config)
    : readStack();
}

// The failure for a ready signal that never turned truthy. Names the expression
// and the wait, and points at the one thing the author controls: their app
// never set the signal (or the expression/timeout in stack.json is wrong).
function readySignalTimeoutIssue(readiness, url) {
  return createIssue(
    "ready-signal",
    `App never signalled ready: \`${readiness.signal}\` was still falsy after ${readiness.timeoutMs}ms. Your app never set its ready signal — set it once the first frame is painted, or fix capture.readySignal / capture.readyTimeoutMs in .codeyam/stack.json`,
    { url },
  );
}

// True when the scenario being captured scripts a `/ws/terminal` transcript or
// a WebSocket stream. Such captures need the REAL `WebSocket` so the server can
// replay the scripted agent state into the frame — `getInitScript` keeps its
// reconnect-silencing stub OFF for them (see the comment there). Read from the
// scenario file by slug (`config.scenarioId`), the same cwd-relative path
// `readStackLoadingMarkers` uses. Defaults to `false` (stub stays on, today's
// behavior) for the scenario-less CLI preview path or any unreadable/parse
// failure, so a missing file never accidentally un-stubs a live terminal.
function scenarioScriptsLiveSocket(config) {
  const slug = config && config.scenarioId;
  if (!slug) return false;
  try {
    const raw = fs.readFileSync(
      path.join(".codeyam", "scenarios", `${slug}.json`),
      "utf8",
    );
    const mocks = (JSON.parse(raw) || {}).mocks || {};
    const transcripts = mocks.transcripts || {};
    const streams = mocks.streams || {};
    return Object.keys(transcripts).length > 0 || Object.keys(streams).length > 0;
  } catch (_) {
    return false;
  }
}

// The canvas form of a flow `waitFor` (`{"canvas": true}`): hold until two
// consecutive screenshots match. The shot is clipped to the page's canvas when
// one resolves, as the other canvas settles are, so an unrelated spinner
// elsewhere cannot keep it unsettled; with no canvas it uses the viewport.
// THROWS naming the settle and the bound when the frame never stops changing —
// the same fail-loud contract the DOM wait keeps, never a silent pass.
async function waitForCanvasSettle(
  page,
  frame,
  step,
  {
    defaultTimeoutMs = 8000,
    resolveClip = resolvePixelClip,
    pixelSettle = waitForPixelStable,
  } = {},
) {
  const { timeoutMs } = step || {};
  const bound =
    typeof timeoutMs === "number" && timeoutMs > 0 ? timeoutMs : defaultTimeoutMs;
  const { clip } = await resolveClip(frame, { action: "click", selector: "canvas" });
  if (!(await pixelSettle(page, { clip, timeoutMs: bound }))) {
    throw new Error(
      `waitFor: the canvas frame did not settle (two consecutive equal ` +
        `screenshots) within ${bound}ms — something on it is still moving ` +
        `(a spinner or a running animation). Raise timeoutMs, or drop the ` +
        `wait and capture.`,
    );
  }
}

// Where page-level keystrokes went, from the element that held keyboard focus
// when a `key` / `type` step was dispatched: `editable` (a text input, textarea, or
// contenteditable), `canvas`, `body`, or `other`. Pure, over a plain
// `{ tagName, isContentEditable }` descriptor; `null` when focus was unreadable.
//
// This is what tells a canvas UI's typed text apart from its shortcuts. A typed
// `c` that lands in a text field and one that switches the app to its Circle
// tool both repaint the canvas, so the effect verdict reads `changed` either
// way. The focused element does not: an immediate-mode UI that focuses a field
// moves DOM focus to an input of its own (eframe's text agent), so a focused
// field reads `editable` on any framework that does this, with no framework
// knowledge here.
function classifyKeyTarget(focused) {
  if (!focused || typeof focused.tagName !== "string") return null;
  const tag = focused.tagName.toUpperCase();
  if (tag === "INPUT" || tag === "TEXTAREA" || focused.isContentEditable === true) {
    return "editable";
  }
  if (tag === "CANVAS") return "canvas";
  if (tag === "BODY" || tag === "HTML") return "body";
  return "other";
}

// The focused element inside `frame`, descending through same-origin iframes
// (focus on an `<iframe>` element means the keys went into its document).
// Never throws: an unreadable focus is reported as unknown, not as a failure.
async function readKeyTarget(frame) {
  try {
    const focused = await frame.evaluate(() => {
      let el = document.activeElement;
      while (el && el.tagName === "IFRAME") {
        let inner = null;
        try {
          inner = el.contentDocument && el.contentDocument.activeElement;
        } catch (_) {
          inner = null;
        }
        if (!inner) break;
        el = inner;
      }
      return el ? { tagName: el.tagName, isContentEditable: el.isContentEditable === true } : null;
    });
    return classifyKeyTarget(focused);
  } catch (_) {
    return null;
  }
}

// One flow step's effect verdict, as `preview-flow` reports it: the same
// `classifyInteractionEffect` / `interactionEffectSignal` pair a single
// `preview-interact` uses, tagged with the step's 1-based index and verb so
// the CLI can name the step that did nothing. A pointer step also carries the
// `geometry` `performInteraction` returned (target size, where it landed, any
// off-target warning) and the page's device pixel ratio, so the report can say
// where the pointer went; the fields are omitted, not null, for other verbs.
// `keyTarget` likewise rides along only on the keyboard steps that measured one.
function buildStepEffect(
  step,
  action,
  {
    beforeFingerprint,
    afterFingerprint,
    hydrated,
    pixelsChanged,
    geometry,
    devicePixelRatio,
    keyTarget,
  },
) {
  const effect = {
    step,
    action,
    effect: classifyInteractionEffect(
      beforeFingerprint,
      afterFingerprint,
      hydrated,
      pixelsChanged,
    ),
    effectSignal: interactionEffectSignal(beforeFingerprint, afterFingerprint, pixelsChanged),
  };
  if (geometry) {
    Object.assign(effect, geometry);
    if (typeof devicePixelRatio === "number") effect.devicePixelRatio = devicePixelRatio;
  }
  if (keyTarget) effect.keyTarget = keyTarget;
  return effect;
}

// Pause after scrolling the document to trip scroll-gated reveal observers, so
// the IntersectionObserver callbacks fire and any opacity/transform entrance
// transition begins before we measure visible content and screenshot. Driven
// through `page.waitForTimeout` so it is a real wait in Playwright but instant
// against the stubbed pages in unit tests.
const REVEAL_SETTLE_MS = 600;

// Whether a capture must pause `REVEAL_SETTLE_MS` for scroll-gated reveals.
// Always, unless the app signalled ready (`readyFastPath`) AND the document has
// nothing below the fold to reveal: `scrollHeight` (what the scroll-through
// measured, null when it could not) fits within `viewportHeight`.
function revealSettleNeeded({ readyFastPath, scrollHeight, viewportHeight }) {
  if (!readyFastPath) return true;
  if (typeof scrollHeight !== "number") return true;
  return scrollHeight > viewportHeight;
}

// Reveal-suppression fix: scroll-gated entrance animations (content held at
// `opacity:0` until an IntersectionObserver fires on scroll) render blank in
// isolation, where the app shell that wires those observers is absent.
// Emulate reduced motion — so reduced-motion-aware stylesheets drop their
// entrance animations and render the final state — and scroll the document
// end-to-end to trip every observer, so the content reveals BEFORE we
// measure and screenshot it, with no per-project force-reveal script. Both
// are best-effort: a page/frame that cannot emulate or scroll (a
// backend/static capture, a stubbed test target) is a no-op.
async function revealScrollGatedContent(page, frame, { readyFastPath, height }) {
  if (typeof page.emulateMedia === "function") {
    await page.emulateMedia({ reducedMotion: "reduce" }).catch(() => {});
  }
  const scrollHeight = await scrollThroughDocument(frame).catch(() => null);
  if (
    typeof page.waitForTimeout === "function" &&
    revealSettleNeeded({ readyFastPath, scrollHeight, viewportHeight: height || 900 })
  ) {
    await page.waitForTimeout(REVEAL_SETTLE_MS);
  }
}

// Push one `unhandledrejection` issue per rejection the page's init script
// recorded on `window.__codeyamUnhandledRejections` before the frame settled.
async function pushUnhandledRejectionIssues(page, frame, url, issues) {
  const rejectionMessages = await frame.evaluate(
    () => window.__codeyamUnhandledRejections || [],
  );
  for (const message of rejectionMessages) {
    pushIssue(
      issues,
      createIssue("unhandledrejection", message, {
        url: page.url() || url,
      }),
    );
  }
}

// Return a copy of `headers` with every name in `markerNames` removed.
// Names are matched case-insensitively against the (lowercased) header keys
// Playwright reports. Pure — never mutates its input — so unrelated headers
// (Accept, User-Agent, a scenario's own requestHeaders) survive untouched.
function stripMarkerHeaders(headers, markerNames) {
  const out = { ...headers };
  for (const name of markerNames) {
    delete out[name.toLowerCase()];
  }
  return out;
}

// Apply the scenario's merged `browserState` to a Playwright context and
// stamp the codeyam capture markers on every request the context makes.
//
// Cookies need a concrete URL to bind to (Playwright requires either
// `url` or `domain`+`path`); we derive domain/path from the requested
// capture URL when the scenario didn't pin them. Request headers go
// through `setExtraHTTPHeaders` so every navigation and resource
// request in the context carries them.
//
// Every capture-originated request carries `X-Codeyam-Capture: 1` (and
// `X-Codeyam-Scenario: <slug>` when a scenario is active) so a dev-server
// log can tell the headless capture apart from the operator's own browser
// hitting the same route — they are otherwise indistinguishable. These are
// defaults: a scenario's own `requestHeaders` are merged on top and win,
// so a user can override or clear them.
async function applyBrowserState(context, config) {
  const state = (config && config.browserState) || {};
  const cookies = state.cookies || {};
  const cookieEntries = Object.entries(cookies);
  if (cookieEntries.length > 0) {
    let host = "127.0.0.1";
    try {
      host = new URL(config.url).hostname || host;
    } catch (_) {
      /* fall back to localhost if config.url is malformed */
    }
    const playwrightCookies = cookieEntries.map(([name, raw]) => {
      const descriptor =
        raw && typeof raw === "object" && !Array.isArray(raw) ? raw : {};
      const value = typeof raw === "string" ? raw : descriptor.value || "";
      return {
        name,
        value,
        domain: descriptor.domain || host,
        path: descriptor.path || "/",
        sameSite: descriptor.sameSite || "Lax",
        httpOnly: descriptor.httpOnly === true,
        secure: descriptor.secure === true,
      };
    });
    await context.addCookies(playwrightCookies);
  }
  const codeyamHeaders = {
    "X-Codeyam-Capture": "1",
    ...(config && config.scenarioId
      ? { "X-Codeyam-Scenario": config.scenarioId }
      : {}),
  };
  // Scenario `requestHeaders` are merged last so a user value overrides
  // the codeyam default (e.g. setting `X-Codeyam-Capture: "0"` as an
  // escape hatch). `codeyamHeaders` always has at least the capture marker,
  // so this fires on every capture — including ones with no browserState.
  const headers = { ...codeyamHeaders, ...(state.requestHeaders || {}) };
  if (Object.keys(headers).length > 0) {
    await context.setExtraHTTPHeaders(headers);
  }

  // Tell the page it is under capture, before any app script runs. Browsers do
  // not let page JS set headers on a WebSocket handshake, so the
  // `X-Codeyam-Capture` header above cannot reach `/ws/terminal` — this flag is
  // how a chat surface learns to render a placeholder instead of opening a
  // socket, and how it knows to mark the socket it does open. Landing first
  // also means app code cannot spoof it.
  //
  // `liveSocket` mirrors `scenarioScriptsLiveSocket`: the page's WebSocket is
  // only left un-stubbed when the scenario scripts a transcript or a stream.
  // The page needs BOTH bits, because the right behavior differs:
  //
  //   liveSocket true  — connect. The server replays the scripted transcript
  //                      (a real conversation in the screenshot), or refuses
  //                      the spawn if none matched. These are the scenarios
  //                      that could reach a real agent, so they are the ones
  //                      the server-side refusal actually guards.
  //   liveSocket false — the harness stubs the socket, so a connect can never
  //                      reach the server and never gets refused; it just
  //                      retries and bakes a varying "Reconnecting… (attempt N
  //                      of 15)" counter into the screenshot. Don't connect.
  //
  // Registered UNCONDITIONALLY, not inside the storage branch below: every
  // capture needs it, for the same reason `codeyamHeaders` is always present.
  await context.addInitScript(
    (liveSocket) => {
      try {
        window.__codeyamCapture = true;
        window.__codeyamCaptureLiveSocket = liveSocket;
      } catch (_) {
        // Never fail a capture over the marker; the server-side refusal is the
        // load-bearing half and does not depend on this.
      }
    },
    scenarioScriptsLiveSocket(config),
  );

  // Strip the codeyam capture markers (and any scenario request headers) from
  // CROSS-ORIGIN requests. setExtraHTTPHeaders applies context-wide, so the
  // custom `X-Codeyam-*` headers ride along on third-party subresource
  // requests (Google Fonts, CDNs, external APIs) too — and a non-safelisted
  // request header forces a CORS preflight those hosts reject
  // (`Request header field x-codeyam-capture is not allowed`), which fails the
  // whole capture. The markers are only meaningful to the app's OWN dev server
  // (same-origin), so re-send cross-origin requests without them. Same-origin
  // requests are never matched here, so dev-module/HMR loading is untouched.
  let appOrigin = null;
  try {
    appOrigin = new URL(config.url).origin;
  } catch (_) {
    /* malformed capture URL — skip the cross-origin guard entirely */
  }
  if (appOrigin && typeof context.route === "function") {
    // Only the codeyam markers are stripped — a scenario's own requestHeaders
    // are the author's deliberate choice and left intact.
    const markerNames = Object.keys(codeyamHeaders);
    await context.route(
      (url) => isCrossOriginRequest(url, appOrigin),
      async (route) => {
        const reqHeaders = stripMarkerHeaders(route.request().headers(), markerNames);
        await route.continue({ headers: reqHeaders });
      },
    );
  }

  // Seed the scenario's `browserState.localStorage` / `.sessionStorage` into
  // the page before any app JS runs. Storage-gated UI (first-run banners,
  // dismissed-prompt flags, persisted view state) is otherwise
  // uncontrollable at capture time. Playwright serializes the function and
  // its arg into the page context, so the function body must not close over
  // outer variables. Only registered when the scenario actually carries
  // storage, preserving the pre-storage capture context for everyone else.
  const localStorageSeed = state.localStorage || {};
  const sessionStorageSeed = state.sessionStorage || {};
  if (
    Object.keys(localStorageSeed).length > 0 ||
    Object.keys(sessionStorageSeed).length > 0
  ) {
    await context.addInitScript(
      (storage) => {
        try {
          for (const [key, value] of Object.entries(storage.local)) {
            window.localStorage.setItem(key, value);
          }
          for (const [key, value] of Object.entries(storage.session)) {
            window.sessionStorage.setItem(key, value);
          }
        } catch (_) {
          // Storage unavailable (sandboxed/opaque origin) — the seed is
          // best-effort; never fail the capture over it.
        }
      },
      { local: localStorageSeed, session: sessionStorageSeed },
    );
  }
}

// Emit a `redirect-mismatch` issue when the final iframe URL's path
// differs from the requested path. This converts the silent
// screenshot-of-/login failure (auth lost in the capture context) into
// a typed, actionable diagnostic the agent can route to.
function pushRedirectMismatchIssue(issues, requestedUrl, frame, response, config) {
  let requestedPath;
  try {
    requestedPath = new URL(requestedUrl).pathname;
  } catch (_) {
    return;
  }
  const finalUrl = (frame && frame.url && frame.url()) || requestedUrl;
  let finalPath;
  try {
    finalPath = new URL(finalUrl).pathname;
  } catch (_) {
    return;
  }
  if (requestedPath === finalPath) return;
  const cookies =
    (config && config.browserState && config.browserState.cookies) || {};
  const hasCookies = Object.keys(cookies).length > 0;
  const hint = hasCookies
    ? " — scenario carries browserState.cookies; auth likely lost in the capture context (run `codeyam-editor editor scenario-explain <slug>` to verify)"
    : "";
  pushIssue(
    issues,
    createIssue(
      "redirect-mismatch",
      `Capture URL redirected from ${requestedPath} to ${finalPath}${hint}`,
      {
        url: finalUrl,
        status: response && response.status ? response.status() : null,
      },
    ),
  );
}

// Fallback for how long `verifyProbeSeedLanded` re-reads a frame that is still
// showing committed content. Mirrors `SEED_LANDING_BUDGET` in
// `seed_landing.rs`, and is used ONLY when the editor did not send
// `config.seedLandingBudgetMs` — a capture request from a binary that predates
// the field. Degrading to today's constant is deliberate: degrading to zero
// would fail on the first read, which is exactly the bug being fixed.
const SEED_LANDING_BUDGET_MS = 10000;

// Gap between frame re-reads. Mirrors `SEED_LANDING_POLL_INTERVAL` in
// `seed_landing.rs` for the same reason the budget does — the two halves of one
// gate should not sample at visibly different rates when a report compares
// their logs.
const SEED_LANDING_RETRY_INTERVAL_MS = 250;

// The re-read budget this capture applies, in milliseconds.
//
// A non-finite, negative, or absent value falls back to the constant above; a
// zero is treated as absent for the same reason the Rust resolver does it, so a
// config typo cannot turn the gate into "fail on the first read" across a whole
// corpus.
function readSeedLandingBudgetMs(config) {
  const raw = config && config.seedLandingBudgetMs;
  return typeof raw === "number" && Number.isFinite(raw) && raw > 0
    ? raw
    : SEED_LANDING_BUDGET_MS;
}

// Landed-state verification, across every transport a seed can travel: prove
// the seed reached the frame before the capture is blessed. The core promise of
// a seeded scenario is remote control of the app — a seed that silently doesn't
// land produces a screenshot that looks like a successful capture of a
// different state entirely, which is exactly the failure this guards.
//
// Two halves, because a seed reaches the app two structurally different ways:
//   - storage — the localStorage the capture INJECTED
//     (`config.browserState.localStorage`, already carrying the seed-session
//     overlay the editor merged in) is read back from the settled page.
//   - probes — `config.seedProbes` carries strings the editor derived by
//     diffing the seeded sandbox against the production tree it was reset from
//     (see `seed_landing.rs`), so at least one must appear in the rendered
//     text. This is the half a filesystem-seeded (content-collection) stack
//     needs: it injects nothing into storage, so the storage half alone
//     declared every such capture clean no matter what actually rendered.
//
// Returns a loud `seed-not-landed` issue (which fails the capture, since `ok`
// requires zero issues) when a declared seed is missing from the frame, or
// `null` when NEITHER half had anything to verify, the seed landed, or the
// read-back itself was unavailable — never fail a capture over the verifier.
async function verifySeedLanded(frame, config) {
  const storageIssue = await verifyStorageSeedLanded(frame, config);
  if (storageIssue) return storageIssue;
  return await verifyProbeSeedLanded(frame, config);
}

// The storage half of `verifySeedLanded`, unchanged in behavior: assert every
// non-empty injected localStorage key is present on read-back. `null` when no
// storage was seeded — which no longer means "clean", only "this transport had
// nothing to verify"; the probe half below answers for the filesystem one.
async function verifyStorageSeedLanded(frame, config) {
  const expected =
    (config && config.browserState && config.browserState.localStorage) || {};
  const expectedKeys = Object.keys(expected);
  if (expectedKeys.length === 0) return null; // nothing was seeded into storage

  let readback;
  try {
    readback = await frame.evaluate((keys) => {
      try {
        const allKeys = [];
        for (let i = 0; i < window.localStorage.length; i++) {
          const k = window.localStorage.key(i);
          if (k != null) allKeys.push(k);
        }
        const present = {};
        for (const k of keys) {
          const v = window.localStorage.getItem(k);
          present[k] = v != null && v !== "";
        }
        return { present, allKeys };
      } catch (_) {
        // localStorage unavailable (sandboxed/opaque origin) — can't verify.
        return null;
      }
    }, expectedKeys);
  } catch (_) {
    return null; // evaluate failed — never fail a capture over the verifier.
  }
  if (!readback) return null; // storage unavailable — best-effort, don't fail.

  const missing = expectedKeys.filter((k) => !readback.present[k]);
  if (missing.length === 0) return null; // every seeded key landed — success.

  const actual = readback.allKeys.length ? readback.allKeys.join(", ") : "<none>";
  return createIssue(
    "seed-not-landed",
    `Seeded localStorage did not reach the capture browser: expected non-empty ` +
      `keys [${expectedKeys.join(", ")}] but [${missing.join(", ")}] are ` +
      `missing/empty after load (browser localStorage holds: [${actual}]). The ` +
      `seed did NOT land, so this screenshot shows DEFAULT/EMPTY state — fix the ` +
      `seed; do not delete the scenario. Likely causes: (1) the seed-session ` +
      `overlay was stale or empty (re-run the seed adapter to refresh it), (2) the ` +
      `adapter's stdout localStorage map failed to parse, or (3) the injection ` +
      `path is down (the seeded origin differs from the captured page's origin).`,
    { url: (frame && frame.url && frame.url()) || (config && config.url) },
  );
}

// The comparison form both sides of a probe match are reduced to: whitespace
// collapsed, then lowercased. Mirrors `normalize_for_match` in
// `seed_landing.rs` — the poll and this frame assertion must agree, or one bug
// becomes a differently-worded one.
//
// Rendering already reflows whitespace. Case-folding is the same argument one
// step further: an app that lowercases a value before putting it on the page
// has still put the value on the page.
// Two statements rather than one chained return, so line coverage can see the
// body run. As a single multi-line expression the whole function collapsed to
// one instrumented line that the reporter then recorded as never executed
// (`DA:1153,0`) while its own function counter said 105 calls — which read as
// uncovered debt for an entity its tests exercise heavily.
function normalizeForMatch(text) {
  const raw = String(text == null ? "" : text);
  return raw.replace(/\s+/g, " ").trim().toLowerCase();
}

// Does an already-normalized surface carry `value`?
//
// One line, and named anyway, because the probe half asks it of TWO surfaces
// — the reader-visible body text and the page's head metadata — for both a
// probe's seeded value and its committed counterpart. Four inline copies of
// "normalize the needle, then substring-test the haystack" are four chances
// for one of them to drift, and `normalizeForMatch` exists precisely because
// this comparison rule drifting is the bug class that keeps recurring here.
//
// The haystack is normalized by the caller, once per surface, rather than per
// probe: it is the long side, and re-normalizing it inside a `.some()` would
// redo that work for every probe.
function surfaceCarries(haystack, value) {
  return haystack.includes(normalizeForMatch(value));
}

// One entry of `config.seedProbes`, normalized to
// `{ value, committed, removed }`.
//
// A bare string is tolerated as `{ value }` so a version-skewed capture script
// paired with an older editor degrades to the two-way behavior rather than
// throwing — an unpaired probe simply can never witness the committed case.
//
// `removed` mirrors `ProbeSense` in `seed_landing.rs`: false (the default, and
// the shape of every probe the editor sent before the removing kind existed)
// means the seed INTRODUCED `value` and it must appear; true means the seed
// DELETED it and it must be gone. An unrecognized `sense` string reads as
// introduced rather than throwing — the same degrade-don't-fail rule the bare
// string above follows, and never failing a capture over the verifier.
function readSeedProbe(entry) {
  if (typeof entry === "string")
    return { value: entry, committed: null, removed: false };
  if (!entry || typeof entry.value !== "string") return null;
  return {
    value: entry.value,
    committed: typeof entry.committed === "string" ? entry.committed : null,
    removed: entry.sense === "removed",
  };
}

// Describe an unreadable probe entry precisely enough to name the contract that
// broke. `typeof` alone answers "object" for the shape that actually matters, so
// the keys carry the diagnosis: a payload of `{ text, prior }` is a renamed
// field, `{}` is an empty row, and a nested array is a serialization bug.
function describeProbeShape(entry) {
  if (entry === null) return "null";
  const kind = typeof entry;
  if (kind !== "object") return kind;
  if (Array.isArray(entry)) return `array(length ${entry.length})`;
  const keys = Object.keys(entry);
  return keys.length === 0 ? "object with no keys" : `object with keys [${keys.join(", ")}]`;
}

// The probe half of `verifySeedLanded`, classifying the frame three ways rather
// than two. Each probe carries a discriminating string the editor derived from
// the seeded sandbox, plus the committed value it replaced at the same file and
// field:
//
//   - a seeded value appears        → the seed reached the render. Clean.
//   - only a committed counterpart  → this route renders the field and is
//     appears                         showing UNSEEDED content. The real defect,
//                                     and a stronger claim than the old one.
//   - neither appears               → the route does not render these fields at
//                                     all, so their absence proves nothing. Not
//                                     an issue; the Rust half already recorded
//                                     the unverifiable advisory.
//
// The two-way reading answered the third case with the second case's loud
// failure, which blocked correct captures whose route simply had nothing to say
// about the seeded field — a collection-picker page asserted against a blog
// post body, or a preview page whose whole purpose is withholding the content.
//
// Existence, not coverage — a seed writes many strings and rendering may show
// only some, so requiring all of them would fail correct captures.
//
// "Appears" spans two surfaces, checked in that order: the reader-visible body
// text, then the page's head metadata. A title-only page renders its seeded
// title into `<h1>` and its seeded description into `<meta>` and nothing else,
// so a body-only haystack calls that seed missing while the Rust poll — which
// matches the raw response body — calls it landed. One gate cannot hold two
// definitions of the render, and the poll's is the shipped, more permissive
// one, so this side matches it rather than the other way round.
//
// The probes are scoped by the editor before they reach here: only a capture
// whose OWN merged seed wrote to the sandbox carries any, and a component
// scenario never does. So the empty short-circuit below is the whole gate this
// side needs — an unseeded or isolated-component capture simply sends none.
async function verifyProbeSeedLanded(frame, config) {
  const rawProbes = (config && config.seedProbes) || [];
  const probes = rawProbes.map(readSeedProbe).filter(Boolean);

  // An EMPTY `seedProbes` is a legitimate no-op — an unseeded or
  // isolated-component capture sends none, and there is nothing to verify. A
  // NON-EMPTY set whose every entry is unreadable is a different animal: it
  // means this script and the binary that invoked it disagree about the probe
  // contract, and silently filtering those entries turns "I cannot check the
  // seed" into "the seed is fine" — a capture that asserts nothing while
  // reporting success. Say so instead, and name the shape received so the
  // diagnosis lands on the script/binary contract rather than on the app.
  if (rawProbes.length > 0 && probes.length === 0) {
    const shapes = rawProbes.map(describeProbeShape).join("; ");
    throw new Error(
      `capture.js does not understand this scenario's seedProbes: received ${rawProbes.length} ` +
        `entry/entries, none readable as a string or { value: string } — [${shapes}]. This is a ` +
        `capture-script/binary contract break, not a scenario failure: the seed was never ` +
        `verified either way. Run \`codeyam-editor editor sync-capture-scripts\` to bring ` +
        `.codeyam/capture.js up to date with the running binary.`,
    );
  }

  if (probes.length === 0) return null; // nothing derived — nothing to verify.

  // The committed value showing is a TRANSIENT state, not a verdict: on a
  // content-collection stack the seed adapter writes the sandbox and the
  // content layer re-globs asynchronously, so the first frame read can
  // legitimately still be rendering what the seed replaced. Reading once and
  // failing turned that race into false `seed-not-landed` failures on captures
  // whose seeded string was visibly present seconds later — one scenario failed
  // while its seeded "Protected preview" appeared twice in the rendered text.
  //
  // So only THIS arm gains patience. Every other arm still returns on the first
  // read, because each is already a settled answer: a seeded value found is a
  // landing, a capped text sample is inconclusive, and neither-value-present
  // means the route does not render these fields at all. Re-reading those would
  // buy nothing and cost the budget.
  const budgetMs = readSeedLandingBudgetMs(config);
  const startedAt = Date.now();
  for (;;) {
    const verdict = await readSeedVerdict(frame, probes);
    if (verdict.kind !== "committed-showing") return null;
    const waitedMs = Date.now() - startedAt;
    if (waitedMs >= budgetMs) {
      return seedNotLandedIssue(frame, config, verdict.showing, waitedMs);
    }
    await new Promise((r) => setTimeout(r, SEED_LANDING_RETRY_INTERVAL_MS));
  }
}

// One read of the frame, classified. The READ half only: it owns the page
// access and the never-fail-over-the-verifier rule, and delegates every verdict
// to the pure classifier below.
//
// An unreadable frame is `inconclusive`, never a failure — the verifier must
// not be what fails a capture.
async function readSeedVerdict(frame, probes) {
  let state;
  try {
    state = await dumpPageState(frame, null);
  } catch (_) {
    return { kind: "inconclusive" }; // read-back failed.
  }
  if (!state) return { kind: "inconclusive" };
  return classifySeedFrameState(state, probes);
}

// Classify one already-read page state against a probe set, the same three ways
// `classify_served_body` classifies one served response — so the poll and this
// assertion cannot drift into two definitions of "landed", which is the bug
// class that keeps recurring here.
//
// Returns `{ kind: "landed" | "inconclusive" | "committed-showing", showing }`.
// Only `committed-showing` is worth re-reading for; the other two are settled.
//
// Pure and synchronous, and split from the read above for exactly the reason
// `classify_served_body` was lifted out of the Rust polling loop: every verdict
// this gate can reach becomes reachable in a test from a plain state object,
// with no fake frame and no waiting out a retry budget. The decision used to be
// expressible only through an async page read.
function classifySeedFrameState(state, probes) {
  // First surface: the text a reader actually sees in the capture.
  const visibleText = state.visibleText || [];
  const haystack = normalizeForMatch(
    visibleText.concat(state.selectorText || []).join(" "),
  );

  // Second surface: a page whose seeded value renders only into `<title>` or a
  // `<meta content>` still received the seed. The Rust poll already reads it
  // that way — it matches the raw response body, head markup included — so a
  // refusal here would leave the two halves of one gate disagreeing about what
  // counts as the render, which is the reported bug: the poll reports landed
  // and the frame assertion reports the seed missing, for one served page.
  //
  // Deliberately NOT folded into `haystack` above: the two are separate
  // questions (did the reader see it / did the render receive it), and the cap
  // rule below applies to the body sample only.
  const headHaystack = normalizeForMatch((state.headMetadata || []).join(" "));
  const carries = (value) =>
    surfaceCarries(haystack, value) || surfaceCarries(headHaystack, value);

  const introduced = probes.filter((probe) => !probe.removed);
  const removed = probes.filter((probe) => probe.removed);

  if (introduced.some((probe) => carries(probe.value))) {
    return { kind: "landed" }; // a seeded value reached the render.
  }

  // A removing probe still on the page is the defect, and a stronger
  // observation than the committed sweep below: the value is one the seed
  // explicitly deleted, so the route rendering it cannot be explained away by
  // the route simply not showing the field. Mirrors the same-ordered arm in
  // `classify_served_body`.
  const stillRemoved = removed.find((probe) => carries(probe.value));
  if (stillRemoved) {
    return {
      kind: "committed-showing",
      showing: { value: stillRemoved.value, committed: stillRemoved.value },
    };
  }

  // `dumpPageState` samples a bounded number of text nodes. When it came back
  // at the cap, "not found" cannot be distinguished from "past the sample", so
  // the honest answer is inconclusive rather than a failure — same rule the
  // storage half follows for unavailable storage. It bounds the BODY sample
  // only; the metadata read above is complete, so a metadata match is
  // conclusive regardless of where the text walk stopped.
  //
  // Below the two match arms above deliberately: a match is conclusive however
  // the walk ended, and only a MISS needs the sample to have been complete.
  if (visibleText.length >= PAGE_STATE_TEXT_NODE_CAP) {
    return { kind: "inconclusive" };
  }

  // Both surfaces again, and for the same reason: a route emitting the
  // COMMITTED value into its `<meta description>` demonstrably renders that
  // field and demonstrably is not rendering the seed. Widening where a seed
  // counts as landed without widening where its committed counterpart counts
  // as showing would turn the real defect into a silent pass.
  const showing = probes.find(
    (probe) => probe.committed && carries(probe.committed),
  );
  if (showing) return { kind: "committed-showing", showing };

  // Every removing probe is gone, which is exactly what the seed set out to
  // achieve — and the only landing a purely-deleting seed can demonstrate.
  // Last, because absence is the weakest of the three claims: it is also what
  // an unrelated route looks like, so it must not pre-empt a positive landing
  // or a still-showing observation.
  if (removed.length > 0) return { kind: "landed" };

  // Neither the seed nor what it replaced is on this page: the route does not
  // render these fields, and demanding one is asserting a fact about a page
  // that has nothing to say.
  return { kind: "inconclusive" };
}

// The loud `seed-not-landed` issue, built once the re-read budget has elapsed
// with the render still showing what the seed replaced.
//
// `waitedMs` is named in the message because a reader who sees "the seed did
// not land" needs to know the gate was patient before concluding it — and,
// when a project has raised `seedLandingBudgetMs`, that the raised budget is
// the one that actually elapsed.
function seedNotLandedIssue(frame, config, showing, waitedMs) {
  return createIssue(
    "seed-not-landed",
    `The captured frame still showed "${showing.committed}" where this scenario's own seed ` +
      `wrote "${showing.value}" after ${Math.round(waitedMs / 1000)}s of re-reading — the ` +
      `served app is rendering COMMITTED content, not the seed. This route demonstrably ` +
      `renders that field, so its committed value appearing is direct evidence the seed did ` +
      `not reach the frame — fix the seed; do not delete the scenario. Check, in order: ` +
      `(1) the seed's tables/files target the collection this route actually renders, ` +
      `(2) the app cached a content index built before the seed landed, (3) the seed ` +
      `adapter wrote somewhere the served app does not read, or (4) the dev server was not ` +
      `launched by the editor, so it resolves committed source instead of ` +
      `CODEYAM_CONTENT_ROOT/CODEYAM_DATA_ROOT (those roots travel through the spawned ` +
      `process's environment — there are no .codeyam/tmp/*-root sidecar files to look for, ` +
      `and their absence is not the fault). If this content layer is simply slow to ` +
      `rebuild, raise "seedLandingBudgetMs" in .codeyam/editor.json.`,
    { url: (frame && frame.url && frame.url()) || (config && config.url) },
  );
}

// How long a flow waits for one browser download to finish before cancelling
// it. A download is evidence, never a reason to stall the run: an export that
// does not finish inside this bound is cancelled and recorded as such, so the
// frames around it still land.
const FLOW_DOWNLOAD_BOUND_MS = 5000;

// A download's suggested name, reduced to one safe path segment. The name comes
// from the page, so it must never be allowed to climb out of the run directory.
function safeDownloadName(suggested) {
  const base = path.basename(String(suggested || "download"));
  const cleaned = base.replace(/[^A-Za-z0-9._-]+/g, "_").replace(/^\.+/, "");
  return cleaned || "download";
}

// Save one browser download triggered by flow step `step` into `dir`, bounded
// by `boundMs`. Resolves to the evidence row the manifest records — never
// rejects, because a download that fails is a finding about the app, not a
// reason to veto the frames the flow already captured.
async function saveFlowDownload(download, step, dir, boundMs = FLOW_DOWNLOAD_BOUND_MS) {
  const suggestedFilename = download.suggestedFilename();
  const target = path.join(
    dir,
    `step-${String(step).padStart(2, "0")}-${safeDownloadName(suggestedFilename)}`,
  );
  const started = Date.now();
  let timer;
  const saving = (async () => {
    fs.mkdirSync(dir, { recursive: true });
    await download.saveAs(target);
    return "saved";
  })();
  const bounded = new Promise((resolve) => {
    timer = setTimeout(() => resolve("timeout"), boundMs);
  });
  let outcome;
  let reason = null;
  try {
    outcome = await Promise.race([saving, bounded]);
  } catch (error) {
    outcome = "failed";
    reason = error.message || String(error);
  } finally {
    clearTimeout(timer);
  }
  let row;
  if (outcome === "saved") {
    let bytes = null;
    try {
      bytes = fs.statSync(target).size;
    } catch (_) {
      /* saved but unreadable — record the save without a size */
    }
    row = { step, suggestedFilename, bytes, path: target, status: "saved" };
  } else {
    // The losing `saveAs` is still pending; swallow its eventual rejection.
    saving.catch(() => {});
    await download.cancel().catch(() => {});
    row = {
      step,
      suggestedFilename,
      bytes: null,
      path: null,
      status: outcome === "timeout" ? "cancelled" : "failed",
      reason: outcome === "timeout" ? `did not finish within ${boundMs}ms` : reason,
    };
  }
  logCaptureTiming("flow-download", { ...row, elapsedMs: Date.now() - started });
  return row;
}

// Record every browser download a flow triggers, attributed to the step in
// progress when it starts. `setStep(n)` is called as each step begins;
// `drain()` stops listening and resolves to the evidence rows, each save
// already bounded by `saveFlowDownload`. Registered before the first step so an
// export fired by step 1 is not missed. A page that cannot emit events (a test
// mock) records nothing rather than throwing.
function attachFlowDownloadRecorder(page, dir, save = saveFlowDownload) {
  let currentStep = 0;
  const pending = [];
  const onDownload = (download) => {
    pending.push(save(download, currentStep, dir));
  };
  const listening = typeof page.on === "function";
  if (listening) page.on("download", onDownload);
  return {
    setStep(n) {
      currentStep = n;
    },
    async drain() {
      if (listening && typeof page.off === "function") page.off("download", onDownload);
      return Promise.all(pending);
    },
  };
}

// Where a flow's step-triggered downloads are saved: the caller's run
// directory when the config names one, else a `downloads/` folder beside the
// final frame, so the evidence never lands somewhere a reviewer would not look.
function resolveFlowDownloadDir(config) {
  if (typeof config.downloadDir === "string" && config.downloadDir) {
    return config.downloadDir;
  }
  return path.join(
    path.dirname(config.outputPath || ".codeyam/preview-capture.png"),
    "downloads",
  );
}

// The transient record of which stylesheet rules matched the frame at
// `outputPath`. The editor folds it into the `.png.hash` sidecar so an edit to
// a rule that styled nothing in this frame leaves the screenshot fresh.
function cssRuleMatchesPath(outputPath) {
  return `${outputPath}.css-matches.json`;
}

// Walk the settled DOM and write the record for the frame just captured.
// Stack assumption: per-rule CSS tracking needs a DOM at capture; a failed walk
// writes nothing, and no record means whole-file stylesheet digests — so every
// failure here is swallowed rather than failing the capture.
async function recordCssRuleMatches(frame, outputPath) {
  try {
    const matches = await frame.evaluate(
      `(${collectCssRuleMatches.toString()})(${stripStateSelector.toString()})`,
    );
    fs.writeFileSync(cssRuleMatchesPath(outputPath), JSON.stringify(matches));
  } catch (_) {
    // No record is the safe outcome.
  }
}

// Close the capture browser, but never wait on it forever: a browser wedged in
// teardown (a download mid-flight, a crashed renderer) used to hold the whole
// capture past its budget with every frame already on disk. Past `boundMs` the
// browser process is killed outright.
async function closeBrowserBounded(browser, boundMs = 5000) {
  const started = Date.now();
  let timer;
  const bounded = new Promise((resolve) => {
    timer = setTimeout(() => resolve("timed-out"), boundMs);
  });
  const outcome = await Promise.race([
    Promise.resolve()
      .then(() => browser.close())
      .then(
      () => "closed",
      () => "close-failed",
    ),
    bounded,
  ]);
  clearTimeout(timer);
  if (outcome !== "closed") {
    try {
      const proc = typeof browser.process === "function" ? browser.process() : null;
      if (proc) proc.kill("SIGKILL");
    } catch (_) {
      /* already gone */
    }
  }
  logCaptureTiming("browser-close", { outcome, elapsedMs: Date.now() - started });
  return outcome;
}

// A flow's `navigate` step: load `stepPath` (resolved relative to the flow's
// initial url) with the same loader strategy as the initial load, re-settle,
// and re-wait for hydration. Returns the new content frame and its hydration
// verdict, which later steps target and classify against.
async function navigateFlowStep(page, stepPath, ctx) {
  const { url, navigation, preflight, iframeBackground, harnessOrigin } = ctx;
  const target = new URL(stepPath, url).href;
  const loadResult =
    navigation === "topLevel"
      ? await loadScenarioTopLevel(page, target, { preflight })
      : await loadScenarioInIframe(page, target, {
          background: iframeBackground,
          preflight,
          harnessOrigin,
        });
  const frame = loadResult.frame;
  await waitForStablePage(page, frame, ctx.settleMs, ctx.loadingMarkers);
  await assertIsolatedComponentResolved(frame);
  // A navigate loads a fresh route that must re-hydrate before the next
  // fill/click, or the interaction lands on inert SSR markup (the same
  // bug the top-level wait fixes, one route deeper). Bounded and
  // stack-gated exactly like the top-level wait.
  const navHydration = await waitForHydration(frame, {
    // `target` is only where we aimed; the frame's own URL is where we
    // landed, so a redirect during the step is followed. Falls back to
    // `target` when a detached frame cannot answer.
    url: safeFrameUrl(frame) || target,
    timeoutMs: ctx.hydrationTimeoutMs,
    probeCounterpart: ctx.probeCounterpart,
  });
  // The mount that breaks a top-level load breaks it here too, and
  // before this a route that died one navigation deep got no
  // attribution at all. Report it so the editor can escalate the
  // preview off the subpath for the rest of the session.
  //
  // The returned issue is deliberately NOT pushed: this wait exists to
  // gate the next interaction, and adding an issue here would give a
  // flow that passes today a new way to fail. Computing a verdict and
  // not raising it reads as a bug otherwise — it is the point.
  await escalateSubpathHydration(navHydration);
  return { frame, hydrated: navHydration.hydrated };
}

// Drive an ordered list of flow steps against ONE already-loaded browser
// session so a scripted multi-step demo (`editor preview-flow`) is captured as
// the real round-trip — click state and client transients persist across
// steps, which N independent fresh-load captures could never reproduce. Each
// step is one of:
//   - navigate: re-load a route (resolved relative to the initial url) using
//     the same loader strategy as the initial load, then re-settle. Returns
//     the new content frame so subsequent steps target the navigated page.
//   - click / fill / press / hover / drag / wheel / key / type: a
//     `performInteraction` against the current frame, then re-settle (on
//     pixels too, for a canvas verb).
//   - waitFor: hold until a visible-text / selector predicate (bounded).
//   - capture: write a numbered filmstrip frame to the step's `outputPath`.
// A failing step THROWS with its 1-based index and action, so the outer catch
// in `runScenarioCheck` reports exactly which step broke (and, for waitFor,
// the predicate that never appeared) instead of a silent blank capture.
// Returns the frame the flow ended on, so the caller's final screenshot and
// result URL reflect the last navigated route.
async function runFlowSteps(page, initialFrame, steps, ctx) {
  const {
    loadingMarkers,
    hydrationTimeoutMs = 10000,
    settleMs,
    stepEffects,
    downloads,
    downloadDir,
  } = ctx;
  // Save every browser download a step triggers as evidence beside the frames.
  const downloadRecorder =
    Array.isArray(downloads) && typeof downloadDir === "string"
      ? attachFlowDownloadRecorder(page, downloadDir)
      : null;
  // The hydration verdict the effect classifier needs. Starts as the initial
  // load's and is replaced by each `navigate` step's own wait, so a step on a
  // route that never hydrated reports `unhydrated` rather than `none`.
  let hydrated = ctx.hydrated === undefined ? null : ctx.hydrated;
  // Honor a caller-supplied `settleMs` for the in-flow stability windows,
  // falling back to today's hardcoded defaults (5s for interaction steps, 10s
  // for a navigate). This stops the field from being silently dropped — the
  // exact trap that made a reporter's `settleMs: 8000` a no-op.
  const navigateSettleMs =
    typeof settleMs === "number" && settleMs > 0 ? settleMs : 10000;
  const interactionSettleMs =
    typeof settleMs === "number" && settleMs > 0 ? settleMs : 5000;
  let frame = initialFrame;
  // Read once, on the first pointer step that reports geometry: the ratio is a
  // property of the capture browser, not of any one step.
  let devicePixelRatio;

  for (let i = 0; i < steps.length; i++) {
    const step = steps[i] || {};
    const n = i + 1;
    if (downloadRecorder) downloadRecorder.setStep(n);
    // Started/done pairs per step: when the editor's budget kills a stalled
    // run, the last `started` without a `done` names the step that stalled.
    const stepStarted = Date.now();
    logCaptureTiming("flow-step", { step: n, action: step.action, outcome: "started" });
    try {
      switch (step.action) {
        case "navigate":
          ({ frame, hydrated } = await navigateFlowStep(page, step.path, {
            ...ctx,
            settleMs: navigateSettleMs,
            hydrationTimeoutMs,
          }));
          break;
        case "click":
        case "fill":
        case "press":
        case "hover":
        case "drag":
        case "wheel":
        case "key":
        case "type": {
          // Judge each step the way `preview-interact` judges its one
          // interaction: DOM fingerprint on either side, plus a pixel snapshot
          // clipped to the target when it paints into a canvas. Without this a
          // flow step aimed at empty space (wrong coordinates, an unfocused
          // canvas) was invisible until someone read every filmstrip frame.
          const { clip: pixelClip, targetIsCanvas } = await resolvePixelClip(frame, step);
          const canvasVerb = isCanvasInteraction(step) || targetIsCanvas;
          const beforeFingerprint = await getDOMFingerprint(frame);
          const beforePixels = canvasVerb ? await pixelSnapshot(page, pixelClip) : null;
          // Read BEFORE dispatch: keys go to whatever holds focus when they are
          // sent, and a correct Enter that submits a field blurs it, so the
          // after-state would misreport it as `canvas`.
          const keyTarget =
            Array.isArray(stepEffects) && ["key", "type"].includes(step.action)
              ? await readKeyTarget(frame)
              : null;
          const geometry = await performInteraction(frame, step);
          if (geometry && devicePixelRatio === undefined) {
            devicePixelRatio = await devicePixelRatioOf(frame);
          }
          await waitForStablePage(page, frame, interactionSettleMs, loadingMarkers);
          // A canvas verb's effect is painted, and the DOM settle above reads
          // an unchanged `innerHTML` as settled at once — wait on pixels too.
          if (canvasVerb) {
            await waitForPixelStable(page, { clip: pixelClip, timeoutMs: interactionSettleMs });
          }
          if (Array.isArray(stepEffects)) {
            const afterFingerprint = await getDOMFingerprint(frame);
            const pixelsChanged =
              canvasVerb && !samePixels(beforePixels, await pixelSnapshot(page, pixelClip));
            stepEffects.push(
              buildStepEffect(n, step.action, {
                beforeFingerprint,
                afterFingerprint,
                hydrated,
                pixelsChanged,
                geometry,
                devicePixelRatio,
                keyTarget,
              }),
            );
          }
          break;
        }
        case "waitFor":
          if (step.canvas === true) {
            await waitForCanvasSettle(page, frame, step);
          } else {
            await waitForPredicate(frame, step);
          }
          break;
        case "capture":
          if (step.outputPath) {
            fs.mkdirSync(path.dirname(step.outputPath), { recursive: true });
            await page.screenshot({ path: step.outputPath, fullPage: false });
          }
          break;
        default:
          throw new Error(
            `unknown step action "${step.action}" (expected navigate | click | fill | press | hover | drag | wheel | key | type | waitFor | capture)`,
          );
      }
    } catch (error) {
      logCaptureTiming("flow-step", {
        step: n,
        action: step.action,
        outcome: "failed",
        elapsedMs: Date.now() - stepStarted,
      });
      throw new Error(
        `flow step ${n} (${step.action}) failed: ${error.message || String(error)}`,
      );
    }
    logCaptureTiming("flow-step", {
      step: n,
      action: step.action,
      outcome: "done",
      elapsedMs: Date.now() - stepStarted,
    });
  }

  if (downloadRecorder) {
    downloads.push(...(await downloadRecorder.drain()));
  }

  return frame;
}

// One capture, retried once on a dev server's live reload (`retryOnLiveReload`),
// and unarmed when attribution cost it ready (`runArmedWithDeadline`).
async function runScenarioCheck(config, options = {}) {
  const attempt = (cfg, extra) =>
    retryOnLiveReload(() => runScenarioCheckOnce(cfg, { ...options, ...extra }), {
      onRetry: (firstError) => logCaptureTiming("live-reload-retry", { firstError }),
    });
  return runArmedWithDeadline(attempt, config, {
    graceMs: options.armedGraceMs,
    readyTimeoutMs: resolveCaptureReadiness(config).timeoutMs,
  });
}

// Ready a fresh capture context before its first navigation: authenticate it
// to the harness origin, apply the scenario's browser state, and install the
// init script. THROWS on a capture-auth version skew rather than heading into a
// guaranteed 401.
//
// `context` is a fresh Playwright context, or — for a warm capture — the
// `pageScopedCaptureTarget` that puts everything but cookies on the page.
async function prepareCaptureContext(context, config, resolvedHarnessOrigin) {
  // Authenticate the capture context to the editor's token-gated control-API
  // BEFORE any navigation. On a non-loopback bind the harness route requires the
  // session token; the browser UI carries it as a cookie automatically but the
  // headless capturer does not, so inject it from the on-box token file. Scoped
  // to the SAME resolved harness origin the capture navigates to: when no harness
  // origin resolves (missing server-state, or a test that passes
  // `harnessOrigin: null`) there is nothing to authenticate to, so no cookie is
  // added. The `addCookies` guard keeps a mock context that doesn't implement it
  // from throwing (a real Playwright context always has it).
  const sessionCookies = buildSessionTokenCookies({
    harnessOrigin: resolvedHarnessOrigin,
  });
  // Capability-skew guard. When the capture WILL use the token-gated harness
  // route (a harness origin resolved) AND an on-box session token exists, but no
  // `cy_session` cookie was produced, the token injection is broken — the
  // generated `.codeyam/capture.js` is stale relative to the harness route it
  // must authenticate to. Proceeding would hit a guaranteed 401 and strand every
  // component capture on a `#scenario-frame` timeout. Fail loudly at the source
  // instead, naming the version skew and its fix — closing the gap between the
  // harness route (present) and the capture-side auth (absent).
  if (
    captureAuthSkewDetected({
      harnessOrigin: resolvedHarnessOrigin,
      cookieCount: sessionCookies.length,
      tokenExists: onBoxSessionTokenExists(),
    })
  ) {
    throw new Error(
      `The capture harness origin ${resolvedHarnessOrigin} is token-gated and an ` +
        `on-box \`.codeyam/session-token\` exists, but the capture produced no ` +
        `\`cy_session\` cookie — the generated \`.codeyam/capture.js\` is stale ` +
        `relative to the harness route (its session-token injection is missing or ` +
        `broken). Regenerate the capture script / refresh the editor binary on this VM.`,
    );
  }
  if (sessionCookies.length > 0 && typeof context.addCookies === "function") {
    await context.addCookies(sessionCookies);
  }

  // Apply the scenario's merged `browserState` (cookies + request
  // headers) to the capture context BEFORE the first navigation.
  // Belt-and-suspenders with the proxy's `Set-Cookie` injection: the
  // proxy handles upstream-bound forwards, this branch handles the
  // capture context's own request headers so an auth-gated route does
  // not redirect to `/login` when the proxy is bypassed.
  await applyBrowserState(context, config);

  // Context-level init script runs in ALL frames (including cross-origin iframes).
  // Keep the real WebSocket for scenarios that script a `/ws/terminal`
  // transcript / WS stream so the scripted agent state reaches the capture;
  // every other capture gets the reconnect-silencing stub.
  await context.addInitScript(getInitScript(scenarioScriptsLiveSocket(config)));
  // Times the page's wasm compiles for the per-capture phase breakdown.
  await context.addInitScript(wasmCompileTimingInit);
  // Time starts from one fixed instant, before any page script runs, so the
  // frame is shot at a defined moment (see scenario-capture-clock.js).
  await installCaptureClock(context, resolveCaptureClock(config));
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

// Write the capture's screenshot to `outputPath` with the records that
// describe it (the CSS rule matches, and the rendered widget sources when the
// app signalled ready), then run the canvas blank check on the pixels it took.
// Returns the `hasContent` verdict, which that check can withdraw.
async function writeCaptureScreenshot(
  page,
  frame,
  {
    config,
    outputPath,
    url,
    timings,
    settleStartedAt,
    ready,
    hasContent,
    contentState,
    allowMinimalRender,
    issues,
    warnings,
    attribution = null,
  },
) {
  fs.mkdirSync(path.dirname(outputPath), { recursive: true });
  // A record left by an earlier capture describes an earlier frame, so it
  // goes before this shot; the one written after always describes THIS one.
  fs.rmSync(cssRuleMatchesPath(outputPath), { force: true });
  fs.rmSync(nondeterministicRecordPath(outputPath), { force: true });
  const screenshotStartedAt = Date.now();
  timings.settleMs = screenshotStartedAt - settleStartedAt;
  // Stop time on its grid instant, then shoot. A shot that still moves with
  // the clock stopped is noise: the committed frame stays, and the record
  // beside it tells the editor not to count it as a visual change.
  const frozenFrames = await freezeCaptureClock(page);
  timings.clockFreezeMs = Date.now() - screenshotStartedAt;
  const chosen = await chooseCapturedFrame({
    shoot: () => page.screenshot({ fullPage: false }),
    committed: readCommittedFrame(outputPath),
    decode: decodeScreenshotPng,
  });
  const shot = chosen.bytes;
  const clockWarning = commitChosenFrame(outputPath, chosen);
  if (clockWarning) warnings.push(clockWarning);
  if (frozenFrames > 0) await resumeCaptureClock(page);
  timings.screenshotMs = Date.now() - screenshotStartedAt;
  await recordCssRuleMatches(frame, outputPath);
  // Ask the app which widget sources it drew in THIS frame, and record the
  // answer beside the screenshot it describes. Only when the app signalled
  // ready — a frame that never finished painting reports nothing useful.
  // Attribution, when armed, stops watching here: what ran up to this shot is
  // what drew it.
  if (ready) {
    let attributed = null;
    if (attribution) {
      const outcome = await attribution.finish();
      if (outcome.warning) warnings.push(outcome.warning);
      attributed = outcome.record || null;
    }
    const renderedWarning = await recordRenderedSources(
      frame,
      resolveRenderedSourcesSignal(config),
      outputPath,
      { attributed },
    );
    if (renderedWarning) warnings.push(renderedWarning);
  }
  // A canvas-dominated page passed the DOM blank gate on its canvas's
  // bounding box alone, so check the pixels it actually painted. A frame
  // that is one flat color is an unpainted (or cleared-to-black) canvas.
  // DOM-rendered pages skip this entirely, and `allowMinimalRender` is the
  // deliberate opt-out for a scenario whose intended frame is empty.
  // A canvas inside a DOM page passed on the page's text, so each sizeable
  // canvas's own region is checked next; the frame is decoded once for both.
  if (hasContent) {
    const decodeOnce = memoizedDecode(shot);
    const issueUrl = page.url() || url;
    const canvasIssue = canvasBlankIssue(shot, contentState, {
      allowMinimalRender,
      url: issueUrl,
      decode: decodeOnce,
    });
    if (canvasIssue) {
      pushIssue(issues, canvasIssue);
      return false;
    }
    const regionIssues = canvasRegionBlankIssues(shot, contentState, {
      allowMinimalRender,
      url: issueUrl,
      decode: decodeOnce,
      offset: await captureFrameOffset(page, frame),
      screenshotCssWidth: screenshotCssWidth(page),
      pageErrors: pageErrorMessages(issues),
    });
    if (regionIssues.length > 0) {
      for (const issue of regionIssues) pushIssue(issues, issue);
      return false;
    }
  }
  return hasContent;
}

// `preflight` is injectable (defaulting to the real app-port reachability
// check) so unit tests that mock the browser can stay network-free.
// `harnessOrigin` is likewise injectable: it defaults to resolving the editor's
// harness origin from `.codeyam/server-state.json`, but a test passes an
// explicit value (e.g. `null` to force the legacy `setContent` harness) so the
// iframe-load path never silently depends on a server-state file in cwd.
// Resolved ONCE here and threaded into every iframe load below.
//
// `browser`, when given, is a browser the caller keeps alive across captures
// (worker mode, see `runCaptureWorker`). This capture then opens its own
// context in it and closes only that context, so cookies, storage and
// permissions stay per-scenario while the browser process is reused. Its HTTP
// and compiled-code caches are NOT: each new context starts with empty ones.
//
// `warmContext`, when given AND the server marked this capture
// `contextReuse: "persistent"`, is the worker's warm persistent context (see
// `createWarmContext` in scenario-launch.js), which keeps those caches. The capture then
// opens a page in it, puts its per-capture setup on that page, and closes only
// the page.
async function runScenarioCheckOnce(
  config,
  {
    preflight = assertAppPortReachable,
    harnessOrigin,
    browser: sharedBrowser,
    warmContext = null,
    armedDeadline = null,
    attributionSeams = {},
  } = {},
) {
  const { url, outputPath, height, httpMocks = {} } = config;
  const captureStartedAt = Date.now();
  // The harness host mirrors the capture target's host so the framed load stays
  // SAME-SITE — see `resolveHarnessOrigin`. A cross-site frame withholds the
  // SameSite=Lax `cy_session` cookie and every token-gated route 401s.
  const resolvedHarnessOrigin =
    harnessOrigin !== undefined
      ? harnessOrigin
      : resolveHarnessOrigin({ targetUrl: url });
  // Per-scenario capture-check allowances (see `CaptureAllowances` /
  // `ScenarioDefinition` on the Rust side). Default false so the guards keep
  // their strict behavior for every scenario that does not opt in.
  const allowMinimalRender = !!(config && config.allowMinimalRender);
  const expectedConsoleErrors = !!(config && config.expectedConsoleErrors);
  let interactionEffect = null;
  let interactionRetried = false;
  // `dom` | `pixels` | null — which signal proved `interactionEffect`.
  let interactionSignal = null;
  // One `{step, action, effect, effectSignal}` per driven step of a flow — the
  // per-step counterpart of `interactionEffect`, which a flow never sets.
  const flowStepEffects = [];
  // One `{step, suggestedFilename, bytes, path, status}` per browser download a
  // flow step triggered — evidence, not frames.
  const flowDownloads = [];
  const flowDownloadDir = resolveFlowDownloadDir(config);
  // Non-fatal warnings raised while resolving interaction/flow targets — e.g. a
  // substring text match that hit more than one element. Surfaced on the result
  // so the agent sees the ambiguity instead of a silently-wrong first-match.
  const interactionWarnings = [];
  const issues = [];
  // Actionable set for self-healing: same-origin routes that returned 4xx with
  // no scenario mock. A hermetic-proxy/upstream 404 is a *successful* HTTP
  // response with status 404 (not a Playwright `requestfailed`), so the only
  // place with method + path + status together is the `page.on("response")`
  // collector `attachCaptureCollectors` wires. De-duped by `"<METHOD> <path>"`;
  // surfaced through `buildResult` so the Rust failure message can name each
  // unmocked route and `stub-unmocked-routes` can add stub mocks for them.
  const unmockedRoutes = [];
  // Origin of the captured page, used to classify failed requests: only a
  // failure on the page's OWN origin should fail the capture (see
  // `isCaptureFatalRequestFailure`). Derived from `config.url` exactly as
  // `applyBrowserState` does; a malformed URL leaves it null, which keeps every
  // request failure fatal (today's behavior).
  let appOrigin = null;
  try {
    appOrigin = new URL(url).origin;
  } catch (_) {
    /* malformed capture URL — the guard no-ops and failures stay fatal */
  }
  const warm = config.contextReuse === "persistent" && warmContext ? warmContext : null;
  const browser = warm
    ? null
    : sharedBrowser ||
      (await launchChromiumWithSelfHeal({ deviceScaleFactor: config.deviceScaleFactor }));
  // Per-phase wall-clock, reported on the result so a run can say where its
  // capture time went instead of leaving it to be estimated.
  const timings = { browserStartMs: Date.now() - captureStartedAt };
  const contextStartedAt = Date.now();
  const { context, page, launchMs: warmLaunchMs } = await openCaptureContext({
    warm,
    browser,
    contextOptions: buildCaptureContextOptions(config, appOrigin),
    prepare: (target) => prepareCaptureContext(target, config, resolvedHarnessOrigin),
  });
  // A warm context's (re)launch is a browser start, not context setup.
  timings.browserStartMs += warmLaunchMs;
  timings.contextMs = Date.now() - contextStartedAt - warmLaunchMs;
  timings.contextReuse = warm ? "persistent" : "fresh";
  // Rendered-source attribution, when the stack opts in, watches from before
  // the first navigation so the app's startup code is seen too. It never fails
  // the capture: an unknown strategy or one that cannot start is a warning.
  const attributionChoice = resolveRenderedSourcesAttribution(config);
  if (attributionChoice.warning) interactionWarnings.push(attributionChoice.warning);
  const attribution = await armRenderedSourcesAttribution(
    context,
    page,
    attributionChoice.strategy,
    { warnings: interactionWarnings, hubs: resolveRenderHubFiles(config), armedDeadline, ...attributionSeams },
  );
  // Attach the network tracker BEFORE navigation so every request (the document
  // and every client-side data fetch) is counted. Used after DOM stability to
  // wait out an in-flight fetch that would otherwise be screenshotted as a
  // loading skeleton.
  const networkTracker = createNetworkTracker(page);
  // The observer tallies which declared mocks actually fulfilled and inventories
  // every request the page made, grouped by origin. `appOrigin` lets it split
  // same-origin from cross-origin — a third-party host the scenario has no
  // opinion about becomes visible rather than inferred.
  // The harness page on the editor's control port is the capture's own
  // infrastructure, not app traffic, so it is excluded from the inventory.
  const mockObserver = await attachHttpMocks(page, httpMocks, {
    appOrigin,
    internalOrigins: [resolvedHarnessOrigin],
  });
  attachCaptureCollectors(page, {
    issues,
    unmockedRoutes,
    httpMocks,
    appOrigin,
    expectedConsoleErrors,
  });

  let loaded = false;
  // Set when the top-level document turned out to be the proxy's
  // dev-server-down placeholder. Gates the screenshot write below: the frame is
  // the wrong pixels by definition, and overwriting a previously-correct PNG
  // with codeyam's placeholder card is the failure that made this guard
  // necessary — the stale image outlived the failed run and was believed.
  let devServerPlaceholder = false;

  try {
    // Application/route captures navigate at the top level so the
    // first-party session cookie is sent (auth-gated routes render the
    // authenticated page instead of /login); component captures keep the
    // iframe harness for its background/sizing control. The backend signals
    // the choice via `config.navigation` ("topLevel"); absent (the default)
    // means the iframe harness, so existing callers are unchanged.
    const loadResult =
      config.navigation === "topLevel"
        ? await loadScenarioTopLevel(page, url, { preflight })
        : await loadScenarioInIframe(page, url, {
            background: config.iframeBackground,
            preflight,
            harnessOrigin: resolvedHarnessOrigin,
          });
    // `frame` is `let` so a `navigate` flow step (below) can re-point it at the
    // freshly-loaded route's content frame; `response` is the initial load only.
    let frame = loadResult.frame;
    const response = loadResult.response;
    loaded = true;

    const navigation = navigationStatusIssue(response, config, url);
    devServerPlaceholder = navigation.devServerPlaceholder;
    if (navigation.issue) {
      pushIssue(issues, navigation.issue);
    }

    pushRedirectMismatchIssue(issues, url, frame, response, config);

    // Project loading markers come from config when a caller injects them
    // (unit tests), otherwise from stack.json — so a stable-but-loading app
    // screen is not mistaken for settled content and captured mid-hydration.
    const loadingMarkers = Array.isArray(config.loadingMarkers)
      ? config.loadingMarkers
      : readStackLoadingMarkers();
    const { stableTimeoutMs, hydrationTimeoutMs, captureAtMs } =
      resolveSettleBudgets(config);
    const settleStartedAt = Date.now();
    timings.navigateMs =
      settleStartedAt - captureStartedAt - timings.browserStartMs - timings.contextMs;
    // App-declared readiness. DOM stability cannot see a canvas paint, so an
    // app that renders into one says when its first frame is down. Declared in
    // stack.json (`capture.readySignal`), or injected via config by tests. A
    // signal that never arrives FAILS the capture — falling through to a
    // screenshot would record exactly the unpainted frame this exists to stop.
    //
    // Awaited BEFORE the stability heuristics: once the app has said its first
    // frame is drawn, they stop being the gate. Stability drops to a single
    // confirming sample (`confirmOnly`), and the network-quiet wait and the
    // reveal settle below are skipped. Those waits cost about 2.5 s on every
    // capture, and on a canvas app they measure nothing the signal did not
    // already answer. An app without a signal keeps every wait.
    const readiness = resolveCaptureReadiness(config);
    const readyOutcome = await waitForReadySignal(
      frame,
      readiness.signal,
      readiness.timeoutMs,
    );
    if (armedDeadline) armedDeadline.passed();
    // A sub-phase of settle: how long the app took to say its first frame is
    // down, which on a wasm app is where the module's compile shows up.
    timings.readyMs = Date.now() - settleStartedAt;
    Object.assign(timings, await readWasmLoadTimings(frame));
    if (!readyOutcome.ready) {
      pushIssue(issues, readySignalTimeoutIssue(readiness, page.url() || url));
    }
    const readyFastPath = readyOutcome.awaited && readyOutcome.ready;
    const stableOutcome = await waitForStablePage(
      page,
      frame,
      stableTimeoutMs,
      loadingMarkers,
      { confirmOnly: readyFastPath },
    );
    // The isolation harness's "No such component" placeholder settles like any
    // page, so it is refused here, before any interaction can be blamed for it
    // and before the screenshot. The throw lands in the catch below, which
    // writes no PNG, so the scenario's committed screenshot is left as it was.
    await assertIsolatedComponentResolved(frame);
    // Checked before the screenshot below; a declared interaction may navigate
    // on purpose, so it is only acted on for a static capture.
    const reloadWatch = watchNavigationAfterReady(page, frame);
    // Held here — after stability, before the content/hydration assertions and
    // the screenshot — so every downstream check sees the same frame the
    // scenario asked for rather than an earlier one.
    if (captureAtMs !== null) {
      const remainingMs = captureAtMs - (Date.now() - settleStartedAt);
      if (remainingMs > 0) {
        await page.waitForTimeout(remainingMs);
      }
    }

    // DOM-stable does not mean done: a client-side data fetch can still be in
    // flight (the loading skeleton cleared but its replacement content hasn't
    // landed). Wait for the network to go quiet — bounded, so a streaming /
    // long-poll endpoint that never idles caps out and captures anyway rather
    // than hanging.
    const networkOutcome = readyFastPath
      ? { quiet: true, elapsedMs: 0, skipped: true }
      : await waitForNetworkQuiet(networkTracker);

    // If the page never settled (a loading marker outlasted the wait) or the
    // network never went quiet, the screenshot likely caught a client-fetched
    // page mid-load. Compute the non-blocking advisory now, while both settle
    // signals are in hand, and surface it on the capture-state report below.
    const settleAdvisory = buildSettleAdvisory(stableOutcome, networkOutcome);

    await pushUnhandledRejectionIssues(page, frame, url, issues);
    await revealScrollGatedContent(page, frame, { readyFastPath, height });

    const rendered = await collectRenderedContent(page, frame, {
      issues,
      url,
      allowMinimalRender,
    });
    const { contentState } = rendered;
    let { hasContent } = rendered;

    const errorStateIssue = await scenarioErrorMarkerIssue(page, frame, url);
    if (errorStateIssue) {
      pushIssue(issues, errorStateIssue);
    }

    // Hydration / interactivity gate: a page can render content and log no
    // errors yet never have hydrated, leaving every control dead. Read-only
    // (it inspects framework-attachment markers, never clicks), so it is safe
    // to run before the screenshot. Stack-gated and fail-safe — see
    // scenario-interactivity.js — so backend / static / unknown-framework
    // captures are an automatic pass.
    // `hydration.hydrated` is also consulted below to classify interactionEffect:
    // the wait runs BEFORE any interaction, which is exactly the reading we want
    // — "was this page alive when we found it," not "did our click revive it."
    //
    // WAIT for hydration (not just detect it): the one-shot probe read the
    // attachment state before React had a chance to hydrate SSR markup, so the
    // subsequent fill/click landed on inert controls and the submit handler
    // never fired — yet the run reported success. Waiting here gates the
    // screenshot AND every interaction branch below (steps / interaction /
    // interactions[] all run after this line) on the client runtime actually
    // attaching. Stack-gated and fail-safe: a timed-out wait yields
    // `hydrated: false` (so a truly dead page still classifies `unhydrated`),
    // and a non-interactive stack returns instantly.
    // The hydration verdict is about the CONTENT document, and under the iframe
    // harness `page.url()` is the harness — with the preview mount present only
    // percent-encoded, so every `/__codeyam_preview` test on it is false and the
    // whole escalation path silently never fires. `frame` is the content frame
    // in every load shape, so its own URL is the one both the message and the
    // counterpart probe must see.
    const contentUrl = safeFrameUrl(frame) || page.url() || url;
    // Built once and shared with `runFlowSteps` below, so a route that dies one
    // navigation deep gets the same two-origin experiment this wait runs.
    const probeCounterpart = buildCounterpartProbe(page);
    const hydration = await waitForHydration(frame, {
      url: contentUrl,
      timeoutMs: hydrationTimeoutMs,
      // `undefined` in production → waitForHydration reads .codeyam/stack.json;
      // a test injects a stack to force the interactive path without a real file.
      stack: config.stack,
      // Fires ONLY on a proven-dead verdict, so a healthy capture pays nothing.
      // Answers "is it my page or is it this origin?" before the failure is
      // reported, instead of leaving every session to establish it by hand.
      probeCounterpart,
    });
    if (hydration.issue) {
      pushIssue(issues, hydration.issue);
    }

    // The two-sided verdict — dead under `/__codeyam_preview`, alive at the
    // app's own origin — is proof the MOUNT is at fault, not the page. Hand it
    // to the editor so the next `/api/config` serves this preview from the
    // origin that works. Gated on the exact shape (see
    // `subpathHydrationEscalation`); every other verdict, including
    // `dead-on-both`, reports nothing and the hydration veto stands.
    await escalateSubpathHydration(hydration);

    // Assert the injected seed actually landed in the capture browser, at rest
    // and BEFORE any interaction can legitimately mutate storage. A non-empty
    // seed that didn't reach localStorage means the screenshot will show
    // default/empty state — fail loudly instead of emitting a misleading frame.
    const seedNotLandedIssue = await verifySeedLanded(frame, config);
    if (seedNotLandedIssue) {
      pushIssue(issues, seedNotLandedIssue);
    }

    // Scripted multi-step flow (`editor preview-flow`): drive an ordered
    // sequence of steps in THIS one browser session — so a behavioral
    // round-trip (click → observe → click) is captured as the real flow, not N
    // independent fresh-load snapshots. Each `capture` step writes a numbered
    // filmstrip frame; the others advance the same page. Mutually exclusive
    // with the single `interaction` path below. `frame` is reassigned so a
    // `navigate` step's new content frame backs the rest of the flow and the
    // final result URL.
    if (Array.isArray(config.steps) && config.steps.length > 0) {
      frame = await runFlowSteps(page, frame, config.steps, {
        url,
        loadingMarkers,
        navigation: config.navigation,
        iframeBackground: config.iframeBackground,
        preflight,
        harnessOrigin: resolvedHarnessOrigin,
        warnings: interactionWarnings,
        hydrationTimeoutMs,
        settleMs: config.settleMs,
        probeCounterpart,
        hydrated: hydration.hydrated,
        stepEffects: flowStepEffects,
        downloads: flowDownloads,
        downloadDir: flowDownloadDir,
      });
    } else if (config.interaction) {
      ({ interactionEffect, interactionRetried, interactionSignal } =
        await driveSingleInteraction(page, frame, config.interaction, {
          loadingMarkers,
          warnings: interactionWarnings,
          hydrated: hydration.hydrated,
        }));
    }

    // Replay the scenario's PERSISTED interaction sequence (if any) in order,
    // settling between steps, so a declared interactive state — an expanded
    // section, a revealed hover bar, an open modal — is reproduced on every
    // capture and recapture, not just in a one-off `preview-interact`. A step
    // that matches nothing throws and is caught below as a failed capture, so a
    // sequence that didn't fully run never persists a resting-state screenshot.
    if (Array.isArray(config.interactions) && config.interactions.length > 0) {
      await performInteractionSequence(page, frame, config.interactions, {
        settleMs: 5000,
        loadingMarkers,
        warnings: interactionWarnings,
      });
    }

    // Snap any remaining mid-flight CSS entrance animation to its final frame
    // for the static shot — but only when the scenario has NOT declared an
    // interactive state (a single `interaction`, a persisted `interactions`
    // sequence, or a multi-step `steps` flow), so an intentionally
    // animated/collapsed interactive frame is never clobbered by the force.
    const hasDeclaredInteractiveState =
      !!config.interaction ||
      (Array.isArray(config.interactions) && config.interactions.length > 0) ||
      (Array.isArray(config.steps) && config.steps.length > 0);
    if (reloadWatch.navigated() && !hasDeclaredInteractiveState) {
      throw new Error(RELOADED_AFTER_READY);
    }
    if (outputPath && loaded && !hasDeclaredInteractiveState) {
      await forceFinalVisualState(frame).catch(() => {});
    }

    // Center an isolated-component wrapper that is not already centered. The
    // shot below is full-viewport with no element clip, so an isolation page
    // that does not center itself lands in the top-left corner. Unlike
    // forceFinalVisualState this is NOT gated on hasDeclaredInteractiveState:
    // an isolation page with a declared interaction still needs to be centered,
    // and moving the wrapper does not clobber its contents the way
    // animation-forcing does — so a replayed interaction sequence stays valid.
    if (outputPath && loaded) {
      await centerCaptureWrapper(frame).catch(() => {});
    }

    // A placeholder capture writes NOTHING. The false `success: true` was the
    // visible half of this bug; the expensive half was the PNG of codeyam's
    // "Ready to scaffold" card left on disk, which outlived the run and was
    // later sent to a user as evidence of the app's real state. Leaving the
    // previous (or absent) screenshot untouched is what makes the failure
    // recoverable rather than destructive.
    if (outputPath && loaded && !devServerPlaceholder) {
      hasContent = await writeCaptureScreenshot(page, frame, {
        config,
        outputPath,
        url,
        timings,
        settleStartedAt,
        ready: readyOutcome.ready,
        hasContent,
        contentState,
        allowMinimalRender,
        issues,
        warnings: interactionWarnings,
        attribution,
      });
    }

    // Fold in the mocks the proxy's in-page fetch shim answered, which the
    // route tally above never sees.
    await recordInPageMockHits(page, mockObserver, httpMocks);
    const result = buildResult({
      loaded,
      hasContent,
      issues,
      outputPath,
      url: frame.url() || url,
      unmockedRoutes,
      mockUsage: { used: mockObserver.used, unused: mockObserver.unused, suppressedWrites: mockObserver.suppressedWrites },
      externalRequests: mockObserver.externalRequests,
      // Optional: supplied only by callers that know where the viewer's own
      // browser is served. Absent on every path that does not, which keeps the
      // reported verdict `false` rather than a guess.
      viewerOrigin: config.viewerOrigin ?? null,
    });
    decorateCaptureResult(result, {
      timings,
      settleStartedAt,
      interaction: config.interaction
        ? { interactionEffect, interactionRetried, interactionSignal }
        : null,
      flowStepEffects,
      flowDownloads,
      hydration,
      interactionWarnings,
    });
    if (attribution) {
      result.renderedSourcesAttribution = {
        strategy: attribution.strategy,
        hubFiles: attribution.hubFiles,
      };
    }

    // `capture-state` mode: attach the read-only page-state snapshot so the
    // backend can report localStorage + rendered text. Off by default, so a
    // normal error-check capture is byte-for-byte unchanged.
    if (config.captureState) {
      result.state = await dumpPageState(frame, config.stateSelector);
      // A populated state that renders blank is exactly when an agent reaches
      // for capture-state, so bundle the client-fetch advisory with the dump it
      // explains. Only when the page didn't settle cleanly — the SSR /
      // props-driven happy path stays advisory-free.
      if (settleAdvisory) {
        result.state.advisories = [settleAdvisory];
      }
    }

    return result;
  } catch (error) {
    pushIssue(
      issues,
      createIssue("navigation", error.message || String(error), { url }),
    );

    await recordInPageMockHits(page, mockObserver, httpMocks);
    return buildResult({
      loaded,
      hasContent: false,
      issues,
      outputPath,
      url,
      unmockedRoutes,
      // A capture that threw still made requests; the inventory it collected up
      // to the failure is often exactly what explains the failure.
      mockUsage: { used: mockObserver.used, unused: mockObserver.unused, suppressedWrites: mockObserver.suppressedWrites },
      externalRequests: mockObserver.externalRequests,
      viewerOrigin: config.viewerOrigin ?? null,
    });
  } finally {
    await releaseCaptureScope({ warm, sharedBrowser, browser, context, page });
  }
}

// Open one capture's context and page, and run `prepare(target)` — its
// per-capture setup — on the right target. A fresh capture opens a new context
// in `browser` and prepares the context itself. A warm capture (`warm`, the
// worker's `createWarmContext`) acquires the warm context, opens a page in it,
// and prepares through `pageScopedCaptureTarget`, so nothing but cookies
// outlives the page. `launchMs` is what a warm (re)launch cost, 0 otherwise.
async function openCaptureContext({ warm, browser, contextOptions, prepare }) {
  if (warm) {
    const { context, launchMs } = await warm.acquire(contextOptions);
    const page = await context.newPage();
    await prepare(pageScopedCaptureTarget(context, page));
    return { context, page, launchMs };
  }
  const context = await browser.newContext(contextOptions);
  await prepare(context);
  const page = await context.newPage();
  return { context, page, launchMs: 0 };
}

// Close what one capture owns, and nothing its caller owns.
async function releaseCaptureScope({ warm, sharedBrowser, browser, context, page }) {
  if (warm) {
    // The worker owns the warm context; this capture owns only its page. A
    // page that will not close takes the context down with it, so nothing it
    // left behind can reach the next scenario.
    if ((await closeBrowserBounded(page)) !== "closed") await warm.discard();
  } else if (sharedBrowser) {
    // The caller owns the browser. A context that will not close leaves
    // it behind in `browser.contexts()`, which is how the worker learns to
    // replace the browser.
    await closeBrowserBounded(context);
  } else {
    await closeBrowserBounded(browser);
  }
}

// Whether the worker's shared browser cannot serve a capture launched at
// `scale` (a `launchScaleOf` value): it disconnected, it kept a context a
// previous capture could not close, or it was launched at another device scale
// factor. A missing `shared.scale` reads as the default 1× browser. False when
// there is no browser — that is a launch, not a replacement.
function sharedBrowserUnusable(shared, scale) {
  if (!shared.browser) return false;
  return (
    !shared.browser.isConnected() ||
    shared.browser.contexts().length > 0 ||
    (shared.scale ?? null) !== scale
  );
}

// One fresh-context capture on the worker's shared browser, `shared.browser`:
// replace a browser that disconnected or kept a context a previous capture
// could not close, launch one when there is none, and charge that launch to
// this capture. `shared` is mutated rather than returned so a capture that
// throws still leaves the browser it launched on record for the next one.
//
// A browser is launched at one device scale factor (`deviceScaleFactorArg`), so
// a capture at a different factor than the shared browser's relaunches it.
async function captureOnSharedBrowser(shared, config, { launch, capture }) {
  const scale = launchScaleOf(config.deviceScaleFactor);
  if (sharedBrowserUnusable(shared, scale)) {
    await closeBrowserBounded(shared.browser);
    shared.browser = null;
  }
  let launchMs = 0;
  if (!shared.browser) {
    const launchStartedAt = Date.now();
    shared.browser = await launch(scale);
    shared.scale = scale;
    launchMs = Date.now() - launchStartedAt;
  }
  const result = await capture(config, { browser: shared.browser });
  // The launch ran outside the capture, so charge it to the capture that
  // needed it; every later capture on this browser reports zero.
  if (result && result.timings) result.timings.browserStartMs += launchMs;
  return result;
}

// Captures one worker serves before it exits so the editor starts a fresh one.
// A slow leak in the browser or the page code then cannot outlive this many
// scenarios.
const WORKER_MAX_CAPTURES = 50;

// Prefix of the one stdout line that carries each worker reply, so a stray
// `console.log` from page or helper code cannot be taken for a result.
const WORKER_REPLY_PREFIX = "CODEYAM_CAPTURE_REPLY ";

// Worker mode (`node capture.js --worker`): read one JSON capture config per
// stdin line and answer each with one `WORKER_REPLY_PREFIX` line, either
// `{"result": …}` (exactly what one-shot mode prints) or `{"error": "…"}` (what
// one-shot mode would have exited non-zero with). Requests run one at a time.
//
// One browser serves every request. It is relaunched when it disconnects or
// a context failed to close. After `maxCaptures` the worker exits by itself and
// the editor starts a fresh one.
//
// A request the server marked `contextReuse: "persistent"` runs in the worker's
// warm context instead (created on first use, closed with the worker), so its
// app's compiled code survives from one capture to the next. Every other
// request keeps the per-capture context above.
async function runCaptureWorker({
  input = process.stdin,
  output = process.stdout,
  launch = (deviceScaleFactor) => launchChromiumWithSelfHeal({ deviceScaleFactor }),
  capture = runScenarioCheck,
  maxCaptures = WORKER_MAX_CAPTURES,
  makeWarmContext = () => createWarmContext(),
} = {}) {
  const readline = require("readline");
  const lines = readline.createInterface({ input, crlfDelay: Infinity });
  const shared = { browser: null, scale: null };
  let warmContext = null;
  let served = 0;
  const reply = (body) => output.write(`${WORKER_REPLY_PREFIX}${JSON.stringify(body)}\n`);
  for await (const line of lines) {
    if (!line.trim()) continue;
    try {
      const config = JSON.parse(line);
      if (!config.url) throw new Error("capture config has no url");
      if (config.contextReuse === "persistent") {
        // The warm context charges its own (re)launches to the capture.
        if (!warmContext) warmContext = makeWarmContext();
        reply({ result: await capture(config, { warmContext }) });
      } else {
        reply({ result: await captureOnSharedBrowser(shared, config, { launch, capture }) });
      }
    } catch (error) {
      reply({ error: (error && error.message) || String(error) });
    }
    served += 1;
    if (served >= maxCaptures) break;
  }
  lines.close();
  if (shared.browser) await closeBrowserBounded(shared.browser);
  if (warmContext) await warmContext.close();
}

/**
 * npm wrapper entry point for the scenario-check binary: parses the
 * JSON config from argv, drives Playwright to capture the configured
 * URL, and writes the resulting screenshot.
 */
async function main() {
  if (process.argv[2] === "--worker") {
    await runCaptureWorker();
    return;
  }
  const config = JSON.parse(process.argv[2] || "{}");

  // Preview-preflight launch probe (`preview_preflight.rs`
  // `check_capture_browser_launch`): launch and close Chromium through the same
  // self-heal path so a missing system library surfaces before the first
  // capture. Installing the browser is a capture-time side effect, never a
  // preflight one, so the probe disables it.
  if (config.probeLaunch) {
    const browser = await launchChromiumWithSelfHeal({
      install: () => {
        throw new Error("browser install is disabled in the launch probe");
      },
    });
    await browser.close();
    console.log(JSON.stringify({ ok: true }));
    return;
  }

  if (!config.url) {
    console.error(
      "Usage: node scenario-check.js '{\"url\":\"...\",\"outputPath\":\"...\",\"width\":1440,\"height\":900}'",
    );
    process.exit(1);
  }

  const result = await runScenarioCheck(config);
  console.log(JSON.stringify(result));
}

module.exports = {
  runScenarioCheck,
  runCaptureWorker,
  openCaptureContext,
  releaseCaptureScope,
  captureOnSharedBrowser,
  sharedBrowserUnusable,
  WORKER_REPLY_PREFIX,
  revealSettleNeeded,
  revealScrollGatedContent,
  pushUnhandledRejectionIssues,
  recordCssRuleMatches,
  classifyInteractionEffect,
  interactionEffectSignal,
  buildStepEffect,
  classifyKeyTarget,
  fingerprintHtml,
  resolvePixelClip,
  waitForCanvasSettle,
  mergeVisibleTextLength,
  runFlowSteps,
  saveFlowDownload,
  safeDownloadName,
  attachFlowDownloadRecorder,
  resolveFlowDownloadDir,
  closeBrowserBounded,
  FLOW_DOWNLOAD_BOUND_MS,
  dumpPageState,
  verifySeedLanded,
  verifyProbeSeedLanded,
  classifySeedFrameState,
  readSeedLandingBudgetMs,
  surfaceCarries,
  describeProbeShape,
  readStackLoadingMarkers,
  scenarioScriptsLiveSocket,
  applyBrowserState,
  buildSessionTokenCookies,
  readSessionToken,
  subpathHydrationReportTarget,
  reportSubpathHydrationFailure,
  escalateSubpathHydration,
  safeFrameUrl,
  captureAuthSkewDetected,
  SESSION_COOKIE,
  isCrossOriginRequest,
  isCaptureFatalRequestFailure,
  isDevServerPlaceholderResponse,
  DEV_SERVER_DOWN_HEADER,
  stripMarkerHeaders,
  main,
  DEFAULT_READY_TIMEOUT_MS,
  resolveReadySignal,
  readStackReadySignal,
  resolveCaptureReadiness,
  readStackRenderedSourcesSignal,
  resolveRenderedSourcesSignal,
  renderedSourcesRecordPath,
  recordRenderedSources,
  renderedSourcesFromOutcome,
  readySignalTimeoutIssue,
  captureFrameOffset,
  screenshotCssWidth,
};

if (require.main === module) {
  main().catch((error) => {
    console.error(error.message || String(error));
    process.exit(1);
  });
}

// Pixel-path script: its code and this number both feed the capture pipeline
// id. Bump the number for a change that alters pixels without changing code.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
