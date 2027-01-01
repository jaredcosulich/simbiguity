import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  bindHouseControls,
  bindWalkLookInput,
  createExposureLoop,
  HOUSE_EXPOSURE_REDRAW_EV,
  LOOK_DEG_PER_PX,
  syncHouseUi,
  wireHouseInteractions,
} from "./controls.js";
import { FEATURE_DOOR, START } from "./state.js";

function makeEl(dataset = {}) {
  const listeners = new Map();
  return {
    dataset,
    attrs: {},
    textContent: "",
    hidden: false,
    tabIndex: -1,
    focused: false,
    captured: [],
    setAttribute(k, v) { this.attrs[k] = v; },
    addEventListener(type, fn) {
      const list = listeners.get(type) ?? [];
      list.push(fn);
      listeners.set(type, list);
    },
    emit(type, ev = {}) {
      for (const fn of listeners.get(type) ?? []) fn(ev);
    },
    focus() { this.focused = true; },
    setPointerCapture(id) { this.captured.push(id); },
  };
}

function fakeHouseDoc() {
  const els = {
    "r-rooms": makeEl(), "r-objects": makeEl(), "r-portals": makeEl(),
    "r-lights": makeEl(), "r-room": makeEl(), "r-here": makeEl(),
    "r-lod": makeEl(), "r-ms": makeEl(), "r-scale": makeEl(), "r-focus": makeEl(),
    crosshair: makeEl(), af: makeEl(), door: makeEl(), bob: makeEl(), reset: makeEl(),
  };
  const views = [makeEl({ view: "walk" }), makeEl({ view: "map" })];
  const textures = [makeEl({ textures: "scanned" }), makeEl({ textures: "legacy" })];
  const seeds = [makeEl({ seed: "101" }), makeEl({ seed: "202" })];
  return {
    els,
    views,
    textures,
    seeds,
    doc: {
      getElementById: (id) => els[id] ?? null,
      querySelectorAll: (q) => (
        q === "[data-view]" ? views : q === "[data-textures]" ? textures : q === "[data-seed]" ? seeds : []
      ),
    },
  };
}

describe("syncHouseUi", () => {
  // Syncs readouts, scale, focus distance, crosshair visibility, and toggle button states.
  it("writes readouts focus distance and aria-pressed states", () => {
    const { doc, els, views, textures, seeds } = fakeHouseDoc();
    const view = {
      readouts: () => ({
        roomsDrawn: 3, rooms: 10, objectsDrawn: 40, objects: 200, portals: 2,
        lightsInFrame: 3, lights: 10, room: 1, lightsHere: 2, doorsClosed: 1,
        reducedDetail: 4, lodObjects: 30,
      }),
      focusM: () => 2.75,
    };
    const state = { at: { ...START }, map: false, closed: [FEATURE_DOOR], bob: true, af: true, textures: "legacy", seed: 202 };
    syncHouseUi(doc, view, state, [1.5], 0.85);
    assert.equal(els["r-rooms"].textContent, "3 of 10");
    assert.equal(els["r-scale"].textContent, "85 %");
    assert.equal(els["r-focus"].textContent, "2.8 m (f/1.8)");
    assert.equal(els.crosshair.hidden, false);
    assert.equal(els.af.attrs["aria-pressed"], "true");
    assert.equal(els.door.textContent, "Open the door to room 3");
    assert.equal(els.door.attrs["aria-pressed"], "true");
    assert.equal(els.bob.attrs["aria-pressed"], "true");
    assert.deepEqual(views.map((v) => v.attrs["aria-pressed"]), ["true", "false"]);
    assert.deepEqual(textures.map((t) => t.attrs["aria-pressed"]), ["false", "true"]);
    assert.deepEqual(seeds.map((s) => s.attrs["aria-pressed"]), ["false", "true"]);
  });

  // Hides the crosshair in map mode or when shallow autofocus is off.
  it("hides crosshair in map view or without autofocus", () => {
    const { doc, els } = fakeHouseDoc();
    const view = {
      readouts: () => ({
        roomsDrawn: 1, rooms: 10, objectsDrawn: 10, objects: 200, portals: 0,
        lightsInFrame: 1, lights: 10, room: 1, lightsHere: 1, doorsClosed: 0,
        reducedDetail: 0, lodObjects: 30,
      }),
      focusM: () => Number.NaN,
    };
    syncHouseUi(doc, view, { at: { ...START }, map: true, closed: [], bob: false, af: true }, [], 1);
    assert.equal(els.crosshair.hidden, true);
    assert.equal(els["r-focus"].textContent, "–");
  });
});

