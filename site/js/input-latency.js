// input-latency.js — per-input event-to-estimated-present latency tracker for
// interactive demos. Measures from `event.timeStamp` to the next rAF vsync at
// or after GPU work completion plus one refresh interval for the compositor.

import { FrameHistogram, summarizeHistogram } from "./frame-pacer.js";

/** Default histogram ceiling (ms) for per-input latency samples. */
export const LATENCY_HISTOGRAM_MAX_MS = 200;

/** Default display refresh interval (ms) at 60 Hz before vsyncs are observed. */
export const DEFAULT_REFRESH_MS = 1000 / 60;

const TRACKED_INPUT_KINDS = new Set(["keydown", "pointerdown", "pointermove"]);
const MAX_RECENT_VSYNCS = 16;

function isFiniteTime(value) {
  return typeof value === "number" && Number.isFinite(value);
}

/**
 * Estimates display refresh interval from recent rAF vsync deltas when no fixed
 * `refreshMs` was configured.
 */
function estimateRefreshMs(deltas, fallbackMs) {
  if (deltas.length < 4) return fallbackMs;
  const sorted = [...deltas].sort((a, b) => a - b);
  const idx = Math.max(0, Math.floor(sorted.length * 0.2));
  return sorted[idx];
}

function findSnappedVsync(recentVsyncs, tDone) {
  for (let i = 0; i < recentVsyncs.length; i += 1) {
    if (recentVsyncs[i] >= tDone) return recentVsyncs[i];
  }
  return null;
}

function recordVsyncSample(vsyncState, ts, fixedRefreshMs) {
  if (vsyncState.lastVsyncTs !== null && ts <= vsyncState.lastVsyncTs) return;
  if (vsyncState.lastVsyncTs !== null) {
    const delta = ts - vsyncState.lastVsyncTs;
    if (delta >= 2 && delta <= 60) {
      vsyncState.deltas.push(delta);
      if (vsyncState.deltas.length > 32) vsyncState.deltas.shift();
      if (fixedRefreshMs === null) {
        vsyncState.refreshMs = estimateRefreshMs(vsyncState.deltas, DEFAULT_REFRESH_MS);
      }
    }
  }
  vsyncState.lastVsyncTs = ts;
  vsyncState.recent.push(ts);
  if (vsyncState.recent.length > MAX_RECENT_VSYNCS) vsyncState.recent.shift();
}

function settleLatencyEntry(entry, vsyncTs, refreshMs, allHist, getKindHist) {
  const estimatedPresentAt = vsyncTs + refreshMs;
  const settled = [];
  for (const input of entry.token.inputs) {
    const latencyMs = Math.max(0, estimatedPresentAt - input.t);
    allHist.add(latencyMs);
    getKindHist(input.kind).add(latencyMs);
    settled.push({
      seq: input.seq,
      kind: input.kind,
      inputAt: input.t,
      consumedAt: entry.token.consumedAt,
      gpuDoneAt: entry.tDone,
      vsyncAt: vsyncTs,
      estimatedPresentAt,
      latencyMs,
    });
  }
  return settled;
}

/**
 * Creates an input-to-estimated-present latency tracker.
 *
 * Lifecycle per frame:
 *   1. Input listeners call `noteInput(event)` on `keydown`, `pointerdown`,
 *      and `pointermove` (`pointermove` events between frames coalesce to the
 *      oldest so burst moves attribute to the first frame that consumes them).
 *   2. Immediately before encoding a frame's state, the draw path calls
 *      `const token = tracker.consume()`.
 *   3. When GPU work for that frame completes (`onSubmittedWorkDone` on WebGPU,
 *      a polled `fenceSync` on WebGL2), the callback calls
 *      `tracker.gpuDone(token, tDone)`.
 *   4. Each rAF callback calls `tracker.vsync(ts)`, snapping every finished
 *      frame's `tDone` up to the first vsync `ts >= tDone` and adding one
 *      `refreshMs` for compositor presentation.
 */
