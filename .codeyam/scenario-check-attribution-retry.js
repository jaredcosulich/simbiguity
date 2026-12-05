// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.7  protocol: 1  build: dc66171758a855274591780b01f7bc52da48ad83  source-sha256: 8f04b2f27d71c5af525fd989e43cadc0107ad78109976665174ebe7d73ba283d
// What a capture does when rendered-source attribution costs it its ready
// signal: the retry policy around one armed capture attempt.
//
// Two ways an armed attempt can miss ready, and they need different rescues:
//   - it RETURNS with a `ready-signal` issue: `retryUnarmedOnReadyTimeout`
//     sheds hub-function watching first, then attribution;
//   - it never returns at all: the page sits paused in the debugger, or so busy
//     in V8's debug tier that Playwright's in-page ready wait never times out.
//     Nothing evaluated in the page can bound that, so `runArmedWithDeadline`
//     races the attempt against a wall-clock deadline in this process, tears
//     the stalled page down, and retries straight unarmed.
//
// Stack assumption: NONE. The deadline wraps any armed strategy; it never looks
// at what the page runs.

const { logCaptureTiming } = require("./scenario-capture-timing");

// How long an armed attempt may take to reach its ready signal before it is
// abandoned for an unarmed one. The slowest armed capture that did succeed in
// the field took 8.2 s. Must match `ARMED_ATTRIBUTION_GRACE_MS` in
// `crates/control-api/src/capture_ready_signal.rs`, which widens every capture
// budget by it so the unarmed retry always fits.
const ARMED_ATTRIBUTION_GRACE_MS = 20000;

// How long tearing a stalled page down, and then waiting for its attempt to
// unwind, may each take. A renderer that will not close does not get to hold
// the capture: its context is left behind, and the worker replaces a browser
// that kept one (`sharedBrowserUnusable`).
const STALL_TEARDOWN_BOUND_MS = 5000;

// A wall-clock deadline for one armed attempt. The arm site `register`s the
// attempt's `{ strategy, hubFiles, abort, snapshot }`, which starts the clock;
// the capture calls `passed()` once its ready wait has returned, which stops
// it. `expired` resolves with `{ armed: { strategy, hubFiles }, stalled: {
// afterMs, ...snapshot } }` only if the clock ran out first, and never resolves
// for an attempt that armed nothing. `fired()` turns true the moment the clock
// runs out, before the teardown it triggers can settle the attempt.
function createArmedDeadline(budgetMs, { setTimer = setTimeout, clearTimer = clearTimeout } = {}) {
  let timer = null;
  let done = false;
  let fired = false;
  let fire;
  const expired = new Promise((resolve) => {
    fire = resolve;
  });
  const stopClock = () => {
    done = true;
    if (timer !== null) clearTimer(timer);
    timer = null;
  };
  return {
    expired,
    register({ strategy, hubFiles = 0, abort, snapshot }) {
      if (done) return;
      const armedAt = Date.now();
      timer = setTimer(async () => {
        timer = null;
        if (done) return;
        done = true;
        fired = true;
        const stalled = { afterMs: Date.now() - armedAt, ...snapshot() };
        await withinBound(Promise.resolve().then(abort), STALL_TEARDOWN_BOUND_MS);
        fire({ armed: { strategy, hubFiles }, stalled });
      }, budgetMs);
    },
    fired: () => fired,
    passed: stopClock,
    cancel: stopClock,
  };
}

// Hand one armed capture to its deadline: `armed` is the handle
// `armRenderedSourcesAttribution` built for `page`. Its abort stops the
// watcher, then closes the page, which rejects every call the capture still
// has in flight on it. Nothing armed, or no deadline, registers nothing.
function registerArmedAttempt(armedDeadline, armed, page) {
  if (!armed || !armedDeadline) return;
  armedDeadline.register({
    strategy: armed.strategy,
    hubFiles: armed.hubFiles,
    snapshot: armed.snapshot || (() => ({})),
    abort: async () => {
      if (armed.stop) await armed.stop();
      await page.close({ runBeforeUnload: false });
    },
  });
}

// `result` with `warning` appended to its warnings, which it may not have yet.
function appendRetryWarning(result, warning) {
  result.warnings = [...(result.warnings || []), warning];
  return result;
}

// Settle `promise` (either way) or give up after `boundMs`.
async function withinBound(promise, boundMs) {
  let timer;
  const bound = new Promise((resolve) => {
    timer = setTimeout(resolve, boundMs);
  });
  await Promise.race([promise.catch(() => {}), bound]);
  clearTimeout(timer);
}

