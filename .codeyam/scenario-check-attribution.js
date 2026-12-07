// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.7  protocol: 1  build: d961b14a21549c26f2b199c7fefc6ad6864d384d  source-sha256: f61cdd598667f08cd38efd6073a1f98ca8537e73944d40ddb43e507ed5f51548
// The rendered-sources record inside the capture. Two sources feed it: the
// app's own `capture.renderedSourcesSignal`, and rendered-source attribution —
// watching which of the app's own functions run while the scenario loads. Both
// become the record `rendered_sources.rs` reads beside the screenshot:
//   {"sources": [...], "attribution": "complete", "universe": [...]}
//
// Opt-in per stack through `capture.renderedSourcesAttribution` in
// `.codeyam/stack.json`. A stack that declares nothing keeps today's static
// render sets. See docs/rendered-source-attribution.md.

const fs = require("fs");
const path = require("path");
const { parseWasmFunctionNames } = require("./wasm-name-section");
const {
  workspaceCrates,
  filesForFunctionName,
  hubItemsForFunctionName,
  functionRangeAt,
  retirableBreakpoints,
} = require("./wasm-source-attribution");
const { noteHubWatched, recordHubHit, hubFunctionRecord } = require("./scenario-check-hub-functions");
const { watchV8Coverage, armV8Coverage } = require("./v8-coverage-attribution");
const { registerArmedAttempt } = require("./scenario-check-attribution-retry");

// Every strategy this capture knows how to run. An unknown value is reported,
// never guessed at. `wasm-function-entry` watches a Rust app compiled to wasm;
// `v8-coverage` reads V8 precise coverage for a browser-rendered JS/TS app.
const ATTRIBUTION_STRATEGIES = ["wasm-function-entry", "v8-coverage"];

// How many `Debugger.setBreakpoint` round-trips the watcher keeps in flight.
const SET_BREAKPOINT_BATCH = 2000;

// The declared strategy from `.codeyam/stack.json`, or null. Never throws; an
// unreadable stack.json declares no strategy.
function readStackRenderedSourcesAttribution() {
  try {
    const raw = fs.readFileSync(path.join(".codeyam", "stack.json"), "utf8");
    const stack = JSON.parse(raw);
    const value = stack && stack.capture && stack.capture.renderedSourcesAttribution;
    return value === undefined ? null : value;
  } catch (_) {
    return null;
  }
}

// The strategy this capture runs: `{ strategy }` for a known one, `{ strategy:
// null }` for none, and `{ strategy: null, warning }` for a value that names no
// known strategy. A value injected through config wins over stack.json, and an
// injected `null` turns attribution off (the unarmed retry uses that).
function resolveRenderedSourcesAttribution(
  config,
  readStack = readStackRenderedSourcesAttribution,
) {
  const raw =
    config && Object.prototype.hasOwnProperty.call(config, "renderedSourcesAttribution")
      ? config.renderedSourcesAttribution
      : readStack();
  if (raw === null || raw === undefined || raw === false) return { strategy: null };
  const value = typeof raw === "string" ? raw.trim() : raw;
  if (value === "") return { strategy: null };
  if (ATTRIBUTION_STRATEGIES.includes(value)) return { strategy: value };
  return {
    strategy: null,
    warning: `rendered-sources: capture.renderedSourcesAttribution ${JSON.stringify(raw)} is not a known strategy (accepted: ${ATTRIBUTION_STRATEGIES.join(", ")}); no attribution record was written, so staleness keeps this scenario's full static render set.`,
  };
}

// Workspace crates per project dir, so a worker that serves many captures runs
// `cargo metadata` once.
const cratesCache = new Map();

function cachedWorkspaceCrates(projectDir, load = workspaceCrates) {
  if (!cratesCache.has(projectDir)) cratesCache.set(projectDir, load(projectDir));
  return cratesCache.get(projectDir);
}

