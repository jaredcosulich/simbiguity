import assert from "node:assert/strict";
import { beforeEach, describe, it } from "node:test";

import { copyForScene } from "../copy.js";
import { CanvasStage } from "./canvas-stage.js";
import { Controls } from "./controls.js";
import { ReadoutsPanel } from "./readouts-panel.js";
import { SceneCopy } from "./scene-copy.js";
import { Tabs } from "./tabs.js";

function fakeElement(extra = {}) {
  const attrs = { ...(extra.attrs || {}) };
  const listeners = {};
  return {
    textContent: "",
    innerHTML: "",
    value: "",
    max: "",
    className: "",
    style: {},
    hidden: false,
    dataset: {},
    ...extra,
    attrs,
    listeners,
    setAttribute(k, v) {
      attrs[k] = v;
    },
    getAttribute(k) {
      return attrs[k];
    },
    addEventListener(type, fn) {
      (listeners[type] ??= []).push(fn);
    },
    fire(type, event = {}) {
      for (const fn of listeners[type] ?? []) fn(event);
    },
  };
}

function fakeDocument() {
  const ids = {};
  const tabs = ["double-bridge", "foraging", "slime-mould", "maze"].map((scene) =>
    fakeElement({ dataset: { scene } }),
  );
  const only = [
    fakeElement({ attrs: { "data-only": "double-bridge foraging" } }),
    fakeElement({ attrs: { "data-only": "foraging" } }),
    fakeElement({ attrs: { "data-only": "maze" } }),
  ];
  return {
    ids,
    tabs,
    only,
    getElementById(id) {
      return id.startsWith("missing") ? null : (ids[id] ??= fakeElement());
    },
    querySelectorAll(selector) {
      if (selector === ".tabs button[data-scene]") return tabs;
      if (selector === "[data-only]") return only;
      return [];
    },
  };
}

let doc;
beforeEach(() => {
  doc = fakeDocument();
  globalThis.document = doc;
});

describe("Ants Tabs", () => {
  // Clicking a tab fires onSelect and show updates aria-selected on all scene buttons
  it("selects clicked tab and updates aria-selected", () => {
    const tracker = { scene: null };
    const tabs = new Tabs((scene) => {
      tracker.scene = scene;
    });
    doc.tabs[3].fire("click");
    assert.equal(tracker.scene, "maze");
    tabs.show("slime-mould");
    assert.deepEqual(
      doc.tabs.map((t) => t.attrs["aria-selected"]),
      ["false", "false", "true", "false"],
    );
  });
});

describe("Ants SceneCopy", () => {
  // SceneCopy updates heading, blurb, caption, legend swatches, and data-only visibility
  it("updates copy and legend and filters data-only elements", () => {
    const copy = new SceneCopy();
    copy.show("foraging");
    assert.equal(doc.ids.title.textContent, copyForScene("foraging").title);
    assert.equal(doc.ids.blurb.textContent, copyForScene("foraging").blurb);
    assert.ok(doc.ids.legend.innerHTML.includes("Obstacle wall"));
    assert.equal(doc.only[0].hidden, false);
    assert.equal(doc.only[1].hidden, false);
    assert.equal(doc.only[2].hidden, true);

    copy.show("maze");
    assert.equal(doc.only[0].hidden, true);
    assert.equal(doc.only[1].hidden, true);
    assert.equal(doc.only[2].hidden, false);
  });
});

