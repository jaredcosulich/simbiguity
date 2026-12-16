import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  applyWildfireTool,
  createWildfireController,
  warmupParamsFor,
} from "./controller.js";

function sampleSnapshot(timeS = 120) {
  return {
    readouts: {
      timeS,
      peakSpreadRateMs: 0.6,
      peakIntensityKwM: 820,
      peakFlameLengthM: 1.7,
      affectedAreaHa: 1.1,
      burningCells: 12,
      burnedCells: 30,
      aspectRatio: 1.9,
      windSpeedMs: 7.5,
      midflameWindMs: 3.1,
      deadMoisturePct: 6,
      spotIgnitions: 0,
    },
  };
}

describe("warmupParamsFor", () => {
  // warmupParamsFor uses explicit hash time t when present and switches to 4s steps above 600s
  it("computes short and long warm-up step counts", () => {
    assert.deepEqual(warmupParamsFor({ t: 0 }, { warmDefaultS: 160 }), {
      warmS: 160,
      stepDt: 1.0,
      warmSteps: 160,
    });
    assert.deepEqual(warmupParamsFor({ t: 2400 }, {}), {
      warmS: 2400,
      stepDt: 4.0,
      warmSteps: 600,
    });
    assert.deepEqual(warmupParamsFor({ t: 0 }, {}), {
      warmS: 120,
      stepDt: 1.0,
      warmSteps: 120,
    });
  });
});

describe("applyWildfireTool", () => {
  // applyWildfireTool dispatches ignite, firebreak, and water actions and ignores unknown tools
  it("dispatches terrain tool interventions to the bridge API", () => {
    const api = {
      ignite: (x, z) => ({ action: "ignite", x, z, ...sampleSnapshot(10) }),
      cutFirebreak: (x0, z0, x1, z1, hw) => ({
        action: "firebreak",
        x0,
        z0,
        x1,
        z1,
        hw,
        ...sampleSnapshot(20),
      }),
      dropWater: (x, z, r, b) => ({ action: "water", x, z, r, b, ...sampleSnapshot(30) }),
    };
    const ig = applyWildfireTool(api, "ignite", { xM: 10, zM: 20 }, { xM: 10, zM: 20 });
    const fb = applyWildfireTool(api, "firebreak", { xM: 40, zM: 50 }, { xM: 10, zM: 20 });
    const wt = applyWildfireTool(api, "water", { xM: 30, zM: 40 }, { xM: 30, zM: 40 });
    assert.equal(ig.action, "ignite");
    assert.equal(ig.x, 10);
    assert.equal(ig.z, 20);
    assert.equal(fb.action, "firebreak");
    assert.equal(fb.x0, 10);
    assert.equal(fb.x1, 40);
    assert.equal(fb.hw, 6.0);
    assert.equal(wt.action, "water");
    assert.equal(wt.r, 16.0);
    assert.equal(wt.b, 0.35);
    assert.equal(applyWildfireTool(api, "orbit", { xM: 0, zM: 0 }, { xM: 0, zM: 0 }), null);
  });
});

describe("createWildfireController", () => {
  // createWildfireController builds presets, steps animation frames, handles controls, and applies tools
  it("drives preset rebuilds, frame stepping, control updates, and tool interventions", () => {
    const calls = [];
    const api = {
      createScene: (s) => (calls.push(["create", s.preset]), sampleSnapshot(0)),
      step: (n, dt) => (calls.push(["step", n, dt]), sampleSnapshot(n * dt)),
      setWind: (sp, dir) => (calls.push(["wind", sp, dir]), sampleSnapshot()),
      setMoisture: (m) => (calls.push(["moisture", m]), sampleSnapshot()),
      ignite: (x, z) => (calls.push(["ignite", x, z]), sampleSnapshot()),
    };
    const viewport = {
      resets: 0,
      renders: 0,
      reset() {
        this.resets += 1;
      },
      render() {
        this.renders += 1;
      },
    };
    const doc = { body: { dataset: {} } };
    const win = {
      devicePixelRatio: 1,
      location: { hash: "#preset=hillside&t=200&play=1" },
      history: { replaceState: (_s, _t, h) => calls.push(["hash", h]) },
    };
    const controller = createWildfireController({
      api,
      viewport,
      tabs: { show: (p) => calls.push(["tab", p]) },
      sceneCopy: { show: (p) => calls.push(["copy", p]) },
      readouts: { show: () => calls.push(["readouts"]) },
      doc,
      win,
      perf: { now: () => 10 },
    });
    controller.attachControls({ sync: () => {} });

    controller.build();
    assert.equal(doc.body.dataset.ready, "true");
    assert.equal(viewport.resets, 1);
    assert.equal(viewport.renders, 1);

    controller.controlHandlers.onTool("ignite");
    assert.equal(controller.getTool(), "ignite");
    controller.applyTool("ignite", { xM: 80, zM: 90 }, { xM: 80, zM: 90 });

    controller.controlHandlers.onWindSpeed(10);
    controller.controlHandlers.onMoisture(0.09);
    controller.frame(0);
    controller.frame(100);

    controller.controlHandlers.onTogglePlay();
    assert.equal(controller.getState().play, false);

    controller.selectPreset("firebreak-breach");
    assert.equal(controller.getState().preset, "firebreak-breach");
    assert.equal(viewport.resets, 2);
  });
});
