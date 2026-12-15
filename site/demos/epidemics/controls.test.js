import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { showStatus, syncControls, wireControls } from "./controls.js";
import { stateForScene } from "./state.js";

function makeFakeElement(extra = {}) {
  const listeners = new Map();
  const attrs = new Map();
  return {
    textContent: "",
    value: "",
    dataset: {},
    setAttribute(k, v) {
      attrs.set(k, v);
    },
    getAttribute(k) {
      return attrs.get(k);
    },
    addEventListener(type, fn) {
      listeners.set(type, fn);
    },
    trigger(type, ev = {}) {
      const fn = listeners.get(type);
      if (fn) fn(ev);
    },
    ...extra,
  };
}

function makeFakeDoc() {
  const ids = [
    "scene-title",
    "scene-blurb",
    "scene-caption",
    "chart-title",
    "btn-play",
    "btn-step",
    "btn-seed",
    "btn-reset",
    "sl-r0",
    "sl-vax",
    "sl-dist",
    "sl-iso",
    "sel-network",
    "sel-strategy",
    "val-r0",
    "val-vax",
    "val-dist",
    "val-iso",
    "status-banner",
  ];
  const map = new Map(ids.map((id) => [id, makeFakeElement()]));
  const tabs = ["well-mixed", "fizzle", "vaccination", "distancing"].map((scene) =>
    makeFakeElement({ dataset: { scene } }),
  );
  return {
    map,
    tabs,
    getElementById(id) {
      return map.get(id) ?? null;
    },
    querySelectorAll() {
      return tabs;
    },
  };
}

describe("syncControls", () => {
  // Updates headings, active tab selection, button text, and formatted slider labels.
  it("syncs titles tabs button text and slider readouts to state", () => {
    const doc = makeFakeDoc();
    const st = stateForScene("vaccination");
    st.play = true;
    syncControls(doc, st);

    assert.equal(doc.map.get("btn-play").textContent, "Pause");
    assert.equal(doc.map.get("val-r0").textContent, "2.60");
    assert.equal(doc.map.get("val-vax").textContent, "20%");
    assert.equal(doc.map.get("sel-network").value, "scale-free");
    assert.equal(doc.tabs[2].getAttribute("aria-selected"), "true");
    assert.equal(doc.tabs[0].getAttribute("aria-selected"), "false");
  });
});

describe("showStatus", () => {
  // Writes status feedback text into the status-banner element.
  it("writes message into status-banner when present", () => {
    const doc = makeFakeDoc();
    showStatus(doc, "Vaccinated villager 4.");
    assert.equal(doc.map.get("status-banner").textContent, "Vaccinated villager 4.");
  });
});

describe("wireControls", () => {
  // Dispatches tab clicks, action buttons, slider changes, and hashchange events to update state and DOM controls.
  it("forwards all DOM interactions and hash changes to callbacks", () => {
    const doc = makeFakeDoc();
    const win = makeFakeElement({ location: { hash: "#scene=fizzle" } });
    let state = stateForScene("well-mixed");
    let actionCount = 0;
    let lastHash = "";

    wireControls(doc, win, {
      onSelectScene: (s) => {
        state = stateForScene(s);
        syncControls(doc, state);
      },
      onTogglePlay: () => {
        state.play = !state.play;
        syncControls(doc, state);
      },
      onStepDays: () => {
        actionCount += 1;
      },
      onNewSeed: () => {
        state.seed += 1;
      },
      onReset: () => {
        state.t = 0;
      },
      onParamChange: (k, v) => {
        state[k] = v;
        syncControls(doc, state);
      },
      onHashChange: (h) => {
        lastHash = h;
      },
    });

    doc.tabs[1].trigger("click");
    assert.equal(state.scene, "fizzle");
    assert.equal(doc.tabs[1].getAttribute("aria-selected"), "true");

    doc.map.get("btn-play").trigger("click");
    assert.equal(doc.map.get("btn-play").textContent, "Pause");

    doc.map.get("btn-step").trigger("click");
    doc.map.get("btn-seed").trigger("click");
    doc.map.get("btn-reset").trigger("click");
    assert.equal(actionCount, 1);
    assert.equal(state.t, 0);

    doc.map.get("sl-r0").trigger("input", { target: { value: "3.1" } });
    doc.map.get("sl-vax").trigger("input", { target: { value: "35" } });
    doc.map.get("sl-dist").trigger("input", { target: { value: "60" } });
    doc.map.get("sl-iso").trigger("input", { target: { value: "40" } });
    doc.map.get("sel-network").trigger("change", { target: { value: "small-world" } });
    doc.map.get("sel-strategy").trigger("change", { target: { value: "ring" } });
    win.trigger("hashchange");

    assert.equal(doc.map.get("val-r0").textContent, "3.10");
    assert.equal(doc.map.get("val-vax").textContent, "35%");
    assert.equal(doc.map.get("val-dist").textContent, "60%");
    assert.equal(doc.map.get("val-iso").textContent, "40%");
    assert.equal(doc.map.get("sel-network").value, "small-world");
    assert.equal(doc.map.get("sel-strategy").value, "ring");
    assert.equal(lastHash, "#scene=fizzle");
  });
});