describe("Ants Controls", () => {
  // Controls synchronises sliders, play button, tool buttons, and dispatches handlers
  it("syncs control labels and dispatches all user callbacks", () => {
    const observed = {
      toggled: 0,
      stepped: 0,
      reset: 0,
      tool: null,
      moved: 0,
      cleared: 0,
      ratio: null,
      evap: null,
      sensor: null,
      mu: null,
    };
    const controls = new Controls({
      onTogglePlay: () => {
        observed.toggled += 1;
      },
      onStep: (n) => {
        observed.stepped = n;
      },
      onReset: () => {
        observed.reset += 1;
      },
      onSelectTool: (t) => {
        observed.tool = t;
      },
      onMoveFood: () => {
        observed.moved += 1;
      },
      onClearWalls: () => {
        observed.cleared += 1;
      },
      onRatio: (v) => {
        observed.ratio = v;
      },
      onEvap: (v) => {
        observed.evap = v;
      },
      onSensor: (v) => {
        observed.sensor = v;
      },
      onMu: (v) => {
        observed.mu = v;
      },
    });

    controls.sync(
      { scene: "double-bridge", ratio: 2.0, evap: 0.015, sensor: 5.0, mu: 1.0, play: true },
      "wall",
    );
    assert.equal(doc.ids["play-btn"].textContent, "Pause");
    assert.equal(doc.ids["ratio-val"].textContent, "2.0×");
    assert.equal(doc.ids["tool-wall"].attrs["aria-pressed"], "true");
    assert.equal(doc.ids["tool-food"].attrs["aria-pressed"], "false");

    doc.ids["play-btn"].fire("click");
    doc.ids["step-btn"].fire("click");
    doc.ids["reset-btn"].fire("click");
    doc.ids["tool-food"].fire("click");
    doc.ids["move-food-btn"].fire("click");
    doc.ids["clear-walls-btn"].fire("click");
    doc.ids.ratio.value = "1.6";
    doc.ids.ratio.fire("input");
    doc.ids.evap.value = "0.02";
    doc.ids.evap.fire("input");
    doc.ids.sensor.value = "7.5";
    doc.ids.sensor.fire("input");
    doc.ids.mu.value = "1.3";
    doc.ids.mu.fire("input");

    assert.equal(observed.toggled, 1);
    assert.equal(observed.stepped, 50);
    assert.equal(observed.reset, 1);
    assert.equal(observed.tool, "food");
    assert.equal(observed.moved, 1);
    assert.equal(observed.cleared, 1);
    assert.equal(observed.ratio, 1.6);
    assert.equal(observed.evap, 0.02);
    assert.equal(observed.sensor, 7.5);
    assert.equal(observed.mu, 1.3);
  });
});

describe("Ants ReadoutsPanel", () => {
  // ReadoutsPanel writes readout text, badge classes, and short-branch bar width
  it("populates readout elements and updates badge class and progress bar", () => {
    const panel = new ReadoutsPanel();
    panel.show({
      steps: "450",
      share: "95%",
      badges: { share: "badge-ok" },
      barShortWidth: "95%",
      split: "190 / 10",
    });
    assert.equal(doc.ids["r-steps"].textContent, "450");
    assert.equal(doc.ids["r-share"].textContent, "95%");
    assert.equal(doc.ids["r-share"].className, "badge-ok");
    assert.equal(doc.ids["bar-short"].style.width, "95%");
  });
});

describe("Ants CanvasStage", () => {
  // CanvasStage converts pointer events into world coordinates and distinguishes clicks from drags
  it("maps pointer events into world coordinates for click and drag", () => {
    const canvas = fakeElement({
      width: 768,
      height: 512,
      clientWidth: 768,
      clientHeight: 512,
      getBoundingClientRect: () => ({ left: 10, top: 20, width: 200, height: 100 }),
      setPointerCapture: () => {},
    });
    const events = [];
    new CanvasStage(canvas, (ev) => events.push(ev));

    canvas.fire("pointermove", { clientX: 60, clientY: 45 });
    assert.equal(events.length, 0);

    canvas.fire("pointerdown", { clientX: 110, clientY: 70, pointerId: 1 });
    canvas.fire("pointermove", { clientX: 160, clientY: 95 });
    canvas.fire("pointerup", {});
    canvas.fire("pointermove", { clientX: 160, clientY: 95 });

    assert.equal(events.length, 2);
    assert.deepEqual(events[0], { x: 48, z: 32, isDrag: false });
    assert.deepEqual(events[1], { x: 72, z: 48, isDrag: true });
  });
});