describe("bindHouseControls", () => {
  // Routes button clicks to the corresponding callbacks.
  it("dispatches door view bob af seed and reset callbacks", () => {
    const { doc, els, views, textures, seeds } = fakeHouseDoc();
    let calls = [];
    const record = (entry) => {
      calls = calls.concat([entry]);
    };
    bindHouseControls(doc, {
      onDoor: () => record("door"),
      onView: (map) => record(["view", map]),
      onBob: () => record("bob"),
      onAf: () => record("af"),
      onTextures: (m) => record(["textures", m]),
      onSeed: (s) => record(["seed", s]),
      onReset: () => record("reset"),
    });
    els.door.emit("click");
    views[0].emit("click");
    views[1].emit("click");
    textures[1].emit("click");
    textures[0].emit("click");
    seeds[1].emit("click");
    els.bob.emit("click");
    els.af.emit("click");
    els.reset.emit("click");
    assert.deepEqual(calls, [
      "door", ["view", false], ["view", true], ["textures", "legacy"], ["textures", "scanned"], ["seed", 202], "bob", "af", "reset",
    ]);
  });
});

describe("bindWalkLookInput", () => {
  // Steps walk and look via keyboard frames and pointer drag, remembering pose when done.
  it("walks on held keys and looks on pointer drag", () => {
    const canvas = makeEl();
    let events = [];
    const view = {
      look: (y, p) => { events = events.concat([["look", y, p]]); },
      walk: (f, s) => { events = events.concat([["walk", f, s]]); },
    };
    const frames = [];
    bindWalkLookInput(canvas, view, {
      draw: () => { events = events.concat([["draw"]]); },
      remember: () => { events = events.concat([["remember"]]); },
      requestFrame: (cb) => frames.push(cb),
    });
    assert.equal(canvas.tabIndex, 0);

    // Unrelated key is ignored.
    let prevented = false;
    canvas.emit("keydown", { code: "KeyQ", preventDefault: () => { prevented = true; } });
    assert.equal(prevented, false);
    assert.equal(frames.length, 0);

    // Holding KeyW schedules an animation frame and walks, then releasing remembers pose.
    canvas.emit("keydown", { code: "KeyW", preventDefault: () => { prevented = true; } });
    assert.equal(prevented, true);
    assert.equal(frames.length, 1);
    frames.shift()(100);
    assert.ok(events.some(([k]) => k === "walk"));
    assert.ok(events.some(([k]) => k === "draw"));
    canvas.emit("keyup", { code: "KeyW" });
    frames.shift()(116);
    assert.equal(events.at(-1)[0], "remember");

    // Pointer drag turns the camera and remembers on pointerup.
    events = [];
    canvas.emit("pointerdown", { clientX: 100, clientY: 50, pointerId: 3, pointerType: "mouse" });
    assert.equal(canvas.focused, true);
    assert.deepEqual(canvas.captured, [3]);
    canvas.emit("pointermove", { clientX: 120, clientY: 40, pointerType: "mouse" });
    assert.deepEqual(events[0], ["look", -20 * LOOK_DEG_PER_PX, 10 * LOOK_DEG_PER_PX]);
    assert.deepEqual(events[1], ["draw"]);
    canvas.emit("pointerup", { pointerType: "mouse" });
    assert.deepEqual(events[2], ["remember"]);

    // Touch pointers are ignored here because bindTouchWalk owns them.
    events = [];
    canvas.emit("pointerdown", { clientX: 100, clientY: 50, pointerId: 9, pointerType: "touch" });
    canvas.emit("pointermove", { clientX: 140, clientY: 40, pointerType: "touch" });
    assert.equal(events.length, 0);
  });

  // Steps walking from getTouchVector when no keys are held.
  it("steps movement from analog touch vector", () => {
    const canvas = makeEl();
    let walks = [];
    const frames = [];
    const touch = { forward: 0.5, strafe: -0.25 };
    const ctrl = bindWalkLookInput(
      canvas,
      { look: () => {}, walk: (f, s) => { walks = walks.concat([[f, s]]); } },
      {
        draw: () => {},
        remember: () => {},
        getTouchVector: () => touch,
        requestFrame: (cb) => frames.push(cb),
      },
    );
    ctrl.kick();
    frames.shift()(100);
    assert.equal(walks.length, 1);
    assert.ok(walks[0][0] > 0);
    assert.ok(walks[0][1] < 0);
  });
});

