// tour-helpers.js — Pure Node-testable helpers for frame-clock camera tours:
// reading baked `tour.json`, building deterministic tour URLs, splitting rAF
// intervals by tour stops, and generating the in-page frame probe script.

import fs from "node:fs";
import path from "node:path";

import { summarizeSamples } from "./stats.js";

/** Reads and parses `site/demos/<slug>/tour.json` from `rootDir`. */
export function loadBakedTour(rootDir, slug) {
  const filePath = path.resolve(rootDir, "site/demos", slug, "tour.json");
  const raw = fs.readFileSync(filePath, "utf8");
  const parsed = JSON.parse(raw);
  if (!parsed || !Array.isArray(parsed.poses) || parsed.poses.length === 0) {
    throw new Error(`Baked tour has no poses: ${filePath}`);
  }
  return parsed;
}

/** Builds the deterministic frame-clock URL for `slug`'s tour. */
export function buildTourUrl(
  port,
  slug,
  { tourName = "main", clock = "frame", hash = "", extraQuery = "" } = {},
) {
  const params = new URLSearchParams();
  params.set("tour", tourName);
  params.set("tourClock", clock === "time" ? "time" : "frame");
  if (extraQuery) {
    const clean = String(extraQuery).replace(/^[?#]/, "");
    const [qPart] = clean.split("#");
    for (const [k, v] of new URLSearchParams(qPart)) {
      if (k !== "tour" && k !== "tourClock") params.set(k, v);
    }
  }
  const cleanHash = hash ? (hash.startsWith("#") ? hash : `#${hash}`) : "";
  return `http://127.0.0.1:${port}/site/demos/${slug}/index.html?${params.toString()}${cleanHash}`;
}

/**
 * Splits `(frame, intervalMs)` rAF samples into per-segment summaries bounded
 * by tour stops. Pure and unit-tested in Node.
 */
export function splitIntervalsByStops(samples, stops = []) {
  const ordered = [...(Array.isArray(stops) ? stops : [])]
    .filter(
      (s) =>
        s &&
        typeof s.name === "string" &&
        Number.isFinite(s.firstFrame) &&
        Number.isFinite(s.lastFrame),
    )
    .sort((a, b) => a.firstFrame - b.firstFrame);

  const buckets = [];
  let cursor = 0;
  for (const stop of ordered) {
    if (stop.firstFrame > cursor) {
      buckets.push({
        name: `to-${stop.name}`,
        kind: "travel",
        firstFrame: cursor,
        lastFrame: stop.firstFrame - 1,
        intervals: [],
      });
    }
    buckets.push({
      name: stop.name,
      kind: "stop",
      firstFrame: stop.firstFrame,
      lastFrame: stop.lastFrame,
      intervals: [],
    });
    cursor = stop.lastFrame + 1;
  }
  buckets.push({
    name: ordered.length > 0 ? `after-${ordered[ordered.length - 1].name}` : "tour",
    kind: "travel",
    firstFrame: cursor,
    lastFrame: Number.POSITIVE_INFINITY,
    intervals: [],
  });

  for (const sample of Array.isArray(samples) ? samples : []) {
    if (!sample || !Number.isFinite(sample.intervalMs) || sample.intervalMs < 0) continue;
    const frame = Number.isFinite(sample.frame) ? sample.frame : -1;
    const bucket =
      buckets.find((b) => frame >= b.firstFrame && frame <= b.lastFrame) ??
      buckets[buckets.length - 1];
    bucket.intervals.push(sample.intervalMs);
  }

  return buckets
    .filter((b) => b.intervals.length > 0)
    .map((b) => ({
      name: b.name,
      kind: b.kind,
      firstFrame: b.firstFrame,
      lastFrame: Number.isFinite(b.lastFrame) ? b.lastFrame : null,
      stats: summarizeSamples(b.intervals),
    }));
}

/** In-page probe recording `(frame, intervalMs, stop)` for every rendered tour frame. */
export function buildTourProbeInitScript() {
  return `(() => {
    const state = {
      active: false,
      paused: false,
      lastRaf: null,
      lastFrame: null,
      poseFrames: [],
      samples: [],
    };
    const origRaf = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = function (cb) {
      return origRaf((ts) => {
        const start = performance.now();
        if (state.active && !state.paused) {
          const rawFrame = document.body?.dataset?.tourFrame;
          const frame = rawFrame !== undefined ? Number(rawFrame) : null;
          if (state.lastRaf !== null && Number.isFinite(frame)) {
            state.samples.push({
              frame,
              intervalMs: start - state.lastRaf,
              stop: document.body?.dataset?.tourStop ?? null,
            });
          }
          state.lastRaf = start;
          if (Number.isFinite(frame) && frame !== state.lastFrame) {
            state.poseFrames.push(frame);
            state.lastFrame = frame;
          }
        }
        cb(ts);
      });
    };
    window.__simbiguityTourProbe = {
      start() {
        state.active = true;
        state.paused = false;
        state.lastRaf = null;
        state.lastFrame = null;
        state.poseFrames = [];
        state.samples = [];
      },
      pause() {
        state.paused = true;
        state.lastRaf = null;
      },
      resume() {
        state.lastRaf = null;
        state.paused = false;
      },
      snapshot() {
        return {
          poseFrames: [...state.poseFrames],
          samples: [...state.samples],
        };
      },
    };
  })();`;
}
