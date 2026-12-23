// tour-player.js — Replays baked 60 Hz camera tours (`tour.json`) in time-clock
// mode ("Take the tour" button) or frame-clock mode (`?tour=main&tourClock=frame`).
// Loads `tour.json` lazily on first play (zero bytes on normal demo loads) and
// hands the camera back immediately on any pointerdown, keydown, or wheel input.

import { MAX_FRAME } from "./demo-clock.js";
export { createDemoTourController } from "./tour-controller.js";

/**
 * Parses `?tour=<name>&tourClock=time|frame` from a URL query string.
 * Returns `{ tourName: null, clock: "time" }` when no tour is requested.
 */
export function readTourParams(search = globalThis.location?.search ?? "") {
  const params = new URLSearchParams(String(search || "").replace(/^\?/, ""));
  const rawTour = params.get("tour");
  const tourName = rawTour && rawTour.trim() ? rawTour.trim() : null;
  const rawClock = params.get("tourClock");
  const clock = rawClock === "frame" ? "frame" : "time";
  return { tourName, clock };
}

/**
 * Lazily fetches a baked `tour.json` document. Never called until the user
 * presses "Take the tour" or `?tour=` is present in the URL.
 */
export async function loadTourJson(tourUrl, fetchImpl = globalThis.fetch) {
  if (typeof fetchImpl !== "function") {
    throw new Error("fetch is unavailable to load tour.json");
  }
  const resp = await fetchImpl(tourUrl);
  if (!resp.ok) {
    throw new Error(`failed to load tour (${resp.status}): ${String(tourUrl)}`);
  }
  const data = await resp.json();
  if (!data || !Array.isArray(data.poses) || data.poses.length === 0) {
    throw new Error("baked tour.json contains no poses");
  }
  return data;
}

function setBodyDataset(doc, key, value) {
  const ds = doc?.body?.dataset;
  if (!ds) return;
  if (value === null || value === undefined) {
    delete ds[key];
  } else {
    ds[key] = String(value);
  }
}

function advanceTourStops({ stops, firedStops, activeStopName, prevFrame, nextFrame, doc, onStop }) {
  let triggeredStop = null;
  for (const stop of stops) {
    if (!stop || typeof stop.name !== "string") continue;
    const last = Number(stop.lastFrame);
    if (!Number.isFinite(last)) continue;
    const crossed =
      (prevFrame < last && nextFrame >= last) ||
      (prevFrame < 0 && nextFrame >= last);
    if (crossed && !firedStops.has(stop.name)) {
      firedStops.add(stop.name);
      triggeredStop = stop;
    }
  }
  if (triggeredStop) {
    setBodyDataset(doc, "tourStop", triggeredStop.name);
    onStop?.(triggeredStop, nextFrame);
    return triggeredStop.name;
  }
  if (activeStopName !== null) {
    const curStop = stops.find((s) => s && s.name === activeStopName);
    if (!curStop || nextFrame > curStop.lastFrame) {
      setBodyDataset(doc, "tourStop", null);
      return null;
    }
  }
  return activeStopName;
}

function bindTourCancelListeners(target, isActive, onCancel, ignoreElement) {
  if (!target || typeof target.addEventListener !== "function") {
    return () => {};
  }
  const handler = (ev) => {
    if (!isActive()) return;
    if (ignoreElement && ev?.target) {
      if (ev.target === ignoreElement || ignoreElement.contains?.(ev.target)) {
        return;
      }
    }
    onCancel();
  };
  const events = ["pointerdown", "keydown", "wheel"];
  for (const type of events) {
    target.addEventListener(type, handler, { capture: true, passive: true });
  }
  return () => {
    for (const type of events) {
      target.removeEventListener?.(type, handler, { capture: true });
    }
  };
}