// One armed attempt under a deadline. A stall discards the attempt's partial
// result and returns one unarmed attempt, marked and warned about; any other
// outcome is the attempt's own. `attempt(cfg, { armedDeadline })` must pass the
// deadline to the arm site and call `passed()` after its ready wait.
//
// The teardown settles the stalled attempt itself — closing its page rejects
// or short-circuits it — so whether the clock ran out is read from the
// deadline, never from which promise settled first.
async function attemptWithDeadline(attempt, config, { graceMs, readyTimeoutMs, timers }) {
  const deadline = createArmedDeadline(Math.min(readyTimeoutMs, graceMs), timers);
  const running = attempt(config, { armedDeadline: deadline });
  const outcome = await Promise.race([
    running.then(
      (result) => ({ result }),
      (error) => ({ error }),
    ),
    deadline.expired,
  ]);
  deadline.cancel();
  if (!deadline.fired()) {
    if (outcome.error) throw outcome.error;
    return outcome.result;
  }
  const { armed, stalled } = await deadline.expired;
  await withinBound(running, STALL_TEARDOWN_BOUND_MS);
  logCaptureTiming("attribution-stall", { strategy: armed.strategy, ...stalled });
  const second = appendRetryWarning(
    await attempt({ ...config, renderedSourcesAttribution: null }, {}),
    `rendered-sources: the capture did not reach its ready signal within ${Math.round(stalled.afterMs / 1000)}s with ${armed.strategy} attribution armed, so it was retried without attribution; no attribution record was written, so staleness keeps this scenario's full static render set.`,
  );
  second.renderedSourcesAttribution = { ...armed, retriedUnarmed: true, stalled };
  return second;
}

// The whole retry policy for one capture: every armed attempt runs under the
// deadline, and a returned ready-signal timeout takes the hub → file-level →
// unarmed steps of `retryUnarmedOnReadyTimeout`. A stall skips those steps: a
// second armed attempt would pay another full grace the budget does not hold.
async function runArmedWithDeadline(
  attempt,
  config,
  { graceMs = ARMED_ATTRIBUTION_GRACE_MS, readyTimeoutMs, timers } = {},
) {
  const guarded = (cfg) => attemptWithDeadline(attempt, cfg, { graceMs, readyTimeoutMs, timers });
  return retryUnarmedOnReadyTimeout(await guarded(config), config, guarded);
}

// A capture that armed attribution and then missed its ready signal is retried
// once unarmed: the attribution pauses can be what stalled the app's startup,
// and a slow attribution must never cost a screenshot. The retry writes no
// attribution record, and says so on its result.
//
// Hub-function watching pauses more, so it is shed first: a capture that timed
// out with hub files watched per function is retried with every file watched
// by file, and only if THAT also times out is it retried unarmed.
async function retryUnarmedOnReadyTimeout(first, config, attempt) {
  const armed = first && first.renderedSourcesAttribution;
  const timedOut =
    first && Array.isArray(first.issues) && first.issues.some((i) => i.kind === "ready-signal");
  if (!armed || armed.retriedUnarmed || !timedOut) return first;
  if (armed.hubFiles > 0) {
    const fileLevelConfig = { ...config, renderHubFiles: [] };
    const fileLevel = await retryFileLevel(armed, fileLevelConfig, attempt);
    return retryUnarmedOnReadyTimeout(fileLevel, fileLevelConfig, attempt);
  }
  const second = appendRetryWarning(
    await attempt({ ...config, renderedSourcesAttribution: null }),
    `rendered-sources: the capture missed its ready signal with ${armed.strategy} attribution armed, so it was retried without attribution and no attribution record was written; staleness keeps this scenario's full static render set.`,
  );
  second.renderedSourcesAttribution = { ...armed, retriedUnarmed: true };
  return second;
}

// The file-level retry of a capture that timed out with `armed.hubFiles` hub
// files watched per function: one attempt under `fileLevelConfig` (hub
// watching off), its result marked `retriedFileLevel` and warned about.
async function retryFileLevel(armed, fileLevelConfig, attempt) {
  const fileLevel = appendRetryWarning(
    await attempt(fileLevelConfig),
    `rendered-sources: the capture missed its ready signal with ${armed.hubFiles} hub file(s) watched per function, so it was retried watching every file by file; this screenshot's record names no hub functions, so an edit to any of those files stales it.`,
  );
  if (fileLevel.renderedSourcesAttribution) {
    fileLevel.renderedSourcesAttribution.retriedFileLevel = true;
  }
  return fileLevel;
}

module.exports = {
  ARMED_ATTRIBUTION_GRACE_MS,
  createArmedDeadline,
  registerArmedAttempt,
  appendRetryWarning,
  attemptWithDeadline,
  runArmedWithDeadline,
  retryUnarmedOnReadyTimeout,
};

// Diagnostic script: it writes no pixels, so only this number (not its code)
// feeds the capture pipeline id. Bump it if a change ever alters a frame.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