// Pause the page the moment a wasm module finishes compiling, before the glue
// code can call its start function. The `scriptParsed` event that queued the
// breakpoint setup precedes this pause on the CDP stream, and the pause is held
// until every breakpoint is set — so startup code is watched too.
async function installWasmCompilePause(page) {
  await page.addInitScript(() => {
    const W = WebAssembly;
    for (const name of ["instantiateStreaming", "instantiate", "compileStreaming", "compile"]) {
      const orig = W[name];
      if (typeof orig !== "function") continue;
      W[name] = async function (...args) {
        const result = await orig.apply(this, args);
        // Reason: this `debugger` is the mechanism, not leftover debugging. It
        // is what pauses the page the instant a wasm module finishes compiling
        // and before the glue code calls its start function, which is the only
        // window in which the per-function breakpoints can be set in time to
        // watch startup code. It runs solely inside the capture's own
        // CDP-driven Chromium page, never in a user's app.
        // eslint-disable-next-line no-debugger
        debugger;
        return result;
      };
    }
  });
}

// One range per function in `bytecode` that maps to a workspace file:
// `{ start, end, files, name, hubItems, breakpointId: null }`, in body order.
// `hubItems` maps each hub file the function lives in to its item path there
// (see `hubItemsForFunctionName`). A function with no name, or whose name maps
// to no workspace file, is not watched.
function functionRangesFor(
  bytecode,
  { crates, projectDir, hubFiles = new Set(), exists = fs.existsSync },
) {
  const { importedFunctions, names, bodies } = parseWasmFunctionNames(bytecode);
  const ranges = [];
  for (let i = 0; i < bodies.length; i++) {
    const name = names.get(importedFunctions + i);
    if (!name) continue;
    const files = filesForFunctionName(name, crates, projectDir, exists);
    if (files.size === 0) continue;
    const [start, end] = bodies[i];
    const hubItems = hubItemsForFunctionName(name, crates, projectDir, hubFiles, exists);
    ranges.push({ start, end, files, name, hubItems, breakpointId: null });
  }
  return ranges;
}

// The breakpoint ids to remove after a hit: the ones that fired plus every
// range `retirableBreakpoints` says is done, deduplicated. Clears each retired
// range's `breakpointId`, so a range is never retired twice.
function takeRetiredBreakpointIds(ranges, hitBreakpoints, sources, granularity, hubFiles) {
  const done = retirableBreakpoints(ranges, sources, granularity, hubFiles);
  const ids = new Set([...hitBreakpoints, ...done.map((r) => r.breakpointId)]);
  done.forEach((r) => {
    r.breakpointId = null;
  });
  return [...ids];
}

