import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { setupCanvas } from "./canvas-utils.js";
import { drawFireflyRing, drawOrderChart } from "./fireflies-view.js";
import { drawMetronomes, drawPairChart } from "./pair-view.js";
import { drawEegTrace, drawSpectrumChart } from "./cortex-view.js";
import { defaultPresetForPanel, syncTabsAndControls, wireEvents } from "./controls.js";
import { defaultState } from "./state.js";

function makeStubCanvas(width = 520, height = 290) {
  const calls = [];
  const grad = { addColorStop() {} };
  const ctx = {
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    font: "",
    textAlign: "left",
    setTransform: (...a) => calls.push(["setTransform", ...a]),
    fillRect: (...a) => calls.push(["fillRect", ...a]),
    strokeRect: (...a) => calls.push(["strokeRect", ...a]),
    createRadialGradient: () => grad,
    beginPath: () => calls.push(["beginPath"]),
    closePath: () => calls.push(["closePath"]),
    moveTo: (...a) => calls.push(["moveTo", ...a]),
    lineTo: (...a) => calls.push(["lineTo", ...a]),
    arc: (...a) => calls.push(["arc", ...a]),
    stroke: () => calls.push(["stroke"]),
    fill: () => calls.push(["fill"]),
    fillText: (...a) => calls.push(["fillText", ...a]),
    setLineDash: (...a) => calls.push(["setLineDash", ...a]),
  };
  return {
    width: 0,
    height: 0,
    clientWidth: width,
    clientHeight: height,
    calls,
    getBoundingClientRect: () => ({ width, height }),
    getContext: () => ctx,
  };
}

function makeStubEl(id, extra = {}) {
  const listeners = new Map();
  const attrs = new Map();
  return {
    id,
    value: "",
    checked: false,
    hidden: false,
    textContent: "",
    dataset: {},
    ...extra,
    setAttribute: (k, v) => attrs.set(k, v),
    getAttribute: (k) => attrs.get(k),
    addEventListener: (type, fn) => {
      if (!listeners.has(type)) listeners.set(type, []);
      listeners.get(type).push(fn);
    },
    trigger: (type, event = {}) => {
      for (const fn of listeners.get(type) || []) fn(event);
    },
  };
}

describe("setupCanvas", () => {
  // Sizes backing store with clamped minimum dimensions and applies DPR transform.
  it("computes logical dimensions and configures 2d context transform", () => {
    const c = makeStubCanvas(100, 90);
    const { w, h } = setupCanvas(c);
    assert.equal(w, 240);
    assert.equal(h, 180);
    assert.equal(c.width, 240);
    assert.equal(c.height, 180);
  });
});

describe("rhythmsCanvasViews", () => {
  // Draws firefly ring and order chart both above and below critical coupling.
  it("renders firefly ring and order chart without errors", () => {
    const ring = makeStubCanvas();
    const chart = makeStubCanvas();
    const snap = {
      r: 0.76,
      psi: 0.4,
      criticalCoupling: 1.0,
      theoreticalOrder: 0.76,
      phases: [0.0, 0.2, 3.14, 5.9],
      history: [
        { t: 0, r: 0.1 },
        { t: 7, r: 0.72 },
        { t: 14, r: 0.76 },
      ],
    };
    drawFireflyRing(ring, snap);
    drawOrderChart(chart, snap, 2.4);
    assert.ok(ring.calls.some((c) => c[0] === "fillText" && c[1] === "r = 0.760"));
    assert.ok(chart.calls.some((c) => c[0] === "fillText" && String(c[1]).includes("theory r∞")));

    const lowChart = makeStubCanvas();
    drawOrderChart(lowChart, { ...snap, theoreticalOrder: 0.0, r: 0.08 }, 0.4);
    assert.ok(lowChart.calls.some((c) => c[0] === "stroke"));
  });

  // Draws two metronomes and phase difference chart for locked and beating regimes.
  it("renders metronomes and pair chart for locked and beating regimes", () => {
    const metro = makeStubCanvas();
    const chart = makeStubCanvas();
    const snap = {
      isLocked: true,
      lockedPhase: Math.PI / 6,
      beatPeriod: null,
      theta1: 1.2,
      theta2: 0.7,
      phi: 0.5,
      history: [
        { t: 0, theta1: 0, theta2: 0, phi: 1.4 },
        { t: 5, theta1: 5, theta2: 4.5, phi: -3.0 },
        { t: 10, theta1: 10, theta2: 9.5, phi: 3.0 },
        { t: 18, theta1: 18, theta2: 17.5, phi: 0.52 },
      ],
    };
    drawMetronomes(metro, snap, false);
    drawPairChart(chart, snap);
    assert.ok(metro.calls.some((c) => c[0] === "fillText" && String(c[1]).includes("in-phase")));
    assert.ok(chart.calls.some((c) => c[0] === "fillText" && String(c[1]).includes("φ* =")));

    const antiMetro = makeStubCanvas();
    drawMetronomes(antiMetro, { ...snap, lockedPhase: null }, true);
    assert.ok(
      antiMetro.calls.some((c) => c[0] === "fillText" && String(c[1]).includes("anti-phase")),
    );
  });

  // Draws cortical EEG waveform and 0 to 40 Hz power spectrum with peak annotation.
  it("renders cortex eeg trace and power spectrum chart", () => {
    const eeg = makeStubCanvas();
    const psd = makeStubCanvas();
    const snap = {
      peakFreqHz: 10.7,
      alphaBandShare: 0.9,
      vMinMv: 2.0,
      vMaxMv: 8.4,
      vMeanMv: 5.2,
      peakToPeakMv: 6.4,
      trace: [
        { t: 0.0, v: 5.0 },
        { t: 0.5, v: 8.2 },
        { t: 1.0, v: 2.2 },
        { t: 2.0, v: 5.4 },
      ],
      spectrum: [
        { freqHz: 1.0, power: 0.1 },
        { freqHz: 10.7, power: 12.0 },
        { freqHz: 20.0, power: 0.2 },
      ],
    };
    drawEegTrace(eeg, snap);
    drawSpectrumChart(psd, snap);
    assert.ok(eeg.calls.some((c) => c[0] === "stroke"));
    assert.ok(psd.calls.some((c) => c[0] === "fillText" && c[1] === "peak 10.7 Hz"));
  });
});

