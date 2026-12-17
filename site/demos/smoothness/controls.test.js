import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, bindScaleControl, syncControls, syncScaleControl } from "./controls.js";

/** A fake panel: four switch buttons and the heavy-moment button. */
function fakePanel({ heavy = true } = {}) {
  const button = (data) => {
    const b = { dataset: data, attrs: {}, disabled: false, listeners: [] };
    b.setAttribute = (k, v) => { b.attrs[k] = v; };
    b.addEventListener = (type, f) => b.listeners.push([type, f]);
    b.click = () => b.listeners.forEach(([t, f]) => t === "click" && f());
    return b;
  };
  const toggles = ["interpolate", "taa", "drift", "paused"].map((k) => button({ toggle: k }));
  const heavyButton = heavy ? button({}) : null;
  return {
    toggles,
    heavy: heavyButton,
    querySelectorAll: () => toggles,
    querySelector: (sel) => (sel === "#heavy" ? heavyButton : null),
  };
}

describe("syncControls", () => {
  // Each switch shows its state as aria-pressed, which the page's CSS
  // draws as a filled or empty dot; the heavy button is spent once used.
  it("shows each switch's state", () => {
    const p = fakePanel();
    syncControls(p, { interpolate: true, taa: false, drift: true, paused: false, heavy: true });
    assert.deepEqual(p.toggles.map((b) => b.attrs["aria-pressed"]), ["true", "false", "true", "false"]);
    assert.equal(p.heavy.disabled, true);
  });

  // A page without the heavy button still syncs its switches.
  it("tolerates a missing heavy button", () => {
    const p = fakePanel({ heavy: false });
    syncControls(p, { taa: true });
    assert.equal(p.toggles[1].attrs["aria-pressed"], "true");
  });
});

describe("bindControls", () => {
  // Pressing a switch reports its key; pressing the heavy button reports
  // "heavy".
  it("reports which switch was pressed", () => {
    const p = fakePanel();
    const pressed = [];
    bindControls(p, (k) => pressed.push(k));
    p.toggles[1].click();
    p.heavy.click();
    p.toggles[3].click();
    assert.deepEqual(pressed, ["taa", "heavy", "paused"]);
  });
});

/** Runs `bindScaleControl` across a list of select values and returns every dispatched scale. */
function collectScaleDispatches(values) {
  const listeners = [];
  const select = {
    value: "auto",
    addEventListener: (type, fn) => listeners.push([type, fn]),
    triggerChange: () => listeners.forEach(([t, fn]) => t === "change" && fn()),
  };
  const root = { querySelector: (sel) => (sel === "#scale" ? select : null) };
  const dispatched = [];
  bindScaleControl(root, (v) => dispatched.push(v));
  for (const val of values) {
    select.value = val;
    select.triggerChange();
  }
  return dispatched;
}

describe("syncScaleControl and bindScaleControl", () => {
  // Syncs and binds the #scale selector, clamping numeric selections and tolerating missing elements.
  it("syncs and dispatches temporal upscaler scale selections", () => {
    const select = { value: "auto" };
    const root = { querySelector: (sel) => (sel === "#scale" ? select : null) };
    const missing = { querySelector: () => null };

    syncScaleControl(missing, 0.67);
    syncScaleControl(root, "auto");
    assert.equal(select.value, "auto");
    syncScaleControl(root, 0.67);
    assert.equal(select.value, "0.67");

    bindScaleControl(missing, () => {
      throw new Error("missing element should not dispatch");
    });
    const dispatched = collectScaleDispatches(["0.67", "0.1", "auto", "bad"]);
    assert.deepEqual(dispatched, [0.67, 0.5, "auto", "auto"]);
  });
});