describe("wireHouseInteractions", () => {
  // Wires panel buttons, touch controls, resize observer, and hashchange updates through one helper.
  it("wires house controls touch walk resize observer and hashchange", () => {
    const { doc, els } = fakeHouseDoc();
    const canvas = makeEl();
    canvas.clientWidth = 390;
    canvas.clientHeight = 844;
    canvas.width = 100;
    canvas.height = 100;
    canvas.getBoundingClientRect = () => ({ left: 0, top: 0, width: 390, height: 844 });
    const winListeners = new Map();
    const win = {
      location: { hash: "#seed=101", search: "" },
      matchMedia: () => ({ matches: false }),
      addEventListener(type, fn) { winListeners.set(type, fn); },
    };
    let state = { at: { ...START }, map: false, closed: [], bob: false, af: false, seed: 101 };
    let redraws = 0;
    let applied = 0;
    let goPatches = [];
    let observedCb = null;
    class FakeResizeObserver {
      constructor(cb) { observedCb = cb; }
      observe() {}
    }
    wireHouseInteractions({
      doc,
      win,
      canvas,
      viewProxy: { look: () => {}, walk: () => {}, readouts: () => ({ ev100: 4 }) },
      tierInfo: { tier: "phone", settings: { dprCap: 1.5, maxTextureMip: 512 } },
      pacer: { scale: 0.75 },
      surfaces: {
        getOptions: () => ({ textures: "scanned", maxMip: 512, slowTex: 0 }),
        setOptions: () => {},
        applyMode: () => {},
      },
      defaultMaxMip: 512,
      getEffectiveDpr: () => 1.5,
      getState: () => state,
      setState: (next) => { state = next; },
      writeHash: () => {},
      apply: () => { applied += 1; },
      remember: () => {},
      go: (p) => { goPatches = goPatches.concat([p]); },
      rebuildForSeed: () => {},
      draw: () => {},
      requestRedraw: () => { redraws += 1; },
      kickExposureLoop: () => {},
      ResizeObserverImpl: FakeResizeObserver,
    });

    els.bob.emit("click");
    assert.deepEqual(goPatches, [{ bob: true }]);
    observedCb();
    assert.equal(redraws, 1);
    winListeners.get("hashchange")();
    assert.equal(applied, 1);
  });

  // Invokes onMotionEnd after pointer drag release, reset click, and hashchange so progressive GI settle restarts.
  it("invokes onMotionEnd after drag release reset and hashchange", async () => {
    const { doc, els } = fakeHouseDoc();
    const canvas = makeEl();
    canvas.clientWidth = 390;
    canvas.clientHeight = 844;
    canvas.width = 390;
    canvas.height = 844;
    canvas.getBoundingClientRect = () => ({ left: 0, top: 0, width: 390, height: 844 });
    const winListeners = new Map();
    const win = {
      location: { hash: "#seed=101", search: "" },
      matchMedia: () => ({ matches: false }),
      addEventListener(type, fn) { winListeners.set(type, fn); },
    };
    let state = { at: { x: 9, z: -2, yaw: 12, pitch: 4 }, map: false, closed: [], bob: false, af: false, seed: 101 };
    let motionEndCount = 0;
    let motionCount = 0;
    let drawCount = 0;
    let redrawCount = 0;
    let rememberCount = 0;
    wireHouseInteractions({
      doc,
      win,
      canvas,
      viewProxy: { look: () => {}, walk: () => {}, readouts: () => ({ ev100: 4 }) },
      tierInfo: { tier: "desktop", settings: { dprCap: 2, maxTextureMip: 2048 } },
      pacer: { scale: 1 },
      surfaces: {
        getOptions: () => ({ textures: "scanned", maxMip: 2048, slowTex: 0 }),
        setOptions: () => {},
        applyMode: () => {},
      },
      defaultMaxMip: 2048,
      getEffectiveDpr: () => 1,
      getState: () => state,
      setState: (next) => { state = next; },
      writeHash: () => {},
      apply: () => {},
      remember: () => { rememberCount += 1; },
      go: () => {},
      rebuildForSeed: () => {},
      draw: async () => { drawCount += 1; },
      requestRedraw: () => { redrawCount += 1; },
      kickExposureLoop: () => {},
      onMotion: () => { motionCount += 1; },
      onMotionEnd: () => { motionEndCount += 1; },
      ResizeObserverImpl: null,
    });

    canvas.emit("pointerdown", { clientX: 10, clientY: 10, pointerId: 1, pointerType: "mouse" });
    canvas.emit("pointerup", { pointerType: "mouse" });
    assert.equal(motionCount, 1);
    assert.equal(rememberCount, 1);
    assert.equal(motionEndCount, 1);

    els.reset.emit("click");
    await new Promise((r) => setTimeout(r, 0));
    assert.deepEqual(state.at, START);
    assert.equal(motionCount, 2);
    assert.equal(drawCount, 1);
    assert.equal(motionEndCount, 2);

    winListeners.get("hashchange")();
    assert.equal(motionCount, 3);
    assert.equal(redrawCount, 1);
    assert.equal(motionEndCount, 3);
  });
});

