import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  formatBandStatus,
  formatReadoutValues,
  syncControlsFromSnap,
  updateControlsVisibility,
  updateReadouts,
} from "./readouts.js";

describe("formatBandStatus", () => {
  // Formats an excitable Gray-Scott regime when the linear Turing band is closed.
  it("labels non-Turing Gray-Scott regimes as excitable", () => {
    const out = formatBandStatus(true, { turingUnstable: false, kMin: 0, kMax: 0 });
    assert.equal(out.stateText, "Excitable (Gray–Scott)");
    assert.equal(out.stateClass, "badge-ok");
    assert.equal(out.badgeText, "Excitable Gray–Scott");
    assert.equal(out.badgeClass, "badge-ok");
  });

  // Formats an active Turing unstable band with formatted wavenumber bounds.
  it("formats Turing unstable band bounds", () => {
    const out = formatBandStatus(false, { turingUnstable: true, kMin: 0.214, kMax: 0.987 });
    assert.equal(out.stateText, "Turing unstable");
    assert.equal(out.stateClass, "badge-ok");
    assert.equal(out.badgeText, "Band k ∈ [0.21, 0.99]");
    assert.equal(out.badgeClass, "badge-ok");
  });

  // Formats a closed Turing band warning state when diffusion ratio is below critical threshold.
  it("warns when a Turing system is stable and decays", () => {
    const out = formatBandStatus(false, { turingUnstable: false, kMin: 0, kMax: 0 });
    assert.equal(out.stateText, "Stable (decays)");
    assert.equal(out.stateClass, "badge-warn");
    assert.equal(out.badgeText, "Band closed (d < d_c)");
    assert.equal(out.badgeClass, "badge-warn");
  });
});

describe("formatReadoutValues", () => {
  // Formats positive numeric readouts with fixed decimal precision.
  it("formats active simulation readout numbers", () => {
    const out = formatReadoutValues({
      diffusionRatio: 20,
      criticalDiffusionRatio: 8.574,
      fastestWavelength: 12.912,
      measuredWavelength: 12.521,
      contrast: 1.4567,
      bodyAnisotropy: 0.088,
      tailTipAnisotropy: 0.998,
      scale: 1.0,
      elapsed: 19.0,
    });
    assert.equal(out.ratio, "20.00");
    assert.equal(out.dc, "8.57");
    assert.equal(out.lambdaTheory, "12.91");
    assert.equal(out.lambdaFft, "12.52");
    assert.equal(out.contrast, "1.457");
    assert.equal(out.bodyAniso, "0.09");
    assert.equal(out.tailAniso, "1.00");
    assert.equal(out.scale, "1.00× / t=19.0");
  });

  // Renders em-dashes when critical ratio or wavelengths are unavailable.
  it("displays em-dashes when optional metrics are zero", () => {
    const out = formatReadoutValues({
      diffusionRatio: 2,
      criticalDiffusionRatio: 0,
      fastestWavelength: 0,
      measuredWavelength: 0,
      contrast: 0,
      bodyAnisotropy: 0,
      tailTipAnisotropy: 0,
      scale: 1.25,
      elapsed: 5,
    });
    assert.equal(out.dc, "—");
    assert.equal(out.lambdaTheory, "—");
    assert.equal(out.lambdaFft, "—");
    assert.equal(out.scale, "1.25× / t=5.0");
  });
});

describe("DOM readout and control sync helpers", () => {
  // Writes formatted metrics and Turing status badges into mock DOM elements via updateReadouts.
  it("writes formatted metrics and badges into DOM elements", () => {
    const ids = [
      "r-state",
      "r-ratio",
      "r-dc",
      "r-lambda-th",
      "r-lambda-fft",
      "r-contrast",
      "r-body-aniso",
      "r-tail-aniso",
      "r-scale",
    ];
    const map = Object.fromEntries(ids.map((id) => [id, { textContent: "", className: "" }]));
    const doc = { getElementById: (id) => map[id] };
    const els = {
      bandBadge: { textContent: "", className: "" },
      statusEl: { textContent: "" },
    };
    const snap = {
      width: 64,
      height: 64,
      tailWidth: 72,
      tailHeight: 12,
      readouts: {
        turingUnstable: true,
        kMin: 0.27,
        kMax: 0.82,
        diffusionRatio: 20,
        criticalDiffusionRatio: 8.57,
        fastestWavelength: 12.91,
        measuredWavelength: 12.52,
        contrast: 1.5,
        bodyAnisotropy: 0.09,
        tailTipAnisotropy: 1.0,
        scale: 1.0,
        elapsed: 19.0,
      },
    };
    updateReadouts(doc, els, { isGrayScott: false }, snap);
    assert.equal(map["r-state"].textContent, "Turing unstable");
    assert.equal(map["r-ratio"].textContent, "20.00");
    assert.equal(map["r-tail-aniso"].textContent, "1.00");
    assert.ok(els.statusEl.textContent.includes("64×64"));
  });

  // Synchronizes slider inputs, labels, visibility flags, and ARIA attributes from a snapshot.
  it("synchronizes sliders and ARIA states from a snapshot", () => {
    const tabBtns = [
      { dataset: { tab: "leopard" }, attrs: {}, setAttribute(k, v) { this.attrs[k] = v; } },
      { dataset: { tab: "mitosis" }, attrs: {}, setAttribute(k, v) { this.attrs[k] = v; } },
    ];
    const coatBtns = [
      { dataset: { coat: "leopard" }, attrs: {}, setAttribute(k, v) { this.attrs[k] = v; } },
      { dataset: { coat: "zebra" }, attrs: {}, setAttribute(k, v) { this.attrs[k] = v; } },
    ];
    const doc = {
      querySelectorAll: (sel) => (sel.includes(".tabs") ? tabBtns : coatBtns),
    };
    const els = {
      ratioSlider: { value: "" },
      ratioVal: { textContent: "" },
      ratioWrap: { hidden: true },
      feedSlider: { value: "" },
      feedVal: { textContent: "" },
      feedWrap: { hidden: true },
      killSlider: { value: "" },
      killVal: { textContent: "" },
      killWrap: { hidden: true },
      growthSlider: { value: "" },
      growthVal: { textContent: "" },
      playBtn: { textContent: "" },
    };
    const state = { isGrayScott: true, playing: false, tab: "mitosis", preset: "zebra" };
    const snap = { readouts: { diffusionRatio: 2.0, paramA: 0.042, paramB: 0.06 } };

    syncControlsFromSnap(doc, els, state, snap, 0.004);
    assert.equal(els.ratioVal.textContent, "2.0");
    assert.equal(els.feedVal.textContent, "0.042");
    assert.equal(els.killVal.textContent, "0.0600");
    assert.equal(els.growthVal.textContent, "0.004");
    assert.equal(els.feedWrap.hidden, false);
    assert.equal(els.playBtn.textContent, "Play");
    assert.equal(tabBtns[1].attrs["aria-selected"], "true");
    assert.equal(coatBtns[1].attrs["aria-pressed"], "true");

    state.isGrayScott = false;
    state.playing = true;
    updateControlsVisibility(doc, els, state);
    assert.equal(els.feedWrap.hidden, true);
    assert.equal(els.playBtn.textContent, "Pause");
  });
});
