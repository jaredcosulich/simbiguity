import assert from "node:assert/strict";
import { describe, test } from "node:test";

import { bindControls, syncControls, syncInputs } from "./controls.js";
import { stateFromHash } from "./state.js";

function makeFakeElement(extra = {}) {
  const attrs = new Map();
  const listeners = new Map();
  return {
    value: "",
    textContent: "",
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

function makeControlDoc() {
  const presetBtns = ["plunging", "spilling", "rip", "longshore"].map((slug) =>
    makeFakeElement({ dataset: { preset: slug } }),
  );
  const byId = new Map([
    ["preset-caption", makeFakeElement()],
    ["toggle-pause", makeFakeElement()],
    ["drop-dye", makeFakeElement()],
    ["clear-dye", makeFakeElement()],
    ["reset-view", makeFakeElement()],
    ["height", makeFakeElement({ value: "1.90" })],
    ["height-out", makeFakeElement()],
    ["period", makeFakeElement({ value: "11.0" })],
    ["period-out", makeFakeElement()],
    ["angle", makeFakeElement({ value: "18" })],
    ["angle-out", makeFakeElement()],
    ["slope", makeFakeElement({ value: "0.095" })],
    ["slope-out", makeFakeElement()],
    ["hour", makeFakeElement({ value: "16.5" })],
    ["hour-out", makeFakeElement()],
  ]);
  return {
    presetBtns,
    byId,
    querySelectorAll: (sel) => (sel === "[data-preset]" ? presetBtns : []),
    getElementById: (id) => byId.get(id) ?? null,
  };
}

describe("syncControls", () => {
  // Verifies syncControls updates active aria-pressed flags, caption text, and pause button label
  test("sets active preset button aria-pressed, caption, and pause label", () => {
    const doc = makeControlDoc();
    const state = stateFromHash("#preset=rip");

    syncControls(doc, state, true);
    assert.equal(doc.presetBtns[2].getAttribute("aria-pressed"), "true");
    assert.equal(doc.presetBtns[0].getAttribute("aria-pressed"), "false");
    assert.ok(doc.byId.get("preset-caption").textContent.includes("rip jet"));
    assert.equal(doc.byId.get("toggle-pause").textContent, "Resume surf");
    assert.equal(doc.byId.get("toggle-pause").getAttribute("aria-pressed"), "true");

    syncControls(doc, state, false);
    assert.equal(doc.byId.get("toggle-pause").textContent, "Pause surf");
    assert.equal(doc.byId.get("toggle-pause").getAttribute("aria-pressed"), "false");
  });
});

describe("syncInputs", () => {
  // Verifies syncInputs updates all five slider values and formatted numeric outputs
  test("writes formatted slider values and output units for all five parameters", () => {
    const doc = makeControlDoc();
    const state = stateFromHash("#preset=plunging");
    syncInputs(doc, state);

    assert.equal(doc.byId.get("height").value, "1.75");
    assert.equal(doc.byId.get("height-out").textContent, "1.75 m");
    assert.equal(doc.byId.get("period-out").textContent, "8.5 s");
    assert.equal(doc.byId.get("angle-out").textContent, "8°");
    assert.equal(doc.byId.get("slope-out").textContent, "0.105");
    assert.equal(doc.byId.get("hour-out").textContent, "17:33");
  });
});

describe("bindControls", () => {
  // Verifies bindControls wires preset buttons, range sliders, and dye/playback buttons to handler callbacks
  test("wires preset, slider, dye, pause, and reset DOM events to handlers", () => {
    const doc = makeControlDoc();
    const record = {
      preset: null,
      params: {},
      dyeDrops: 0,
      dyeClears: 0,
      pauseToggles: 0,
      resets: 0,
    };
    bindControls(doc, {
      onPreset: (p) => {
        record.preset = p;
      },
      onParam: (k, v) => {
        record.params[k] = v;
      },
      onDropDye: () => {
        record.dyeDrops += 1;
      },
      onClearDye: () => {
        record.dyeClears += 1;
      },
      onTogglePause: () => {
        record.pauseToggles += 1;
      },
      onReset: () => {
        record.resets += 1;
      },
    });

    doc.presetBtns[1].trigger("click");
    doc.byId.get("height").trigger("input");
    doc.byId.get("angle").trigger("input");
    doc.byId.get("drop-dye").trigger("click");
    doc.byId.get("clear-dye").trigger("click");
    doc.byId.get("toggle-pause").trigger("click");
    doc.byId.get("reset-view").trigger("click");

    assert.equal(record.preset, "spilling");
    assert.equal(record.params.height, 1.9);
    assert.equal(record.params.angle, 18);
    assert.equal(record.dyeDrops, 1);
    assert.equal(record.dyeClears, 1);
    assert.equal(record.pauseToggles, 1);
    assert.equal(record.resets, 1);
  });
});