describe("createExposureLoop", () => {
  // Steps auto-exposure without triggering expensive WebGL redraws until EV drifts by at least 0.02 stops.
  it("gates software WebGL redraws by EV drift threshold and stops when settled", () => {
    let ev100 = 2.0;
    let delta = 0.008;
    let steps = 0;
    const draws = [];
    const frames = [];
    const view = {
      stepExposure() {
        steps += 1;
        ev100 += delta;
      },
      readouts: () => ({ ev100 }),
    };
    const loop = createExposureLoop(view, (ms) => draws.push(ms), {
      now: () => 100,
      requestFrame: (cb) => frames.push(cb),
    });
    loop.kick();
    assert.equal(loop.isRunning(), true);
    assert.equal(frames.length, 1);

    // First two frames accumulate 0.016 EV (< 0.02): steps run, zero redraws yet.
    frames.shift()(120);
    frames.shift()(140);
    assert.equal(steps, 2);
    assert.equal(draws.length, 0);

    // Third frame crosses HOUSE_EXPOSURE_REDRAW_EV (0.024 >= 0.02): triggers one redraw.
    frames.shift()(160);
    assert.equal(draws.length, 1);
    assert.ok(HOUSE_EXPOSURE_REDRAW_EV > 0);

    // Once EV change drops below settle threshold, loop stops rescheduling.
    delta = 1e-4;
    frames.shift()(180);
    assert.equal(frames.length, 0);
    assert.equal(loop.isRunning(), false);
  });
});
