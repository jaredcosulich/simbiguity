import assert from "node:assert/strict";
import { beforeEach, describe, it } from "node:test";

import { copyForPreset } from "../copy.js";
import { canvasEventToWorld, CanvasTools } from "./canvas-tools.js";
import { Controls } from "./controls.js";
import { ReadoutsPanel } from "./readouts-panel.js";
import { SceneCopy } from "./scene-copy.js";
import { Tabs } from "./tabs.js";

function fakeElement(extra = {}) {
  const attrs = {};
  const listeners = {};
  return {
    textContent: "",
    value: "",
    hidden: false,
    dataset: {},
    attrs,
    listeners,
    setAttribute(k, v) {
      attrs[k] = v;
    },
    addEventListener(type, fn) {
      (listeners[type] ??= []).push(fn);
    },
    fire(type, event = {}) {
      for (const fn of listeners[type] ?? []) fn(event);
    },
    ...extra,
  };
}

function fakeDocument() {
  const ids = {};
  const tabs = [
    "landscape",
    "flat-grass",
    "wind-ellipse",
    "hillside",
    "firebreak-hold",
    "firebreak-breach",
  ].map((preset) => fakeElement({ dataset: { preset } }));
  const tools = ["ignite", "firebreak", "water"].map((tool) =>
    fakeElement({ dataset: { tool } }),
  );
  return {
    ids,
    tabs,
    tools,
    getElementById(id) {
      return id.startsWith("missing") ? null : (ids[id] ??= fakeElement());
    },
    querySelectorAll(selector) {
      if (selector === ".tabs [data-preset]") return tabs;
      if (selector === ".tools [data-tool]") return tools;
      return [];
    },
  };
}

function createRecorder() {
  const entries = [];
  return {
    record(value) {
      entries.push(value);
    },
    entries() {
      return entries.slice();
    },
  };
}

let doc;
beforeEach(() => {
  doc = fakeDocument();
  globalThis.document = doc;
});

describe("Wildfire Tabs", () => {
  // Clicking a preset tab invokes onSelect and show updates aria-selected across all tabs
  it("selects clicked tab and updates aria-selected", () => {
    const picked = createRecorder();
    const tabs = new Tabs((preset) => picked.record(preset));
    doc.tabs[2].fire("click");
    assert.deepEqual(picked.entries(), ["wind-ellipse"]);
    tabs.show("hillside");
    assert.deepEqual(
      doc.tabs.map((t) => t.attrs["aria-selected"]),
      ["false", "false", "false", "true", "false", "false"],
    );
  });
});

describe("Wildfire SceneCopy", () => {
  // SceneCopy renders the active preset title, blurb, caption, and toggles fuel selector visibility
  it("shows active preset text and toggles fuel override visibility", () => {
    const copy = new SceneCopy();
    copy.show("landscape");
    assert.equal(doc.ids.title.textContent, copyForPreset("landscape").title);
    assert.equal(doc.ids.blurb.textContent, copyForPreset("landscape").blurb);
    assert.equal(doc.ids["fuel-wrap"].hidden, true);

    copy.show("flat-grass");
    assert.equal(doc.ids["fuel-wrap"].hidden, false);
  });
});

describe("Wildfire Controls", () => {
  // Controls dispatches every user interaction and syncs button labels and slider values
  it("dispatches control events and syncs UI values", () => {
    const events = createRecorder();
    const controls = new Controls({
      onTool: (tool) => events.record(["tool", tool]),
      onTogglePlay: () => events.record("play"),
      onRestart: () => events.record("restart"),
      onToggleWind: () => events.record("wind-toggle"),
      onWindSpeed: (v) => events.record(["wind-speed", v]),
      onWindDir: (v) => events.record(["wind-dir", v]),
      onMoisture: (v) => events.record(["moisture", v]),
      onFuel: (v) => events.record(["fuel", v]),
    });

    controls.sync(
      { play: true, showWind: true, windSpeed: 7.5, windDir: 270, moisture: 0.06, fuel: 1 },
      "firebreak",
    );
    assert.equal(doc.tools[1].attrs["aria-pressed"], "true");
    assert.equal(doc.ids["play-pause"].textContent, "Pause");
    assert.equal(doc.ids["toggle-wind"].textContent, "Hide wind");
    assert.equal(doc.ids["wind-speed-val"].textContent, "7.5 m/s");
    assert.equal(doc.ids["wind-dir-val"].textContent, "270° (W)");
    assert.equal(doc.ids["moisture-val"].textContent, "6%");

    doc.tools[2].fire("click");
    doc.ids["play-pause"].fire("click");
    doc.ids.restart.fire("click");
    doc.ids["toggle-wind"].fire("click");
    doc.ids["wind-speed"].value = "11";
    doc.ids["wind-speed"].fire("input");
    doc.ids["wind-dir"].value = "180";
    doc.ids["wind-dir"].fire("input");
    doc.ids.moisture.value = "9";
    doc.ids.moisture.fire("input");
    doc.ids["fuel-model"].value = "4";
    doc.ids["fuel-model"].fire("change");

    assert.deepEqual(events.entries(), [
      ["tool", "water"],
      "play",
      "restart",
      "wind-toggle",
      ["wind-speed", 11],
      ["wind-dir", 180],
      ["moisture", 0.09],
      ["fuel", 4],
    ]);
  });
});

describe("Wildfire ReadoutsPanel", () => {
  // ReadoutsPanel populates every matching r-<key> element cleanly
  it("writes readout values into matching DOM elements", () => {
    const panel = new ReadoutsPanel();
    panel.show({ time: "2m 00s", flame: "2.10 m", lb: "2.40 : 1" });
    assert.equal(doc.ids["r-time"].textContent, "2m 00s");
    assert.equal(doc.ids["r-flame"].textContent, "2.10 m");
    assert.equal(doc.ids["r-lb"].textContent, "2.40 : 1");
  });
});

describe("Wildfire CanvasTools", () => {
  // canvasEventToWorld converts in-bounds pointer coordinates to metres and rejects outside points
  it("maps pointer coordinates to world metres and dispatches tool drags", () => {
    const canvas = fakeElement({
      getBoundingClientRect: () => ({ left: 10, top: 20, width: 200, height: 100 }),
      setPointerCapture() {},
    });
    const snap = { width: 100, height: 50, cellSize: 4 };
    assert.deepEqual(canvasEventToWorld(canvas, snap, { clientX: 110, clientY: 70 }), {
      xM: 200,
      zM: 100,
    });
    assert.equal(canvasEventToWorld(canvas, snap, { clientX: 0, clientY: 70 }), null);

    const applied = createRecorder();
    let tool = "firebreak";
    new CanvasTools(canvas, {
      getSnapshot: () => snap,
      getTool: () => tool,
      onApply: (t, w, prev) => applied.record([t, w.xM, prev.xM]),
    });
    canvas.fire("pointerdown", { pointerId: 1, clientX: 60, clientY: 70 });
    canvas.fire("pointermove", { pointerId: 1, clientX: 110, clientY: 70 });
    canvas.fire("pointerup", { pointerId: 1 });
    canvas.fire("pointermove", { pointerId: 1, clientX: 160, clientY: 70 });
    assert.deepEqual(applied.entries(), [
      ["firebreak", 100, 100],
      ["firebreak", 200, 100],
    ]);
  });
});
