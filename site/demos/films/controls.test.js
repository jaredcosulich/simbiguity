import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  bindFilmControls,
  BUBBLE_STEP_DT,
  FOAM_STEP_DT,
  MESH_STEP_DT,
  stepDtForScene,
  syncSceneUi,
} from "./controls.js";
import { SCENE_INFO } from "./state.js";

function makeEl(extra = {}) {
  const listeners = new Map();
  const attrs = new Map();
  return {
    hidden: false,
    textContent: "",
    value: "",
    dataset: {},
    ...extra,
    setAttribute(k, v) {
      attrs.set(k, v);
    },
    getAttribute(k) {
      return attrs.get(k);
    },
    addEventListener(type, fn) {
      listeners.set(type, fn);
    },
    trigger(type) {
      listeners.get(type)?.();
    },
  };
}

function makeDoc() {
  const buttons = [
    makeEl({ dataset: { scene: "bubble" } }),
    makeEl({ dataset: { scene: "catenoid" } }),
  ];
  const byId = {
    "scene-caption": makeEl(),
    "bubble-controls": makeEl(),
    "catenoid-controls": makeEl(),
    ratio: makeEl({ value: "1.35" }),
    "ratio-out": makeEl(),
    evap: makeEl({ value: "12.0" }),
    "evap-out": makeEl(),
    "blow-fresh": makeEl(),
    "pop-bubble": makeEl(),
    "toggle-pause": makeEl(),
    "reset-view": makeEl(),
  };
  return {
    querySelectorAll: () => buttons,
    getElementById: (id) => byId[id] ?? null,
    buttons,
    byId,
  };
}

describe("stepDtForScene", () => {
  // Selects the dedicated live playback timestep for bubble, foam, and minimal-surface scenes.
  it("returns distinct timesteps per scene kind", () => {
    assert.equal(stepDtForScene("bubble"), BUBBLE_STEP_DT);
    assert.equal(stepDtForScene("foam"), FOAM_STEP_DT);
    assert.equal(stepDtForScene("catenoid"), MESH_STEP_DT);
    assert.equal(stepDtForScene("plateau"), MESH_STEP_DT);
  });
});

describe("syncSceneUi", () => {
  // Updates active button aria-pressed, captions, hidden panels, slider readouts, and pause label.
  it("synchronises panel visibility and labels from state", () => {
    const doc = makeDoc();
    syncSceneUi(doc, { scene: "catenoid", ratio: 1.25, evap: 4.5 }, true);
    assert.equal(doc.buttons[0].getAttribute("aria-pressed"), "false");
    assert.equal(doc.buttons[1].getAttribute("aria-pressed"), "true");
    assert.equal(doc.byId["scene-caption"].textContent, SCENE_INFO.catenoid.caption);
    assert.equal(doc.byId["bubble-controls"].hidden, true);
    assert.equal(doc.byId["catenoid-controls"].hidden, false);
    assert.equal(doc.byId["ratio-out"].textContent, "1.25");
    assert.equal(doc.byId["evap-out"].textContent, "4.5 nm/s");
    assert.equal(doc.byId["toggle-pause"].textContent, "Resume");
  });
});

function createCallRecorder() {
  const events = [];
  return {
    record: (...entry) => events.push(entry),
    snapshot: () => events.slice(),
  };
}

describe("bindFilmControls", () => {
  // Dispatches DOM clicks and slider inputs to each controller callback handler.
  it("wires scene buttons sliders and action buttons to handlers", () => {
    const doc = makeDoc();
    const rec = createCallRecorder();
    bindFilmControls(doc, {
      onSceneChange: (s) => rec.record("scene", s),
      onRatioInput: (r) => rec.record("ratio", r),
      onEvapInput: (v) => rec.record("evap", v),
      onBlowFresh: () => rec.record("blow"),
      onPopBubble: () => rec.record("pop"),
      onTogglePause: () => rec.record("pause"),
      onResetView: () => rec.record("reset"),
    });

    doc.buttons[1].trigger("click");
    doc.byId.ratio.trigger("input");
    doc.byId.evap.trigger("input");
    doc.byId["blow-fresh"].trigger("click");
    doc.byId["pop-bubble"].trigger("click");
    doc.byId["toggle-pause"].trigger("click");
    doc.byId["reset-view"].trigger("click");

    const observed = rec.snapshot();
    assert.deepEqual(observed, [
      ["scene", "catenoid"],
      ["ratio", 1.35],
      ["evap", 12],
      ["blow"],
      ["pop"],
      ["pause"],
      ["reset"],
    ]);
    assert.equal(doc.byId["ratio-out"].textContent, "1.35");
    assert.equal(doc.byId["evap-out"].textContent, "12.0 nm/s");
  });
});
