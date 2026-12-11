import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DEFAULT_STATE } from "./state.js";
import { renderFilterView } from "./filter-view.js";
import { renderAliasView } from "./alias-view.js";
import { renderEpochsView } from "./epochs-view.js";
import { renderSyncView } from "./sync-view.js";

function makeStubCanvas() {
  const ctx = {
    clearRect() {},
    fillRect() {},
    beginPath() {},
    moveTo() {},
    lineTo() {},
    arc() {},
    stroke() {},
    fill() {},
    fillText() {},
    save() {},
    restore() {},
    translate() {},
    rotate() {},
    setLineDash() {},
  };
  return { width: 560, height: 290, getContext: () => ctx };
}

function withStubDocument(fn) {
  const elements = new Map();
  const prev = globalThis.document;
  globalThis.document = {
    getElementById(id) {
      if (!elements.has(id)) {
        elements.set(id, id.endsWith("-canvas") ? makeStubCanvas() : { textContent: "", className: "" });
      }
      return elements.get(id);
    },
  };
  try {
    return fn(elements);
  } finally {
    globalThis.document = prev;
  }
}

describe("renderFilterView", () => {
  // Populates filter stat cards, insight text, and draws trace and PSD canvases.
  it("renders filter view stats and insight copy into DOM elements", () => {
    withStubDocument((els) => {
      renderFilterView(
        {
          summary: {
            rateHz: 200,
            filteredPeakHz: 10.0,
            corrRaw: 0.35,
            corrFiltered: 0.94,
            rawHumPower: 1.5,
            filteredHumPower: 0.001,
            rawAlphaPower: 0.5,
            filteredAlphaPower: 0.48,
          },
          clean: [0, 1, 0, -1],
          raw: [0.5, 2.0, -0.5, -2.0],
          filtered: [0, 0.95, 0, -0.95],
          psdFreqs: [0, 10, 50],
          rawPsd: [0.01, 0.5, 1.5],
          filteredPsd: [0.01, 0.48, 0.001],
        },
        DEFAULT_STATE,
      );
      assert.equal(els.get("stat-filt-peak").textContent, "10.0 Hz");
      assert.match(els.get("filter-insight").textContent, /50 Hz notch/);
    });
  });
});

describe("renderAliasView", () => {
  // Populates alias warning banner, stats, trace dots, and Welch PSD canvas.
  it("renders alias view ghost banner and frequency readouts", () => {
    withStubDocument((els) => {
      renderAliasView({
        summary: { toneHz: 130, rateHz: 200, nyquistHz: 100, aliasHz: 70, psdPeakHz: 70.3 },
        denseTrue: [0, 1, 0, -1],
        denseGhost: [0, -1, 0, 1],
        dots: [{ t: 0, y: 0 }, { t: 0.005, y: -0.8 }],
        psdFreqs: [0, 70, 100],
        psdPower: [0.01, 0.5, 0.01],
      });
      assert.equal(els.get("alias-banner").className, "banner banner-warn");
      assert.equal(els.get("stat-a-alias").textContent, "70.0 Hz");
    });
  });
});

describe("renderEpochsView", () => {
  // Populates trial averaging stats, evoked response trace, root-N law plot, and insight copy.
  it("renders trial averaging readouts and root-N insight text", () => {
    withStubDocument((els) => {
      renderEpochsView({
        summary: {
          epochLen: 160,
          baselineLen: 40,
          numTrials: 100,
          noiseAmp: 2.0,
          singleRms: 1.98,
          avgRms: 0.20,
          theoreticalRms: 0.20,
          singleSnr: 0.50,
          avgSnr: 5.00,
        },
        trueErp: [0, 0.2, 1.0, 0.2],
        trial1: [1.5, -1.0, 2.0, -0.5],
        avgN: [0.02, 0.21, 0.99, 0.19],
        curve: [
          { k: 1, measuredRms: 1.98, theoreticalRms: 2.0 },
          { k: 100, measuredRms: 0.20, theoreticalRms: 0.20 },
        ],
      });
      assert.equal(els.get("stat-e-rmsn").textContent, "0.200");
      assert.match(els.get("epochs-insight").textContent, /N = 100/);
    });
  });
});

describe("renderSyncView", () => {
  // Populates synchrony stats, paired waveforms, polar phase circle, and insight copy.
  it("renders synchrony stats and polar phase circle", () => {
    withStubDocument((els) => {
      renderSyncView({
        summary: {
          plv: 0.998,
          coherenceAt10Hz: 1.0,
          maxXcorr: 0.98,
          maxXcorrLagMs: -10,
          meanDphiDeg: 45.0,
        },
        traceA: [0, 1, 0, -1],
        traceB: [0.7, 0.7, -0.7, -0.7],
        dphis: [0.78, 0.79, 0.78],
      });
      assert.equal(els.get("stat-s-plv").textContent, "0.998");
      assert.match(els.get("sync-insight").textContent, /clusters tightly/);
    });
  });
});
