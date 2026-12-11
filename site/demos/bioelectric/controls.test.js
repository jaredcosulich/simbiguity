import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  pointerToDipoleControls,
  setActiveTab,
  syncControlsFromState,
  wireControls,
} from "./controls.js";
import { DEFAULT_STATE } from "./state.js";

describe("pointerToDipoleControls", () => {
  const rect = { left: 100, top: 50, width: 400, height: 340 };

  // Pointer at head center yields zero depth.
  it("maps center click to depth zero", () => {
    const res = pointerToDipoleControls(300, 226, rect, 340);
    assert.deepEqual(res, { posAngle: 0, depth: 0 });
  });

  // Pointer toward the top nose maps to azimuth zero and nonzero depth.
  it("maps nose direction to zero azimuth and positive depth", () => {
    const res = pointerToDipoleControls(300, 226 - 68, rect, 340);
    assert.equal(res.posAngle, 0);
    assert.equal(res.depth, 36);
  });

  // Pointer toward the right ear maps to +90 degrees azimuth and clamps depth at 72 mm.
  it("maps right ear direction to 90 degrees and clamps depth at 72 mm", () => {
    const res = pointerToDipoleControls(300 + 136, 226, rect, 340);
    assert.equal(res.posAngle, 90);
    assert.equal(res.depth, 72);
  });

  // Pointer well outside the head disk or invalid rect returns null.
  it("returns null outside the head disk or for degenerate rects", () => {
    assert.equal(pointerToDipoleControls(100, 50, rect, 340), null);
    assert.equal(pointerToDipoleControls(300, 226, null, 340), null);
    assert.equal(pointerToDipoleControls(300, 226, { left: 0, top: 0, width: 0, height: 340 }, 340), null);
  });
});

function makeStubElement(extra = {}) {
  const listeners = new Map();
  const classes = new Set();
  const attrs = new Map();
  return {
    value: "",
    checked: false,
    hidden: false,
    textContent: "",
    height: 340,
    dataset: {},
    classList: {
      toggle: (name, on) => (on ? classes.add(name) : classes.delete(name)),
      has: (name) => classes.has(name),
    },
    setAttribute: (k, v) => attrs.set(k, v),
    getAttribute: (k) => attrs.get(k),
    addEventListener: (type, fn) => listeners.set(type, fn),
    dispatch: (type, ev) => listeners.get(type)?.(ev),
    setPointerCapture: () => {},
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 400, height: 340 }),
    ...extra,
  };
}

describe("controlsDomWiring", () => {
  // Synchronizes active tab, control values, and preset event handlers against a mock DOM.
  it("syncs tabs controls and wires preset click handlers", () => {
    const tabs = ["head", "heart", "silent"].map((v) => makeStubElement({ dataset: { viewTab: v } }));
    const panels = ["head", "heart", "silent"].map((v) => makeStubElement({ dataset: { viewPanel: v } }));
    const ids = [
      "head-model", "head-ref", "head-angle", "head-angle-val", "head-depth", "head-depth-val",
      "head-pos", "head-pos-val", "preset-tangential", "preset-radial", "preset-center", "eeg-canvas",
      "heart-axis", "heart-axis-val", "heart-swap", "heart-mislabel",
      "preset-axis-left", "preset-axis-normal", "preset-axis-right",
      "silent-amp", "silent-amp-val", "silent-site", "preset-silent-off", "preset-silent-on",
    ];
    const byIdMap = new Map(ids.map((id) => [id, makeStubElement()]));

    const origDoc = globalThis.document;
    const origWin = globalThis.window;
    const winListeners = new Map();
    globalThis.document = {
      getElementById: (id) => byIdMap.get(id),
      querySelectorAll: (sel) => (sel.includes("data-view-tab") ? tabs : panels),
    };
    globalThis.window = {
      location: { hash: "#view=heart&axis=-45" },
      addEventListener: (t, fn) => winListeners.set(t, fn),
    };
    try {
      setActiveTab("heart");
      assert.equal(tabs[1].getAttribute("aria-selected"), "true");
      assert.equal(panels[0].hidden, true);
      assert.equal(panels[1].hidden, false);

      let current = { ...DEFAULT_STATE, view: "silent", silentAmp: 1.5 };
      syncControlsFromState(current);
      assert.equal(byIdMap.get("silent-amp-val").textContent, "1.50×");

      let updates = 0;
      wireControls(() => current, (next) => { current = next; }, () => { updates += 1; });
      byIdMap.get("preset-radial").dispatch("click");
      assert.equal(current.angle, 0);
      assert.equal(updates, 1);

      byIdMap.get("preset-axis-left").dispatch("click");
      assert.equal(current.axis, -45);
      winListeners.get("hashchange")();
      assert.equal(current.view, "heart");
    } finally {
      globalThis.document = origDoc;
      globalThis.window = origWin;
    }
  });
});