/**
 * Creates a guided camera tour player over a baked 60 Hz `tour` object.
 *
 * - `"time"` clock: advances `elapsed` by `min(realDtSeconds, MAX_FRAME)` and
 *   maps to `round(elapsed * hz)`, so slow machines skip poses and still finish
 *   in the tour's real duration.
 * - `"frame"` clock: advances exactly one pose per `tick(...)` call regardless
 *   of `realDtSeconds`, so pose `k` is identical across machines and runs.
 *
 * Sets `data-tour-frame` and `data-tour-stop` on `doc.body` for benchmark and
 * realism-capture harnesses.
 */
export function createTourPlayer({
  tour,
  applyPose,
  clock = "time",
  onStop = null,
  onEnd = null,
  doc = globalThis.document ?? null,
}) {
  const poses = Array.isArray(tour?.poses) ? tour.poses : [];
  const stops = Array.isArray(tour?.stops) ? tour.stops : [];
  const hz = Number.isFinite(tour?.hz) && tour.hz > 0 ? tour.hz : 60;
  const mode = clock === "frame" ? "frame" : "time";

  let active = poses.length > 0;
  let cancelled = false;
  let finished = false;
  let frameIndex = -1;
  let elapsedSeconds = 0;
  let lastPose = null;
  let activeStopName = null;
  const firedStops = new Set();
  const cleanups = [];

  function runCleanups() {
    while (cleanups.length > 0) {
      try {
        cleanups.pop()();
      } catch {
        // Ignore cleanup errors on detached nodes.
      }
    }
  }

  if (active) {
    setBodyDataset(doc, "tourActive", "true");
    setBodyDataset(doc, "tourDone", null);
    setBodyDataset(doc, "tourStop", null);
  }

  function tick(realDtSeconds = 0) {
    if (!active || poses.length === 0) return frameIndex;

    const lastIdx = poses.length - 1;
    const prevFrame = frameIndex;
    let nextFrame;

    if (mode === "frame") {
      nextFrame = prevFrame < 0 ? 0 : Math.min(lastIdx, prevFrame + 1);
    } else {
      const dt = Number.isFinite(realDtSeconds)
        ? Math.max(0, Math.min(MAX_FRAME, realDtSeconds))
        : 0;
      elapsedSeconds += dt;
      nextFrame = Math.min(lastIdx, Math.round(elapsedSeconds * hz));
    }

    frameIndex = nextFrame;
    const pose = poses[nextFrame];
    lastPose = pose;
    applyPose?.(pose, nextFrame);
    setBodyDataset(doc, "tourFrame", nextFrame);
    activeStopName = advanceTourStops({
      stops,
      firedStops,
      activeStopName,
      prevFrame,
      nextFrame,
      doc,
      onStop,
    });

    if (nextFrame >= lastIdx) {
      active = false;
      finished = true;
      setBodyDataset(doc, "tourActive", "false");
      setBodyDataset(doc, "tourDone", "true");
      runCleanups();
      onEnd?.({ cancelled: false, frame: nextFrame, elapsedSeconds, lastPose });
    }

    return nextFrame;
  }

  function cancel() {
    if (!active) return false;
    active = false;
    cancelled = true;
    activeStopName = null;
    setBodyDataset(doc, "tourActive", "false");
    setBodyDataset(doc, "tourStop", null);
    runCleanups();
    onEnd?.({ cancelled: true, frame: frameIndex, elapsedSeconds, lastPose });
    return true;
  }

  function bindCancelOnInput(target, { ignoreElement = null } = {}) {
    const unbind = bindTourCancelListeners(target, () => active, cancel, ignoreElement);
    cleanups.push(unbind);
    return unbind;
  }

  return {
    tick,
    cancel,
    bindCancelOnInput,
    isActive: () => active,
    isCancelled: () => cancelled,
    isFinished: () => finished,
    frame: () => frameIndex,
    elapsed: () => elapsedSeconds,
    lastPose: () => lastPose,
    totalFrames: () => poses.length,
    clock: mode,
  };
}
