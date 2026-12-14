import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  bindSpatialCanvasBrush,
  createSpatialController,
} from "./spatial-controller.js";
import { spatialControlView } from "./spatial-controls.js";
import { clientToLandscapeUv } from "./spatial-map.js";
import { defaultSceneState, hashFromState } from "./state.js";

describe("createSpatialController", () => {
  // Preset switches, sliders, stochastic toggle, stepping, and play pause timers update state and sim cleanly.
  it("drives spatial presets sliders stochastic toggle stepping and play pause lifecycle", () => {
    const attrs = new Map();
    const playBtn = {
      textContent: "Play waves",
      setAttribute: (k, v) => attrs.set(k, v),
      getAttribute: (k) => attrs.get(k),
    };
    const doc = {
      getElementById: (id) => (id === "spatial-play" ? playBtn : null),
    };

    const state = defaultSceneState("spatial");
    const sim = {
      totalDt: 0,
      stepCount: 0,
      step(dt) {
        this.totalDt += dt;
        this.stepCount += 1;
      },
    };
    const spy = { applied: 0, synced: 0, drawn: 0, lastHash: "", cleared: 0 };
    let intervalCb = null;

    const ctrl = createSpatialController(doc, {
      getState: () => state,
      getSim: () => sim,
      applyStateToSim: () => {
        spy.applied += 1;
      },
      syncOnly: () => {
        spy.synced += 1;
      },
      draw: () => {
        spy.drawn += 1;
      },
      replaceHash: (h) => {
        spy.lastHash = h;
      },
      setIntervalFn: (fn) => {
        intervalCb = fn;
        return 7;
      },
      clearIntervalFn: () => {
        spy.cleared += 1;
        intervalCb = null;
      },
    });

    ctrl.handlers.onSpatialPreset("migration");
    assert.equal(state.spatialPreset, "migration");
    assert.equal(state.advection, 2.2);
    assert.equal(spy.lastHash, hashFromState(state));
    assert.equal(spy.applied, 1);

    ctrl.handlers.onSpatialTool("refuge");
    assert.equal(spatialControlView(state).spatialTools.refuge, true);
    assert.equal(spy.synced, 1);

    ctrl.handlers.onSpatialDiffusion(0.4);
    ctrl.handlers.onSpatialAdvection(1.5);
    assert.equal(spatialControlView(state).diffusionText, "0.40");
    assert.equal(spatialControlView(state).advectionText, "1.50");

    ctrl.handlers.onSpatialStochastic();
    assert.equal(spatialControlView(state).stochasticPressed, true);
    assert.equal(spy.lastHash, hashFromState(state));

    ctrl.handlers.onSpatialStep();
    assert.equal(sim.stepCount, 1);
    assert.ok(Math.abs(sim.totalDt - 0.6) < 1e-9);
    assert.equal(spy.drawn, 1);

    ctrl.handlers.onSpatialTogglePlay();
    assert.equal(playBtn.getAttribute("aria-pressed"), "true");
    assert.equal(playBtn.textContent, "Pause waves");
    intervalCb();
    assert.equal(sim.stepCount, 2);
    assert.ok(Math.abs(sim.totalDt - 0.95) < 1e-9);
    assert.equal(spy.drawn, 2);

    ctrl.handlers.onSpatialTogglePlay();
    assert.equal(spy.cleared, 1);
    assert.equal(playBtn.getAttribute("aria-pressed"), "false");
    assert.equal(playBtn.textContent, "Play waves");

    ctrl.handlers.onSpatialReset();
    assert.equal(spy.applied, 5);
  });
});

describe("bindSpatialCanvasBrush", () => {
  // Pointerdown and pointermove invoke spatialAction while pointerup halts painting.
  it("applies brush actions during pointer drag and stops on pointerup", () => {
    const listeners = new Map();
    const rect = { left: 0, top: 0, width: 100, height: 100 };
    const canvas = {
      addEventListener: (ev, fn) => listeners.set(ev, fn),
      getBoundingClientRect: () => rect,
      setPointerCapture: () => {},
    };
    const state = { ...defaultSceneState("spatial"), spatialTool: "foxes" };
    const sim = {
      count: 0,
      lastTool: "",
      lastU: -1,
      lastV: -1,
      lastR: -1,
      spatialAction(tool, u, v, r) {
        this.count += 1;
        this.lastTool = tool;
        this.lastU = u;
        this.lastV = v;
        this.lastR = r;
      },
    };
    const spy = { draws: 0 };

    bindSpatialCanvasBrush(canvas, {
      getState: () => state,
      getSim: () => sim,
      draw: () => {
        spy.draws += 1;
      },
    });

    listeners.get("pointermove")({ clientX: 50, clientY: 50 });
    assert.equal(sim.count, 0);

    listeners.get("pointerdown")({ clientX: 25, clientY: 25, pointerId: 1 });
    const uv1 = clientToLandscapeUv(25, 25, rect);
    assert.equal(sim.lastTool, "foxes");
    assert.equal(sim.lastU, uv1.u);
    assert.equal(sim.lastV, uv1.v);

    listeners.get("pointermove")({ clientX: 75, clientY: 75 });
    const uv2 = clientToLandscapeUv(75, 75, rect);
    assert.equal(sim.lastU, uv2.u);
    assert.equal(sim.lastV, uv2.v);
    assert.equal(sim.lastR, 0.1);

    listeners.get("pointerup")({});
    listeners.get("pointermove")({ clientX: 50, clientY: 50 });

    assert.equal(sim.count, 2);
    assert.equal(spy.draws, 2);
  });

  // Null canvas input is ignored safely without throwing.
  it("handles null canvas without throwing", () => {
    assert.doesNotThrow(() => bindSpatialCanvasBrush(null, {}));
  });
});