export function createInputLatencyTracker({
  now = () => performance.now(),
  refreshMs = null,
} = {}) {
  const fixedRefreshMs = isFiniteTime(refreshMs) && refreshMs > 0 ? refreshMs : null;
  const vsyncState = {
    refreshMs: fixedRefreshMs ?? DEFAULT_REFRESH_MS,
    lastVsyncTs: null,
    recent: [],
    deltas: [],
  };
  let nextSeq = 1;
  let nextTokenId = 1;
  let pendingInputs = [];
  let hasPendingPointerMove = false;
  let awaitingVsync = [];
  let lastLatencyMs = null;

  const allHist = new FrameHistogram(LATENCY_HISTOGRAM_MAX_MS);
  const byKindHist = new Map();

  function getKindHist(kind) {
    let hist = byKindHist.get(kind);
    if (!hist) {
      hist = new FrameHistogram(LATENCY_HISTOGRAM_MAX_MS);
      byKindHist.set(kind, hist);
    }
    return hist;
  }

  function settle(entry, vsyncTs) {
    const settled = settleLatencyEntry(entry, vsyncTs, vsyncState.refreshMs, allHist, getKindHist);
    if (settled.length > 0) lastLatencyMs = settled[settled.length - 1].latencyMs;
    return settled;
  }

  function noteInput(event) {
    if (!event || typeof event !== "object") return null;
    const kind = event.type;
    if (!TRACKED_INPUT_KINDS.has(kind)) return null;
    if (kind === "keydown" && event.repeat) return null;
    if (kind === "pointermove" && hasPendingPointerMove) return null;
    const t = isFiniteTime(event.timeStamp) ? event.timeStamp : now();
    const record = { seq: nextSeq++, t, kind };
    pendingInputs.push(record);
    if (kind === "pointermove") hasPendingPointerMove = true;
    return record;
  }

  function consume() {
    const inputs = pendingInputs;
    pendingInputs = [];
    hasPendingPointerMove = false;
    return { id: nextTokenId++, consumedAt: now(), inputs };
  }

  function gpuDone(token, tDone = now()) {
    if (!token || !Array.isArray(token.inputs) || token.inputs.length === 0) return [];
    const doneAt = isFiniteTime(tDone) ? tDone : now();
    const entry = { token, tDone: doneAt };
    const snapped = findSnappedVsync(vsyncState.recent, doneAt);
    if (snapped !== null) return settle(entry, snapped);
    awaitingVsync.push(entry);
    return [];
  }

  function vsync(ts) {
    if (!isFiniteTime(ts)) return [];
    recordVsyncSample(vsyncState, ts, fixedRefreshMs);
    if (awaitingVsync.length === 0) return [];
    const remaining = [];
    const settled = [];
    for (const entry of awaitingVsync) {
      if (entry.tDone <= ts) settled.push(...settle(entry, ts));
      else remaining.push(entry);
    }
    awaitingVsync = remaining;
    return settled;
  }

  function stats() {
    const overall = summarizeHistogram(allHist);
    const byKind = {};
    for (const [kind, hist] of byKindHist.entries()) {
      byKind[kind] = summarizeHistogram(hist);
    }
    return { ...overall, refreshMs: vsyncState.refreshMs, lastLatencyMs, byKind };
  }

  function reset() {
    pendingInputs = [];
    hasPendingPointerMove = false;
    awaitingVsync = [];
    lastLatencyMs = null;
    allHist.reset();
    byKindHist.clear();
  }

  return {
    noteInput,
    consume,
    gpuDone,
    vsync,
    stats,
    reset,
    hasPendingVsync: () => awaitingVsync.length > 0,
    refreshMs: () => vsyncState.refreshMs,
  };
}

/** Publishes the active input-latency tracker on the browser window for benchmark probes. */
export function publishLatencyProbe(tracker, target = globalThis.window) {
  if (target && typeof target === "object") {
    target.__inputLatency = tracker;
  }
}
