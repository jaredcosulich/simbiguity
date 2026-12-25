// Unit and acceptance tests for site/js/tour-player.js and site/js/tour-controller.js.

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  createDemoTourController,
  createTourPlayer,
  loadTourJson,
  readTourParams,
} from "./tour-player.js";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");

function makeFakeDoc() {
  return { body: { dataset: {} } };
}

function makeFakeTarget() {
  const listeners = new Map();
  return {
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, new Set());
      listeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      listeners.get(type)?.delete(fn);
    },
    dispatch(type, ev = {}) {
      for (const fn of [...(listeners.get(type) ?? [])]) fn(ev);
    },
    listenerCount(type) {
      return listeners.get(type)?.size ?? 0;
    },
  };
}

function makeFakeButton() {
  const target = makeFakeTarget();
  const attrs = new Map();
  return {
    ...target,
    textContent: "",
    setAttribute(k, v) {
      attrs.set(k, String(v));
    },
    getAttribute(k) {
      return attrs.get(k) ?? null;
    },
    contains(el) {
      return el === this;
    },
  };
}

function makeRecorder() {
  const items = [];
  return {
    push(value) {
      items.push(value);
    },
    values() {
      return items;
    },
  };
}

function makeLinearTour(poseCount, hz = 60, stops = []) {
  const poses = Array.from({ length: poseCount }, (_, i) => [i, 1.6, 0, i * 0.5, -5]);
  return { version: 1, slug: "test", kind: "walk", hash: "", hz, stops, poses };
}

describe("readTourParams", () => {
  // Returns null tourName and default time clock when no tour query parameter is present.
  it("defaults to null tourName and time clock for empty query", () => {
    assert.deepEqual(readTourParams(""), { tourName: null, clock: "time" });
    assert.deepEqual(readTourParams("?preset=noon"), { tourName: null, clock: "time" });
  });

  // Parses explicit tour name and frame or time clock values from URL search strings.
  it("parses tour name and frame or time clock modes", () => {
    assert.deepEqual(readTourParams("?tour=main&tourClock=frame"), {
      tourName: "main",
      clock: "frame",
    });
    assert.deepEqual(readTourParams("?tour=demo&tourClock=time"), {
      tourName: "demo",
      clock: "time",
    });
    assert.deepEqual(readTourParams("?tour=main&tourClock=invalid"), {
      tourName: "main",
      clock: "time",
    });
  });
});

describe("loadTourJson", () => {
  // Fetches and validates baked tour.json payloads and rejects bad status or empty poses.
  it("loads valid tour payloads and rejects HTTP errors or empty pose arrays", async () => {
    const sample = makeLinearTour(4);
    const data = await loadTourJson("./tour.json", async () => ({
      ok: true,
      status: 200,
      json: async () => sample,
    }));
    assert.equal(data.poses.length, 4);

    await assert.rejects(
      () => loadTourJson("./tour.json", null),
      /fetch is unavailable/,
    );
    await assert.rejects(
      () => loadTourJson("./missing.json", async () => ({ ok: false, status: 404 })),
      /failed to load tour/,
    );
    await assert.rejects(
      () => loadTourJson("./empty.json", async () => ({ ok: true, status: 200, json: async () => ({ poses: [] }) })),
      /contains no poses/,
    );
  });
});