// Watch every workspace function's entry in the wasm modules `page` compiles,
// from before the module's start function runs. Call before navigation.
// Returns `{ finish }`: `finish()` stops watching and returns `{ record, stats }`.
//
// Stack assumption: a Rust workspace compiled to wasm with the name section
// kept (a trunk dev build keeps it), crate roots from `cargo metadata` — see
// wasm-source-attribution.js.
//
// `granularity: "function"` keeps every breakpoint until its own function runs
// and adds the names that ran to the record as `functions` — a measurement
// mode, at one pause per distinct function.
//
// `hubFiles` (with `hubSet`, the editor's hash of that list) watches just
// those files per function and every other file by file. The record then
// carries `functions` / `functionUniverse` keyed by hub file and
// `functionAttribution: "complete"`.
async function watchWasmFunctionEntries(
  context,
  page,
  {
    crates,
    projectDir,
    granularity = "file",
    hubFiles = new Set(),
    hubSet = null,
    exists = fs.existsSync,
  },
) {
  await installWasmCompilePause(page);
  const cdp = await context.newCDPSession(page);
  await cdp.send("Debugger.enable");

  const modules = new Map(); // scriptId → [{ start, end, files, name, breakpointId }]
  const universe = new Set();
  const sources = new Set();
  const functions = new Set();
  const hubWatched = new Map(); // hub file → Set of item paths watched
  const hubRan = new Map(); // hub file → Set of item paths that ran
  const hubUnmapped = new Set();
  let breakpoints = 0;
  let removed = 0;
  let hits = 0;
  let pauses = 0;
  let lastPauseAt = null;
  let lastResumeAt = null;
  let setupMs = 0;
  let pending = Promise.resolve();
  let finished = false;

  cdp.on("Debugger.scriptParsed", (e) => {
    if (e.scriptLanguage !== "WebAssembly") return;
    pending = pending.then(async () => {
      const setupStartedAt = Date.now();
      const { bytecode } = await cdp.send("Debugger.getScriptSource", { scriptId: e.scriptId });
      const ranges = functionRangesFor(Buffer.from(bytecode, "base64"), {
        crates,
        projectDir,
        hubFiles,
        exists,
      });
      ranges.forEach((r) => r.files.forEach((f) => universe.add(f)));
      noteHubWatched(ranges, hubWatched);
      // Bounded batches: 100k sends in flight at once starve the armed deadline's timer.
      for (let i = 0; i < ranges.length && !finished; i += SET_BREAKPOINT_BATCH) {
        await Promise.all(
          ranges.slice(i, i + SET_BREAKPOINT_BATCH).map((range) =>
            cdp
              .send("Debugger.setBreakpoint", {
                location: { scriptId: e.scriptId, lineNumber: 0, columnNumber: range.start },
              })
              .then(({ breakpointId }) => {
                range.breakpointId = breakpointId;
                breakpoints++;
              })
              .catch(() => {}),
          ),
        );
      }
      modules.set(e.scriptId, ranges);
      setupMs += Date.now() - setupStartedAt;
    });
  });

  cdp.on("Debugger.paused", async (e) => {
    pauses++;
    lastPauseAt = Date.now();
    await pending;
    const frame = e.callFrames[0];
    const ranges = frame && modules.get(frame.location.scriptId);
    if (!finished && ranges && e.hitBreakpoints && e.hitBreakpoints.length > 0) {
      hits++;
      const hit = functionRangeAt(ranges, frame.location.columnNumber);
      if (hit) {
        hit.files.forEach((f) => sources.add(f));
        functions.add(hit.name.replace(/\[[0-9a-f]+\]/g, ""));
        recordHubHit(hit, hubRan, hubUnmapped);
      }
      const ids = takeRetiredBreakpointIds(
        ranges,
        e.hitBreakpoints,
        sources,
        granularity,
        hubFiles,
      );
      await Promise.all(
        ids.map((id) =>
          cdp
            .send("Debugger.removeBreakpoint", { breakpointId: id })
            .then(() => removed++)
            .catch(() => {}),
        ),
      );
    }
    await cdp.send("Debugger.resume").catch(() => {});
    lastResumeAt = Date.now();
  });

  // Stop watching. Disabling the domain drops every remaining breakpoint and
  // resumes a paused page, so whatever runs next runs unwatched.
  async function stop() {
    finished = true;
    await cdp.send("Debugger.disable").catch(() => {});
    if (typeof cdp.detach === "function") await cdp.detach().catch(() => {});
  }

  // What the watcher is doing right now, for a stall report: a page held
  // paused (`heldPaused`, the last pause never resumed) is a watcher fault; a
  // page running with live breakpoints is V8's slow debug tier.
  function snapshot() {
    const now = Date.now();
    return {
      pauses,
      hits,
      breakpointsLive: breakpoints - removed,
      heldPaused: lastPauseAt !== null && (lastResumeAt === null || lastResumeAt < lastPauseAt),
      lastPauseAgeMs: lastPauseAt === null ? null : now - lastPauseAt,
      setupMs,
    };
  }

  async function finish() {
    await stop();
    return {
      record: {
        sources: [...sources].sort(),
        attribution: "complete",
        universe: [...universe].sort(),
        ...(granularity === "function" ? { functions: [...functions].sort() } : {}),
        ...(hubFiles.size > 0 && granularity !== "function"
          ? hubFunctionRecord({
              watched: hubWatched,
              ran: hubRan,
              unmapped: hubUnmapped,
              hubSet,
            })
          : {}),
      },
      stats: { breakpoints, hits, setupMs, hubFiles: hubWatched.size },
    };
  }

  return { finish, stop, snapshot };
}

