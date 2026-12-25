import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createSpectroscopeControls } from "./spectroscope-controls.js";

function makeFakeDoc() {
  const panel = { hidden: true };
  const readout = { textContent: "" };
  const hud = { hidden: true, textContent: "" };
  const radios = ["white", "f", "d", "c"].map((value) => {
    const listeners = {};
    return {
      value,
      checked: value === "white",
      addEventListener(type, fn) { listeners[type] = fn; },
      triggerChange() { listeners.change?.(); },
    };
  });
  const byId = {
    "spectroscope-controls": panel,
    "spectroscope-readout": readout,
    "spectroscope-hud": hud,
  };
  return {
    panel,
    readout,
    hud,
    radios,
    doc: {
      getElementById(id) { return byId[id] ?? null; },
      querySelectorAll(sel) { return sel.includes("spectroscope-light") ? radios : []; },
    },
  };
}

describe("createSpectroscopeControls", () => {
  // Hides the spectroscope panel and HUD whenever another scene preset is active.
  it("hides controls and hud outside the spectroscope scene", () => {
    const fake = makeFakeDoc();
    let called = false;
    const ctrl = createSpectroscopeControls(fake.doc, {
      getScene: () => "prism",
      getLight: () => "d",
      getView: () => ({ measuredDeviationDeg: () => { called = true; return 66.34; } }),
      minDeviationDeg: () => 66.343,
      onChange: () => {},
    });
    ctrl.sync();
    assert.equal(fake.panel.hidden, true);
    assert.equal(fake.hud.hidden, true);
    assert.equal(called, false);
  });

  // Shows controls, checks the matching radio, and formats measured vs predicted deviation in spectroscope scene.
  it("syncs radios and measured vs predicted deviation hud in spectroscope scene", () => {
    const fake = makeFakeDoc();
    const ctrl = createSpectroscopeControls(fake.doc, {
      getScene: () => "spectroscope",
      getLight: () => "f",
      getView: () => ({ measuredDeviationDeg: () => 69.16 }),
      minDeviationDeg: (nD, b, nm) => (nD > 1.7 && b > 0.01 && nm === 486.13 ? 69.157 : Number.NaN),
      onChange: () => {},
    });
    ctrl.sync();
    assert.equal(fake.panel.hidden, false);
    assert.equal(fake.hud.hidden, false);
    assert.equal(fake.radios.find((r) => r.value === "f").checked, true);
    assert.equal(fake.radios.find((r) => r.value === "white").checked, false);
    assert.equal(fake.readout.textContent, "Bent 69.16° · predicted 69.16°");
    assert.equal(fake.hud.textContent, "Bent 69.16° · predicted 69.16°");
  });

  // Uses the d-line prediction and white-light wording when white light is selected without a measured angle yet.
  it("falls back to d-line prediction for white light before photo readback arrives", () => {
    const fake = makeFakeDoc();
    const ctrl = createSpectroscopeControls(fake.doc, {
      getScene: () => "spectroscope",
      getLight: () => "white",
      getView: () => null,
      minDeviationDeg: (_nD, _b, nm) => (nm === 589.3 ? 66.343 : Number.NaN),
      onChange: () => {},
    });
    ctrl.sync();
    assert.equal(fake.readout.textContent, "Predicted d-line 66.34°");
    assert.equal(fake.hud.textContent, "Predicted d-line 66.34°");
  });

  // Emits onChange only when a checked radio fires a change event.
  it("forwards checked radio change events to onChange", () => {
    const fake = makeFakeDoc();
    const state = { light: "white" };
    const ctrl = createSpectroscopeControls(fake.doc, {
      getScene: () => "spectroscope",
      getLight: () => state.light,
      getView: () => null,
      minDeviationDeg: (_nD, _b, nm) => (nm === 656.27 ? 65.221 : 66.343),
      onChange: (choice) => {
        state.light = choice;
        ctrl.sync();
      },
    });
    ctrl.sync();
    const cRadio = fake.radios.find((r) => r.value === "c");
    cRadio.checked = false;
    cRadio.triggerChange();
    assert.equal(fake.readout.textContent, "Predicted d-line 66.34°");
    cRadio.checked = true;
    cRadio.triggerChange();
    assert.equal(fake.readout.textContent, "Predicted 65.22°");
  });
});
