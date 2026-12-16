import assert from "node:assert/strict";
import { beforeEach, describe, it } from "node:test";

import { copyForScene } from "../copy.js";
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
    disabled: false,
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
  const tabs = ["valley", "dam-break", "weir", "basin"].map((scene) =>
    fakeElement({ dataset: { scene } }),
  );
  const only = [
    fakeElement({ dataset: { only: "dam-break" } }),
    fakeElement({ dataset: { only: "weir valley" } }),
  ];
  return {
    ids,
    tabs,
    only,
    getElementById(id) {
      return id.startsWith("missing") ? null : (ids[id] ??= fakeElement());
    },
    querySelectorAll(selector) {
      if (selector === ".tabs button") return tabs;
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

describe("Rivers Tabs", () => {
  // Clicking a tab notifies the scene handler and marks only the chosen tab selected
  it("selects clicked tab and updates aria-selected", () => {
    const picked = [];
    const tabs = new Tabs((scene) => picked.push(scene));
    doc.tabs[1].fire("click");
    assert.deepEqual(picked, ["dam-break"]);
    tabs.show("weir");
    assert.deepEqual(
      doc.tabs.map((t) => t.attrs["aria-selected"]),
      ["false", "false", "true", "false"],
    );
  });
});

describe("Rivers SceneCopy", () => {
  // SceneCopy renders the active scene title, blurb, caption, and toggles data-only controls
  it("shows active scene words and filters scene-scoped elements", () => {
    const copy = new SceneCopy();
    copy.show("dam-break");
    assert.equal(doc.ids.title.textContent, copyForScene("dam-break").title);
    assert.equal(doc.ids.blurb.textContent, copyForScene("dam-break").blurb);
    assert.equal(doc.only[0].hidden, false);
    assert.equal(doc.only[1].hidden, true);

    copy.show("weir");
    assert.equal(doc.only[0].hidden, true);
    assert.equal(doc.only[1].hidden, false);
  });
});

describe("Rivers Controls", () => {
  // Controls dispatches every user action and syncs button labels and disabled states
  it("dispatches actions and updates labels on interaction", () => {
    const events = [];
    const controls = new Controls({
      onRestart: () => events.push("restart"),
      onBreachDam: () => events.push("breach"),
      onToggleWeir: (dropped) => events.push(["weir", dropped]),
      onRain: (mm) => events.push(["rain", mm]),
      onManning: (n) => events.push(["manning", n]),
      onOverlay: (ov) => events.push(["overlay", ov]),
      onArrows: (show) => events.push(["arrows", show]),
    });

    controls.sync({
      damBreak: false,
      weirHeight: 0,
      rain: 40,
      manningN: 0.03,
      overlay: "depth",
      arrows: true,
    });
    assert.equal(doc.ids["rain-val"].textContent, "40 mm/h");
    assert.equal(doc.ids["toggle-overlay"].textContent, "Froude overlay");

    doc.ids.pause.fire("click");
    assert.equal(controls.paused, true);
    assert.equal(doc.ids.pause.textContent, "Play");

    doc.ids.restart.fire("click");
    doc.ids["breach-dam"].fire("click");
    assert.equal(doc.ids["breach-dam"].disabled, true);

    doc.ids["drop-weir"].fire("click");
    doc.ids.rain.value = "160";
    doc.ids.rain.fire("input");
    doc.ids.manning.value = "0.045";
    doc.ids.manning.fire("change");
    doc.ids["toggle-overlay"].fire("click");
    doc.ids["toggle-arrows"].fire("click");

    assert.deepEqual(events, [
      "restart",
      "breach",
      ["weir", true],
      ["rain", 160],
      ["manning", 0.045],
      ["overlay", "froude"],
      ["arrows", false],
    ]);
  });
});

describe("Rivers ReadoutsPanel", () => {
  // ReadoutsPanel populates every matching r-<key> element without failing on absent keys
  it("writes readout entries into matching DOM elements", () => {
    const panel = new ReadoutsPanel();
    panel.show({ time: "3.20 s", froude: "2.40", regime: "Supercritical (Fr > 1)" });
    assert.equal(doc.ids["r-time"].textContent, "3.20 s");
    assert.equal(doc.ids["r-froude"].textContent, "2.40");
    assert.equal(doc.ids["r-regime"].textContent, "Supercritical (Fr > 1)");
  });
});