// Arm the declared strategy on a fresh capture page, before navigation.
// Returns `{ strategy, finish }` — `finish()` yields `{ record }` or `{ warning }`
// — or null when nothing is armed. A strategy that cannot start (no cargo, an
// unreadable workspace) returns null and pushes a warning: attribution is never
// allowed to fail the capture.
//
// An `armedDeadline` (scenario-check-attribution-retry.js) gets this capture's
// `abort()` — stop watching, then close the page, which rejects every call the
// capture still has in flight on it — and `snapshot()` for its stall report.
async function armRenderedSourcesAttribution(
  context,
  page,
  strategy,
  {
    projectDir = process.cwd(),
    warnings = [],
    loadCrates = workspaceCrates,
    hubs = { files: new Set(), hubSet: null },
    watchCoverage = watchV8Coverage,
    armedDeadline = null,
  } = {},
) {
  const armed = await armStrategy(context, page, strategy, {
    projectDir,
    warnings,
    loadCrates,
    hubs,
    watchCoverage,
  });
  registerArmedAttempt(armedDeadline, armed, page);
  return armed;
}

async function armStrategy(
  context,
  page,
  strategy,
  { projectDir, warnings, loadCrates, hubs, watchCoverage },
) {
  if (strategy === "v8-coverage") {
    return armV8Coverage(context, page, { projectDir, warnings, watchCoverage });
  }
  if (strategy !== "wasm-function-entry") return null;
  let watch;
  try {
    const crates = cachedWorkspaceCrates(projectDir, loadCrates);
    watch = await watchWasmFunctionEntries(context, page, {
      crates,
      projectDir,
      hubFiles: hubs.files,
      hubSet: hubs.hubSet,
    });
  } catch (e) {
    warnings.push(
      `rendered-sources: wasm-function-entry attribution could not start (${(e && e.message) || e}); no attribution record was written, so staleness keeps this scenario's full static render set.`,
    );
    return null;
  }
  return {
    strategy,
    hubFiles: hubs.files.size,
    stop: watch.stop,
    snapshot: watch.snapshot,
    async finish() {
      const { record, stats } = await watch.finish();
      return { ...attributedRecordVerdict(record), stats };
    },
  };
}

// Judge a finished attribution: a record that watched nothing (the name section
// was stripped, or no function mapped to a workspace file) or saw nothing run
// is no information, never "drew nothing".
function attributedRecordVerdict(record) {
  if (record.universe.length === 0) {
    return {
      warning:
        "rendered-sources: wasm-function-entry attribution watched no workspace function (is the wasm name section stripped? a release build through wasm-opt drops it); no attribution record was written.",
    };
  }
  if (record.sources.length === 0) {
    return {
      warning:
        "rendered-sources: wasm-function-entry attribution saw no workspace function run before the screenshot; no attribution record was written.",
    };
  }
  return { record };
}

// The record to write beside the screenshot from what the signal reported
// (`signalSources`, possibly null) and what attribution saw (`attributed`,
// possibly null). With attribution, sources are the union and the claim is
// kept; without it, the plain marker-based record. Null when neither has
// anything to say.
function mergeRenderedSourcesRecord(signalSources, attributed) {
  if (attributed) {
    const sources = [...new Set([...(signalSources || []), ...attributed.sources])].sort();
    return { ...attributed, sources };
  }
  return signalSources ? { sources: signalSources } : null;
}