describe("rhythmsControls", () => {
  // Maps each panel identifier to its default preset.
  it("maps panel ids to default presets", () => {
    assert.equal(defaultPresetForPanel("fireflies"), "synchronised");
    assert.equal(defaultPresetForPanel("pair"), "locked-in-phase");
    assert.equal(defaultPresetForPanel("cortex"), "alpha");
  });

  // Synchronises tab selection, section visibility, sliders, and wired interaction handlers.
  it("syncs control states and handles tab preset slider and play events", () => {
    const ids = [
      "preset-summary",
      "k-slider",
      "k-val",
      "gamma-slider",
      "gamma-val",
      "pair-k-slider",
      "pair-k-val",
      "pair-dw-slider",
      "pair-dw-val",
      "pair-anti",
      "cortex-input-slider",
      "cortex-input-val",
      "cortex-noise-slider",
      "cortex-noise-val",
    ];
    const map = new Map(ids.map((id) => [id, makeStubEl(id)]));
    const tabBtns = [
      makeStubEl("tab-ff", { dataset: { panel: "fireflies" } }),
      makeStubEl("tab-pair", { dataset: { panel: "pair" } }),
      makeStubEl("tab-cortex", { dataset: { panel: "cortex" } }),
    ];
    const sections = [
      makeStubEl("sec-ff", { dataset: { panel: "fireflies" } }),
      makeStubEl("sec-pair", { dataset: { panel: "pair" } }),
      makeStubEl("sec-cortex", { dataset: { panel: "cortex" } }),
    ];
    const presetBtns = [makeStubEl("pre-beating", { dataset: { preset: "beating" } })];
    const playBtns = [makeStubEl("play-1")];
    const root = {
      getElementById: (id) => map.get(id),
      querySelectorAll: (sel) => {
        if (sel === ".tabs button[data-panel]") return tabBtns;
        if (sel === ".panel-section") return sections;
        if (sel === "button[data-preset]") return presetBtns;
        if (sel === ".play-toggle") return playBtns;
        return [];
      },
    };
    const win = makeStubEl("window", { location: { hash: "#panel=cortex&input=600" } });

    let state = defaultState("synchronised");
    let playing = false;
    let renders = 0;
    let syncs = 0;
    let stops = 0;
    let starts = 0;

    syncTabsAndControls(state, false, root);
    assert.equal(tabBtns[0].getAttribute("aria-selected"), "true");
    assert.equal(sections[0].hidden, false);
    assert.equal(sections[1].hidden, true);
    assert.equal(map.get("k-val").textContent, "2.40");
    assert.equal(playBtns[0].textContent, "Play live");

    wireEvents({
      getState: () => state,
      setState: (s) => {
        state = s;
      },
      isPlaying: () => playing,
      stopLive: () => {
        playing = false;
        stops++;
      },
      startLive: () => {
        playing = true;
        starts++;
      },
      renderStatic: () => {
        renders++;
      },
      syncControls: () => {
        syncs++;
      },
      root,
      win,
    });

    tabBtns[1].trigger("click");
    assert.equal(state.panel, "pair");
    assert.equal(state.preset, "locked-in-phase");

    presetBtns[0].trigger("click");
    assert.equal(state.preset, "beating");

    map.get("k-slider").trigger("input", { target: { value: "1.5" } });
    assert.equal(state.k, 1.5);
    map.get("gamma-slider").trigger("input", { target: { value: "0.7" } });
    assert.equal(state.gamma, 0.7);
    map.get("pair-k-slider").trigger("input", { target: { value: "1.1" } });
    map.get("pair-dw-slider").trigger("input", { target: { value: "0.2" } });
    map.get("pair-anti").trigger("change", { target: { checked: true } });
    assert.equal(state.antiPhase, true);
    map.get("cortex-input-slider").trigger("input", { target: { value: "400" } });
    map.get("cortex-noise-slider").trigger("input", { target: { value: "2.0" } });
    assert.equal(state.input, 400);
    assert.equal(state.cortexNoise, 2.0);

    playBtns[0].trigger("click");
    assert.equal(starts, 1);
    map.get("k-slider").trigger("input", { target: { value: "2.0" } });
    assert.equal(syncs, 1);
    playBtns[0].trigger("click");
    assert.ok(stops >= 3);

    win.trigger("hashchange");
    assert.equal(state.panel, "cortex");
    assert.equal(state.input, 600);
    assert.ok(renders >= 9);
  });
});
