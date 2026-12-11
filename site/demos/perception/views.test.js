import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { defaultState } from "./state.js";
import { setupCanvas } from "./canvas.js";
import { syncTabsAndVisibility } from "./controls.js";
import { drawSdtDistributions, drawSdtRoc, renderDetectionView } from "./sdt-view.js";
import {
  createUserStaircase,
  drawStaircaseChart,
  handlePatchChoice,
  renderStaircaseView,
  renderUserPatches,
} from "./staircase-view.js";
import {
  createUserRt,
  drawHickChart,
  drawReactionDistributions,
  handleLampTap,
  renderReactionView,
  startUserRtTrial,
  updateUserRtReadout,
} from "./reaction-view.js";
import { drawCortexSheet, drawVisualField, renderRetinotopyView } from "./retinotopy-view.js";

function makeStubCanvas() {
  const ctx = {
    setTransform() {},
    clearRect() {},
    fillRect() {},
    beginPath() {},
    closePath() {},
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
  return {
    width: 0,
    height: 0,
    getBoundingClientRect: () => ({ width: 520, height: 260 }),
    getContext: () => ctx,
  };
}

function makeStubElement(id) {
  if (id.endsWith("-canvas")) return makeStubCanvas();
  const classes = new Set();
  const attrs = new Map();
  return {
    id,
    value: "",
    textContent: "",
    className: "",
    hidden: false,
    style: {},
    dataset: {},
    classList: {
      add: (c) => classes.add(c),
      remove: (c) => classes.delete(c),
      has: (c) => classes.has(c),
    },
    setAttribute: (k, v) => attrs.set(k, v),
    getAttribute: (k) => attrs.get(k),
  };
}

function withStubDom(fn) {
  const els = new Map();
  const tabBtns = [
    { ...makeStubElement("tab-0"), dataset: { preset: "cautious-vs-bold" } },
    { ...makeStubElement("tab-1"), dataset: { preset: "staircase" } },
  ];
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  globalThis.window = { devicePixelRatio: 2 };
  globalThis.document = {
    getElementById(id) {
      if (!els.has(id)) els.set(id, makeStubElement(id));
      return els.get(id);
    },
    querySelectorAll() {
      return tabBtns;
    },
  };
  try {
    return fn(els, tabBtns);
  } finally {
    globalThis.document = prevDoc;
    globalThis.window = prevWin;
  }
}

describe("perceptionDemoViews", () => {
  // Configures canvas DPR dimensions and synchronises tab selection and section visibility.
  it("sets up canvas resolution and syncs tab visibility", () => {
    withStubDom((els, tabs) => {
      const canvas = makeStubCanvas();
      const { w, h } = setupCanvas(canvas);
      assert.equal(w, 520);
      assert.equal(h, 260);
      assert.equal(canvas.width, 1040);

      syncTabsAndVisibility(defaultState("staircase"));
      assert.equal(tabs[0].getAttribute("aria-selected"), "false");
      assert.equal(tabs[1].getAttribute("aria-selected"), "true");
      assert.equal(els.get("view-staircase").hidden, false);
      assert.equal(els.get("view-detection").hidden, true);
    });
  });

  // Renders SDT distributions, ROC curve and readouts into DOM elements.
  it("renders sdt detection view and both canvases", () => {
    withStubDom((els) => {
      const sdtRes = {
        dPrime: 2.0,
        auc: 0.921,
        observerA: { criterion: 0.7, hitRate: 0.618, falseAlarmRate: 0.045, beta: 4.05 },
        observerB: { criterion: -0.7, hitRate: 0.955, falseAlarmRate: 0.382, beta: 0.25 },
        roc: [{ fa: 0, hit: 0 }, { fa: 0.2, hit: 0.85 }, { fa: 1, hit: 1 }],
        pdf: [{ x: -1, noise: 0.4, signal: 0.05 }, { x: 1, noise: 0.05, signal: 0.4 }],
      };
      const fakeApi = { sdtEval: () => sdtRes };
      renderDetectionView(fakeApi, defaultState("cautious-vs-bold"));
      drawSdtDistributions(sdtRes);
      drawSdtRoc(sdtRes);
      assert.equal(els.get("sdt-dprime-val").textContent, "2.00");
      assert.equal(els.get("sdt-auc").textContent, "92.1%");
    });
  });

  // Renders Levitt staircase chart, Weber reference and interactive two-grey-patch clicks.
  it("renders staircase view and advances user patch staircase", () => {
    withStubDom((els) => {
      const scRes = {
        targetProp: 0.707,
        trueStimulus: 0.1,
        estimatedThreshold: 0.105,
        reversalCount: 4,
        history: [
          { trial: 1, stimulus: 0.34, correct: true, reversal: false },
          { trial: 2, stimulus: 0.32, correct: false, reversal: true },
        ],
      };
      const fakeApi = {
        runStaircase: () => scRes,
        weberEval: (i, k, _i0, exp) => ({ jnd: i * k, fechner: 1, stevens: Math.pow(i, exp) }),
        replayStaircase: (resps) => ({
          nextStimulus: 0.22,
          estimatedThreshold: resps.length > 0 ? 0.18 : null,
          reversalCount: resps.length,
          history: [],
        }),
      };
      const userSc = createUserStaircase();
      renderStaircaseView(fakeApi, defaultState("staircase"), userSc);
      drawStaircaseChart(scRes);
      assert.equal(els.get("weber-jnd-ref").textContent, "2.00 g");
      handlePatchChoice(fakeApi, userSc, userSc.lighterSide);
      renderUserPatches(fakeApi, userSc);
      assert.equal(userSc.responses.length, 1);
      assert.equal(els.get("user-sc-trials").textContent, "1");
    });
  });

  // Renders ex-Gaussian reaction distributions, Hick curve and interactive lamp trial flow.
  it("renders reaction time view and handles interactive lamp taps", () => {
    withStubDom((els) => {
      const rtRes = {
        simpleMean: 0.2,
        choiceMean: 0.28,
        decisionTime: 0.08,
        stdError: 0.004,
        hick: Array.from({ length: 8 }, (_, i) => ({ choices: i + 1, rt: 0.2 + 0.15 * Math.log2(i + 2) })),
        pdf: [{ t: 0.18, simple: 8, choice: 1 }, { t: 0.28, simple: 1, choice: 6 }],
        simpleSamples: [0.19, 0.21],
        choiceSamples: [0.27, 0.29],
      };
      const fakeApi = {
        reactionEval: () => rtRes,
        dondersFromSamples: () => ({ simpleMean: 0.2, choiceMean: 0.28, decisionTime: 0.08, stdError: 0.005 }),
      };
      renderReactionView(fakeApi, defaultState("reaction"));
      drawReactionDistributions(rtRes);
      drawHickChart(rtRes);
      assert.equal(els.get("rt-hick-3").textContent, "500 ms");

      const userRt = createUserRt();
      updateUserRtReadout(fakeApi, userRt);
      assert.match(els.get("rt-user-readout").textContent, /No visitor trials/);
      startUserRtTrial(userRt, "simple");
      if (userRt.timerId) clearTimeout(userRt.timerId);
      userRt.phase = "lit";
      userRt.litSide = "left";
      userRt.litAtMs = performance.now() - 210;
      handleLampTap(fakeApi, userRt, "left");
      assert.equal(userRt.simpleSamples.length, 1);
      userRt.choiceSamples.push(0.29);
      updateUserRtReadout(fakeApi, userRt);
      assert.match(els.get("rt-user-readout").textContent, /Donders decision time/);
    });
  });

  // Renders V1 cortical sheet and visual-field scotoma for both single and compare lesion modes.
  it("renders retinotopy view in single and compare lesion modes", () => {
    withStubDom((els) => {
      const fwdRes = {
        projectedCenter: { x: 2.5, y: 1.0, ecc: 2.7, magnification: 5.0 },
        dist10Mm: 46.06,
        points: [{ x: 2.5, y: 1.0, flag: 1 }, { x: 15.0, y: -1.5, flag: 2 }],
      };
      const cmpRes = {
        iou: 0.94,
        countA: 20,
        countB: 21,
        points: [{ x: 3.0, y: 4.0, mask: 3 }, { x: 3.4, y: 4.0, mask: 1 }],
      };
      const fakeApi = {
        retinotopyForward: () => fwdRes,
        retinotopyCompare: () => cmpRes,
      };
      const inter = { drawnBlindPoints: [{ x: 2.0, y: 1.0 }], inverseCandidates: [] };
      const stSingle = defaultState("occipital-pole");
      renderRetinotopyView(fakeApi, stSingle, inter);
      assert.equal(els.get("ret-dist10").textContent, "46.06 mm");

      const stCompare = defaultState("two-lesions");
      renderRetinotopyView(fakeApi, stCompare, inter);
      drawCortexSheet(stCompare, true, []);
      drawVisualField(stCompare, fwdRes, cmpRes, inter.drawnBlindPoints);
      assert.equal(els.get("ret-iou").textContent, "94.0%");
    });
  });
});