describe("createTourPlayer", () => {
  // Required acceptance test: 100 ticks of arbitrary dt advance exactly 100 frames in frame-clock mode.
  it("tour_player_frame_clock_one_pose_per_frame", () => {
    const tour = makeLinearTour(150, 60, [{ name: "mid", firstFrame: 40, lastFrame: 50 }]);
    const doc = makeFakeDoc();
    const applied = makeRecorder();
    const stopsSeen = makeRecorder();
    const player = createTourPlayer({
      tour,
      clock: "frame",
      doc,
      applyPose: (pose, frame) => applied.push({ pose, frame }),
      onStop: (stop, frame) => stopsSeen.push({ name: stop.name, frame }),
    });

    const dts = [0, 0.001, 0.016, 0.25, 1.5, Number.NaN, -0.5];
    let prev = -1;
    for (let i = 0; i < 100; i++) {
      const idx = player.tick(dts[i % dts.length]);
      assert.equal(idx - prev, 1);
      prev = idx;
    }
    assert.equal(applied.values().length, 100);
    assert.equal(player.frame(), 99);
    assert.equal(doc.body.dataset.tourFrame, "99");
    assert.deepEqual(stopsSeen.values(), [{ name: "mid", frame: 50 }]);
  });

  // Required acceptance test: 24 s flagship tour finishes in 24.0 +- 0.05 s at 20 fps ticks.
  it("tour_player_time_clock_finishes_on_time", () => {
    const flagshipTour = JSON.parse(
      fs.readFileSync(path.join(REPO_ROOT, "site/demos/flagship-room/tour.json"), "utf8"),
    );
    const doc = makeFakeDoc();
    const stopsSeen = makeRecorder();
    let endInfo = null;
    const player = createTourPlayer({
      tour: flagshipTour,
      clock: "time",
      doc,
      applyPose: () => {},
      onStop: (stop) => stopsSeen.push(stop.name),
      onEnd: (info) => {
        endInfo = info;
      },
    });

    const dt = 1 / 20; // 20 fps ticks (0.05 s each)
    let ticks = 0;
    player.tick(0);
    while (player.isActive() && ticks < 2000) {
      player.tick(dt);
      ticks += 1;
    }

    assert.equal(player.isFinished(), true);
    assert.equal(doc.body.dataset.tourDone, "true");
    assert.ok(endInfo && !endInfo.cancelled);
    assert.ok(
      Math.abs(endInfo.elapsedSeconds - 24.0) <= 0.05,
      `expected flagship tour duration 24.0 +- 0.05 s, got ${endInfo.elapsedSeconds}`,
    );
    assert.deepEqual(stopsSeen.values(), [
      "noon-entry",
      "window-light",
      "curtain-close",
      "table-detail",
    ]);
  });

  // Required acceptance test: pointerdown cancels the tour, unbinds listeners, and preserves the last pose.
  it("tour_player_cancels_on_input", () => {
    const tour = makeLinearTour(120, 60);
    const doc = makeFakeDoc();
    const target = makeFakeTarget();
    const button = makeFakeButton();
    let endInfo = null;
    const player = createTourPlayer({
      tour,
      clock: "time",
      doc,
      applyPose: () => {},
      onEnd: (info) => {
        endInfo = info;
      },
    });

    player.bindCancelOnInput(target, { ignoreElement: button });
    assert.equal(target.listenerCount("pointerdown"), 1);
    player.tick(0);
    player.tick(0.05);
    const savedPose = player.lastPose();

    // Click on the toggle button itself must not cancel via global input listener.
    target.dispatch("pointerdown", { target: button });
    assert.equal(player.isActive(), true);

    // Any canvas/window pointerdown cancels immediately and keeps the last pose.
    target.dispatch("pointerdown", { target: {} });
    assert.equal(player.isActive(), false);
    assert.equal(player.isCancelled(), true);
    assert.deepEqual(player.lastPose(), savedPose);
    assert.equal(endInfo?.cancelled, true);
    assert.equal(target.listenerCount("pointerdown"), 0);
    assert.equal(doc.body.dataset.tourActive, "false");
  });

  // Cancels on keydown and wheel events and clamps large dt to MAX_FRAME.
  it("cancels on keydown and wheel and clamps oversized frame delta", () => {
    const tour = makeLinearTour(60, 60);
    const target = makeFakeTarget();
    const player = createTourPlayer({ tour, clock: "time", doc: makeFakeDoc(), applyPose: () => {} });
    player.bindCancelOnInput(target);
    player.tick(5.0); // Clamped to MAX_FRAME = 0.1 s -> frame 6
    assert.equal(player.frame(), 6);
    target.dispatch("keydown", {});
    assert.equal(player.isCancelled(), true);
    assert.equal(player.cancel(), false);

    const p2 = createTourPlayer({ tour, clock: "time", doc: makeFakeDoc(), applyPose: () => {} });
    p2.bindCancelOnInput(target);
    target.dispatch("wheel", {});
    assert.equal(p2.isCancelled(), true);
  });
});

describe("createDemoTourController", () => {
  // Required acceptance test: normal demo load issues zero tour fetches until play is pressed.
  it("tour_bytes_before_play", async () => {
    let fetchCount = 0;
    let bytesFetched = 0;
    const sample = makeLinearTour(3, 60);
    const serialized = JSON.stringify(sample);
    const button = makeFakeButton();
    const doc = makeFakeDoc();
    const rafQueue = [];

    const ctrl = createDemoTourController({
      tourUrl: "./tour.json",
      button,
      cancelTarget: makeFakeTarget(),
      doc,
      search: "",
      fetchImpl: async () => {
        fetchCount += 1;
        bytesFetched += serialized.length;
        return { ok: true, status: 200, json: async () => sample };
      },
      raf: (cb) => {
        rafQueue.push(cb);
        return rafQueue.length;
      },
      applyPose: () => {},
      renderFrame: () => {},
    });

    const autoRes = await ctrl.autoStartIfRequested();
    assert.equal(autoRes, null);
    assert.equal(ctrl.hasUrlTour(), false);
    assert.equal(fetchCount, 0);
    assert.equal(bytesFetched, 0);
    assert.equal(button.textContent, "Take the tour");

    // Pressing play fetches tour.json lazily once and caches it on replay.
    await ctrl.start({ clock: "frame" });
    assert.equal(fetchCount, 1);
    assert.equal(button.getAttribute("aria-pressed"), "true");
    assert.equal(button.textContent, "Stop tour");
    while (rafQueue.length > 0 && ctrl.isActive()) {
      await rafQueue.shift()(16);
    }
    assert.equal(ctrl.isActive(), false);
    assert.equal(button.textContent, "Take the tour");

    // Second play reuses cached tour without re-fetching.
    await ctrl.start({ clock: "frame" });
    assert.equal(fetchCount, 1);
    ctrl.stop();
    assert.equal(ctrl.isActive(), false);
  });

  // Auto-starts in frame-clock mode when ?tour=main&tourClock=frame is present in URL search.
  it("auto-starts in frame clock mode from URL query parameters", async () => {
    const sample = makeLinearTour(2, 60);
    const applied = [];
    const ctrl = createDemoTourController({
      tourUrl: "./tour.json",
      doc: makeFakeDoc(),
      search: "?tour=main&tourClock=frame",
      fetchImpl: async () => ({ ok: true, status: 200, json: async () => sample }),
      raf: () => 1,
      applyPose: (pose, frame) => applied.push({ pose, frame }),
      renderFrame: () => {},
    });
    assert.equal(ctrl.hasUrlTour(), true);
    assert.equal(ctrl.urlClock(), "frame");
    await ctrl.autoStartIfRequested();
    assert.equal(applied.length, 1);
    assert.equal(applied[0].frame, 0);
    ctrl.stop();
  });
});