// The record beside a screenshot: `<screenshot>.rendered.json`. The editor's
// staleness check (`rendered_sources.rs`) reads the same spelling.
function renderedSourcesRecordPath(outputPath) {
  return `${outputPath}.rendered.json`;
}

// Evaluate the rendered-sources signal expression in `frame`: `{ value }`, or
// `{ error }` when the expression threw or the evaluation itself failed.
async function evaluateRenderedSourcesSignal(frame, signal) {
  try {
    return await frame.evaluate((expr) => {
      try {
        return { value: (0, eval)(expr) };
      } catch (e) {
        return { error: String((e && e.message) || e) };
      }
    }, signal);
  } catch (e) {
    return { error: String((e && e.message) || e) };
  }
}

// Evaluate the rendered-sources signal in the captured frame and record the
// answer beside the screenshot as `{"sources": [...]}`. Any earlier record is
// removed first, so a recapture that yields no usable answer never leaves the
// previous capture's report standing. An empty array means "no information"
// (no record, no warning); a throw or a non-array / non-string value is a
// warning — non-blocking, because the editor then simply keeps the full static
// render set. `attributed` is a complete-attribution record from
// `capture.renderedSourcesAttribution`; with one, the written record is the
// union of both reports and keeps the attribution claim. Returns the warning
// string, or null.
async function recordRenderedSources(
  frame,
  signal,
  outputPath,
  { fsImpl = fs, attributed = null } = {},
) {
  const recordPath = renderedSourcesRecordPath(outputPath);
  try {
    fsImpl.rmSync(recordPath, { force: true });
  } catch (_) {}
  let signalSources = null;
  let warning = null;
  if (signal) {
    const outcome = await evaluateRenderedSourcesSignal(frame, signal);
    ({ sources: signalSources = null, warning } = renderedSourcesFromOutcome(outcome, signal));
  }
  const record = mergeRenderedSourcesRecord(signalSources, attributed);
  if (record) {
    fsImpl.writeFileSync(recordPath, `${JSON.stringify(record, null, 2)}\n`);
  }
  return warning;
}

// Judge what the signal evaluated to: `{ sources }` (sorted, deduped, blanks
// dropped) for a usable answer, `{ warning }` for a throw or a value that is not
// an array of strings, and neither for an empty answer — "no information",
// which the editor already treats as "keep the static render set".
function renderedSourcesFromOutcome(outcome, signal) {
  if (outcome && outcome.error != null) {
    return {
      warning: `rendered-sources: \`${signal}\` threw (${outcome.error}); staleness keeps this scenario's full static render set. Fix capture.renderedSourcesSignal in .codeyam/stack.json or the app code that publishes it.`,
    };
  }
  const value = outcome ? outcome.value : undefined;
  if (!Array.isArray(value) || value.some((s) => typeof s !== "string")) {
    const shape = Array.isArray(value) ? "an array with non-string entries" : typeof value;
    return {
      warning: `rendered-sources: \`${signal}\` returned ${shape}, not an array of source paths; staleness keeps this scenario's full static render set.`,
    };
  }
  const sources = [...new Set(value.map((s) => s.trim()).filter((s) => s.length > 0))].sort();
  return sources.length > 0 ? { sources, warning: null } : { warning: null };
}

module.exports = {
  ATTRIBUTION_STRATEGIES,
  resolveRenderedSourcesAttribution,
  cachedWorkspaceCrates,
  installWasmCompilePause,
  functionRangesFor,
  takeRetiredBreakpointIds,
  watchWasmFunctionEntries,
  renderedSourcesRecordPath,
  evaluateRenderedSourcesSignal,
  recordRenderedSources,
  renderedSourcesFromOutcome,
  armRenderedSourcesAttribution,
  attributedRecordVerdict,
  mergeRenderedSourcesRecord,
};

// Diagnostic script: it writes no pixels, so only this number (not its code)
// feeds the capture pipeline id. Bump it if a change ever alters a frame.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
