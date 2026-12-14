import assert from "node:assert/strict";
import { beforeEach, describe, it } from "node:test";

import { copyForScene } from "../copy.js";
import { Controls } from "./controls.js";
import { ReadoutsPanel } from "./readouts-panel.js";
import { SceneCopy } from "./scene-copy.js";
import { Tabs } from "./tabs.js";

function fakeElement(extra = {}) {
  const attrs = { ...(extra.attrs || {}) };
  const listeners = {};
  return {
    textContent: "",
    value: "",
    className: "",
    hidden: false,
    disabled: false,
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
  const tabs = ["storm", "rod", "eta", "lichtenberg"].map((scene) =>
    fakeElement({ dataset: { scene } }),
  );
  const only = [
    fakeElement({ attrs: { "data-only": "storm rod" } }),
    fakeElement({ attrs: { "data-only": "rod" } }),
    fakeElement({ attrs: { "data-only": "storm" } }),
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

describe("Lightning Tabs", () => {
  // Clicking a tab fires onSelect and show updates aria-selected across all four scene buttons
  it("selects clicked tab and updates aria-selected", () => {
    const tracker = { lastScene: null };
    const tabs = new Tabs((scene) => {
      tracker.lastScene = scene;
    });
    doc.tabs[2].fire("click");
    assert.equal(tracker.lastScene, "eta");
    tabs.show("lichtenberg");
    assert.deepEqual(
      doc.tabs.map((t) => t.attrs["aria-selected"]),
      ["false", "false", "false", "true"],
    );
  });
});

describe("Lightning SceneCopy", () => {
  // SceneCopy updates title, blurb, caption, and toggles data-only visibility per scene
  it("shows scene copy and hides controls outside the active scene", () => {
    const copy = new SceneCopy();
    copy.show("rod");
    assert.equal(doc.ids.title.textContent, copyForScene("rod").title);
    assert.equal(doc.ids.blurb.textContent, copyForScene("rod").blurb);
    assert.equal(doc.only[0].hidden, false);
    assert.equal(doc.only[1].hidden, false);
    assert.equal(doc.only[2].hidden, true);

    copy.show("lichtenberg");
    assert.equal(doc.only[0].hidden, true);
    assert.equal(doc.only[1].hidden, true);
    assert.equal(doc.only[2].hidden, true);
  });
});

describe("Lightning Controls", () => {
  // Controls syncs labels and dispatches strike, batch, toggle, and slider callbacks
  it("dispatches user interactions and updates formatted slider labels", () => {
    const observed = {
      strikes: 0,
      batch: 0,
      field: null,
      sphere: null,
      eta: null,
      rod: null,
      radius: null,
      dist: null,
    };
    const controls = new Controls({
      onStrike: () => {
        observed.strikes += 1;
      },
      onBatch: (n) => {
        observed.batch = n;
      },
      onShowField: (v) => {
        observed.field = v;
      },
      onShowSphere: (v) => {
        observed.sphere = v;
      },
      onEta: (v) => {
        observed.eta = v;
      },
      onRodHeight: (v) => {
        observed.rod = v;
      },
      onSphereRadius: (v) => {
        observed.radius = v;
      },
      onListenerDist: (v) => {
        observed.dist = v;
      },
    });

    controls.sync({
      eta: 2.0,
      rodHeight: 26,
      sphereRadius: 45,
      listenerDist: 1029,
      showField: false,
      showSphere: true,
    });
    assert.equal(doc.ids["eta-val"].textContent, "2.0");
    assert.equal(doc.ids["rod-height-val"].textContent, "26 m");
    assert.equal(doc.ids["sphere-radius-val"].textContent, "45 m");
    assert.equal(doc.ids["listener-dist-val"].textContent, "1029 m");
    assert.equal(doc.ids["toggle-field"].textContent, "Show φ field");
    assert.equal(doc.ids["toggle-sphere"].textContent, "Hide rolling sphere");

    doc.ids["strike-btn"].fire("click");
    doc.ids["batch-btn"].fire("click");
    doc.ids["toggle-field"].fire("click");
    doc.ids["toggle-sphere"].fire("click");
    doc.ids.eta.value = "1.1";
    doc.ids.eta.fire("input");
    doc.ids["rod-height"].value = "14";
    doc.ids["rod-height"].fire("input");
    doc.ids["sphere-radius"].value = "30";
    doc.ids["sphere-radius"].fire("input");
    doc.ids["listener-dist"].value = "686";
    doc.ids["listener-dist"].fire("input");

    assert.equal(observed.strikes, 1);
    assert.equal(observed.batch, 20);
    assert.equal(observed.field, true);
    assert.equal(observed.sphere, false);
    assert.equal(observed.eta, 1.1);
    assert.equal(observed.rod, 14);
    assert.equal(observed.radius, 30);
    assert.equal(observed.dist, 686);
    assert.equal(controls.showField, true);
    assert.equal(controls.showSphere, false);
    assert.equal(doc.ids["eta-val"].textContent, "1.1");
    assert.equal(doc.ids["rod-height-val"].textContent, "14 m");
    assert.equal(doc.ids["sphere-radius-val"].textContent, "30 m");
    assert.equal(doc.ids["listener-dist-val"].textContent, "686 m");
  });
});

describe("Lightning ReadoutsPanel", () => {
  // ReadoutsPanel populates metric elements and switches badge class between ok and warn
  it("writes readout values and toggles house protection badge class", () => {
    const panel = new ReadoutsPanel();
    panel.show({
      target: "Church spire (40.5 m)",
      point: "(88.5 m, 40.5 m)",
      eta: "2.0",
      fractal: "1.35 (R² 0.98)",
      segments: "120 (45 main)",
      thunder: "3.00 s",
      rumble: "0.22 s",
      protectedLabel: "Protected",
      houseProtected: true,
      capture: "14/20 (70%)",
      ms: "6.5 ms",
    });
    assert.equal(doc.ids["r-target"].textContent, "Church spire (40.5 m)");
    assert.equal(doc.ids["r-protected"].textContent, "Protected");
    assert.equal(doc.ids["r-protected"].className, "badge-ok");

    panel.show({ protectedLabel: "Exposed", houseProtected: false });
    assert.equal(doc.ids["r-protected"].textContent, "Exposed");
    assert.equal(doc.ids["r-protected"].className, "badge-warn");
  });
});
