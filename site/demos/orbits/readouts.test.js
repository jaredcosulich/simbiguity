import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { formatReadoutMap, syncUiMeta, writeReadouts } from "./readouts.js";

function sampleReadouts(overrides = {}) {
  return {
    scaleMode: "orrery",
    scaleLabel: "Orrery (log distance, exaggerated radii)",
    integrator: "Yoshida4 (4th-order symplectic)",
    elapsedDays: 135.0,
    elapsedYears: 0.37,
    relEnergyErr: 2.1e-11,
    relAngMomErr: 4.5e-14,
    mercurySpeedKmS: 47.36,
    mercuryPeriKmS: 58.98,
    mercuryAphKmS: 38.86,
    equalAreaSpread: 1.22e-15,
    hohmannDv1KmS: 2.945,
    hohmannDv2KmS: 2.649,
    hohmannTotalKmS: 5.594,
    hohmannTimeDays: 258.87,
    hohmannRemainingDays: 123.87,
    craftRadiusAu: 1.312,
    craftSpeedKmS: 24.8,
    craftStatus: "Coasting on transfer ellipse",
    jupiterMu: 9.537e-4,
    sunEarthL1Km: 1.4976e6,
    trojansBound: 32,
    trojansTotal: 32,
    trojansMaxDevDeg: 11.4,
    l1Escaped: 14,
    l1Total: 16,
    neptunePlutoRatio: 1.502,
    resonanceAngleDeg: 192.4,
    resonanceStatus: "Librating",
    resonanceHalfAmpDeg: 78.2,
    neptunePlutoMinAu: 18.42,
    showdownSeries: [[40, 1.2e-10, 4.3e-8, 3.8e-5]],
    kozaiInitInclDeg: 65.0,
    kozaiEccentricity: 0.4123,
    kozaiInclinationDeg: 47.85,
    kozaiConstant: 0.4226,
    kozaiConstantDrift: 1.2e-4,
    kozaiPredictedEMax: 0.8381,
    kozaiObservedEMax: 0.4123,
    ...overrides,
  };
}

describe("formatReadoutMap", () => {
  // Formats simulation, Kepler, Hohmann, Trojan, resonance, and showdown values into DOM labels.
  it("formats telemetry across all presets including days and years switching", () => {
    assert.deepEqual(formatReadoutMap(null), {});

    const dayMap = formatReadoutMap(sampleReadouts());
    assert.equal(dayMap["r-scale"], "Orrery (log)");
    assert.equal(dayMap["r-elapsed"], "135.0 d");
    assert.equal(dayMap["r-dv-tot"], "5.594 km/s");
    assert.equal(dayMap["r-trojan-bound"], "32 / 32");
    assert.equal(dayMap["r-sd-rk4"], "3.80e-5");
    assert.equal(dayMap["r-kozai-i0"], "65.0°");
    assert.equal(dayMap["r-kozai-e"], "0.4123");
    assert.equal(dayMap["r-kozai-i"], "47.85°");
    assert.equal(dayMap["r-kozai-const"], "0.4226");
    assert.equal(dayMap["r-kozai-emax-pred"], "0.8381");
    assert.equal(dayMap["r-kozai-emax-obs"], "0.4123");

    const yearMap = formatReadoutMap(
      sampleReadouts({ scaleMode: "true", elapsedDays: 7305, elapsedYears: 20.0 }),
    );
    assert.equal(yearMap["r-scale"], "True scale (AU)");
    assert.equal(yearMap["r-elapsed"], "20.0 yr");
  });
});

describe("writeReadouts", () => {
  // Updates scale badge text, dataset scale flag, and matching readout elements safely.
  it("writes formatted values into matching DOM nodes and skips null inputs", () => {
    const els = new Map([
      ["scale-badge", { textContent: "", dataset: {} }],
      ["r-dv-tot", { textContent: "" }],
      ["r-res-status", { textContent: "" }],
    ]);
    const doc = { getElementById: (id) => els.get(id) ?? null };

    writeReadouts(doc, null);
    assert.equal(els.get("r-dv-tot").textContent, "");

    writeReadouts(doc, sampleReadouts({ scaleMode: "true", scaleLabel: "True scale (linear AU)" }));
    assert.equal(els.get("scale-badge").textContent, "True scale (linear AU)");
    assert.equal(els.get("scale-badge").dataset.scale, "true");
    assert.equal(els.get("r-dv-tot").textContent, "5.594 km/s");
    assert.equal(els.get("r-res-status").textContent, "Librating");
  });
});

describe("syncUiMeta", () => {
  // Toggles active preset tab aria-selected, preset readout box visibility, and scale labels.
  it("updates preset tabs action visibility readout boxes and scale button labels", () => {
    const tabs = ["inner", "hohmann", "trojans"].map((preset) => ({
      dataset: { preset },
      attrs: {},
      setAttribute(k, v) {
        this.attrs[k] = v;
      },
    }));
    const els = {
      tabs,
      title: { textContent: "" },
      blurb: { textContent: "" },
      caption: { textContent: "" },
      chartTitle: { textContent: "" },
      stepBtn: { textContent: "" },
      pauseBtn: { textContent: "" },
      hohmannActions: { hidden: true },
      trojanActions: { hidden: true },
      kozaiActions: { hidden: true },
      kozaiIncSlider: { value: "65" },
      kozaiIncVal: { textContent: "" },
      scaleBtn: { textContent: "" },
      scaleSelect: { value: "orrery" },
      scaleVal: { textContent: "" },
      boxes: {
        inner: { hidden: false },
        hohmann: { hidden: true },
        trojans: { hidden: true },
        kozai: { hidden: true },
      },
    };

    syncUiMeta(els, { preset: "hohmann", scale: "true" }, true);
    assert.equal(tabs[1].attrs["aria-selected"], "true");
    assert.equal(tabs[0].attrs["aria-selected"], "false");
    assert.equal(els.hohmannActions.hidden, false);
    assert.equal(els.trojanActions.hidden, true);
    assert.equal(els.kozaiActions.hidden, true);
    assert.equal(els.boxes.hohmann.hidden, false);
    assert.equal(els.boxes.inner.hidden, true);
    assert.equal(els.pauseBtn.textContent, "Resume");
    assert.equal(els.scaleBtn.textContent, "Switch to Orrery");
    assert.equal(els.scaleVal.textContent, "True scale");

    syncUiMeta(els, { preset: "kozai", scale: "orrery", inclination: 50 }, false);
    assert.equal(els.kozaiActions.hidden, false);
    assert.equal(els.boxes.kozai.hidden, false);
    assert.equal(els.kozaiIncSlider.value, "50");
    assert.equal(els.kozaiIncVal.textContent, "50°");
  });
});
