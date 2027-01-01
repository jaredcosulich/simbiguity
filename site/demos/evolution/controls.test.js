import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, syncControls, syncInputs } from "./controls.js";
import { defaultStateForPreset } from "./state.js";

function makeEl(id, extra = {}) {
  const listeners = new Map();
  return {
    id,
    textContent: "",
    value: "",
    hidden: false,
    dataset: {},
    attrs: {},
    setAttribute(k, v) {
      this.attrs[k] = v;
    },
    addEventListener(type, fn) {
      listeners.set(type, fn);
    },
    trigger(type, ev = {}) {
      listeners.get(type)?.(ev);
    },
    ...extra,
  };
}

function makeDoc() {
  const byId = new Map();
  const ids = [
    "scene-title",
    "scene-blurb",
    "scene-caption",
    "chart-title",
    "chart-legend",
    "pause",
    "restart",
    "step-gens",
    "drift-quick-n",
    "migration-wrap",
    "year-slider",
    "year-val",
    "soot-slider",
    "soot-val",
    "n-slider",
    "n-val",
    "predation-slider",
    "predation-val",
    "dominance-slider",
    "dominance-val",
    "migration-slider",
    "migration-val",
  ];
  for (const id of ids) byId.set(id, makeEl(id));
  const tabs = [
    makeEl("tab-clean", { dataset: { preset: "clean-1848" } }),
    makeEl("tab-cline", { dataset: { preset: "cline" } }),
  ];
  const driftBtns = [makeEl("n-10", { dataset: { driftN: "10" } })];

  return {
    byId,
    tabs,
    driftBtns,
    getElementById: (id) => byId.get(id) ?? null,
    querySelectorAll: (sel) => {
      if (sel.includes("data-preset")) return tabs;
      if (sel.includes("data-drift-n")) return driftBtns;
      return [];
    },
  };
}

describe("evolution controls", () => {
  // Synchronizes preset headers, tab aria-selected state, context boxes, and input labels.
  it("syncs header copy, tab aria-selected attributes, and slider value labels", () => {
    const doc = makeDoc();
    const st = defaultStateForPreset("cline");
    syncControls(doc, st, true);
    syncInputs(doc, st);

    assert.equal(doc.tabs[0].attrs["aria-selected"], "false");
    assert.equal(doc.tabs[1].attrs["aria-selected"], "true");
    assert.equal(doc.byId.get("pause").textContent, "Resume");
    assert.equal(doc.byId.get("drift-quick-n").hidden, true);
    assert.equal(doc.byId.get("migration-wrap").hidden, false);
    assert.equal(doc.byId.get("dominance-val").textContent, "dominant (1.0)");
    assert.ok(doc.byId.get("chart-legend").textContent.includes("Nagylaki closed-form profile"));
  });

  // Dispatches button clicks and slider input events to handlers and updates live value labels.
  it("binds tabs, action buttons, drift N shortcuts, and sliders to handlers", () => {
    const doc = makeDoc();
    const received = {};
    bindControls(doc, {
      onPreset: (p) => {
        received.preset = p;
      },
      onStepGens: (g) => {
        received.step = g;
      },
      onTogglePause: () => {
        received.paused = (received.paused ?? 0) + 1;
      },
      onRestart: () => {
        received.restarted = (received.restarted ?? 0) + 1;
      },
      onPopulation: (n) => {
        received.pop = n;
      },
      onYear: (y) => {
        received.year = y;
      },
      onSoot: (s) => {
        received.soot = s;
      },
      onPredation: (p) => {
        received.predation = p;
      },
      onDominance: (d) => {
        received.dominance = d;
      },
      onMigration: (m) => {
        received.migration = m;
      },
    });

    doc.tabs[1].trigger("click");
    assert.equal(received.preset, doc.tabs[1].dataset.preset);

    doc.byId.get("step-gens").trigger("click");
    doc.byId.get("pause").trigger("click");
    doc.byId.get("restart").trigger("click");
    assert.equal(received.step, 10);
    assert.equal(received.paused, 1);
    assert.equal(received.restarted, 1);

    doc.driftBtns[0].trigger("click");
    assert.equal(received.pop, Number(doc.driftBtns[0].dataset.driftN));

    doc.byId.get("year-slider").trigger("input", { target: { value: "1895" } });
    assert.equal(doc.byId.get("year-val").textContent, "1895");
    assert.equal(received.year, 1895);

    doc.byId.get("soot-slider").trigger("input", { target: { value: "0.9" } });
    assert.equal(doc.byId.get("soot-val").textContent, "90%");
    assert.equal(received.soot, 0.9);

    doc.byId.get("n-slider").trigger("input", { target: { value: "250" } });
    assert.equal(doc.byId.get("n-val").textContent, "250");
    assert.equal(received.pop, 250);

    doc.byId.get("predation-slider").trigger("input", { target: { value: "0.5" } });
    assert.equal(doc.byId.get("predation-val").textContent, "50%");
    assert.equal(received.predation, 0.5);

    doc.byId.get("dominance-slider").trigger("input", { target: { value: "0.5" } });
    assert.equal(received.dominance, 0.5);

    doc.byId.get("migration-slider").trigger("input", { target: { value: "0.2" } });
    assert.equal(doc.byId.get("migration-val").textContent, "m = 0.20");
    assert.equal(received.migration, 0.2);
  });
});
