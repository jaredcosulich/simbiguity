import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  decodeReactionOutput,
  decodeRetinotopyCompareOutput,
  decodeRetinotopyForwardOutput,
  decodeRetinotopyInverseOutput,
  decodeSdtOutput,
  decodeStaircaseReplayOutput,
  decodeStaircaseRunOutput,
  encodeHemisphere,
  encodeMonocularEye,
} from "../../js/engines/perception.js";

describe("perceptionCodecs", () => {
  // Encodes hemisphere and monocular eye enum strings to expected ABI integers.
  it("encodes hemisphere and eye enums to abi codes", () => {
    assert.equal(encodeHemisphere("left"), 0);
    assert.equal(encodeHemisphere("right"), 1);
    assert.equal(encodeMonocularEye("none"), 0);
    assert.equal(encodeMonocularEye("left"), 1);
    assert.equal(encodeMonocularEye("right"), 2);
  });

  // Decodes SDT flat output buffer into observers, ROC points and PDF samples.
  it("decodes sdt evaluation buffer", () => {
    const raw = [
      0.62, 0.045, 4.05, 0.955, 0.38, 0.25, 0.921, 0.921,
      2, 0.0, 0.0, 1.0, 1.0,
      1, 0.0, 0.24, 0.24,
    ];
    const out = decodeSdtOutput(raw, 2.0, 0.7, -0.7);
    assert.equal(out.observerA.criterion, 0.7);
    assert.equal(out.observerB.hitRate, 0.955);
    assert.equal(out.roc.length, 2);
    assert.equal(out.pdf.length, 1);
  });

  // Decodes staircase run and replay buffers including NaN-to-null threshold handling.
  it("decodes staircase run and replay buffers", () => {
    const run = decodeStaircaseRunOutput([0.707, 0.1, 0.11, 0.71, 3, 2, 0.3, 1, 0, 0.28, 0, 1]);
    assert.equal(run.reversalCount, 3);
    assert.equal(run.history.length, 2);
    assert.equal(run.history[1].correct, false);
    assert.equal(run.history[1].reversal, true);

    const replay = decodeStaircaseReplayOutput([0.22, Number.NaN, 0, 1, 0.24, 1, 0]);
    assert.equal(replay.nextStimulus, 0.22);
    assert.equal(replay.estimatedThreshold, null);
    assert.equal(replay.history.length, 1);
  });

  // Decodes reaction-time evaluation buffer into Hick curve, PDFs and paired samples.
  it("decodes reaction evaluation buffer", () => {
    const raw = [
      0.2, 0.28, 0.08, 0.004, 0.2, 0.28,
      0.35, 0.44, 0.5, 0.55, 0.59, 0.62, 0.65, 0.68,
      1, 0.2, 5.0, 2.0,
      2, 0.19, 0.27, 0.21, 0.29,
    ];
    const out = decodeReactionOutput(raw);
    assert.equal(out.hick.length, 8);
    assert.equal(out.hick[2].rt, 0.5);
    assert.equal(out.pdf.length, 1);
    assert.deepEqual(out.simpleSamples, [0.19, 0.21]);
    assert.deepEqual(out.choiceSamples, [0.27, 0.29]);
  });

  // Decodes forward, inverse and compare retinotopy flat buffers cleanly.
  it("decodes retinotopy forward inverse and compare buffers", () => {
    const fwd = decodeRetinotopyForwardOutput([2.0, 1.0, 2.24, 5.8, 46.06, 1, 2.0, 1.0, 1]);
    assert.equal(fwd.projectedCenter.x, 2.0);
    assert.equal(fwd.points.length, 1);

    const fwdOut = decodeRetinotopyForwardOutput([Number.NaN, Number.NaN, Number.NaN, Number.NaN, 46.06, 0]);
    assert.equal(fwdOut.projectedCenter, null);

    const inv = decodeRetinotopyInverseOutput([1, 1, 20, 5, 6, 0.95, 1]);
    assert.equal(inv.length, 1);
    assert.equal(inv[0].hemisphere, "right");
    assert.equal(inv[0].extendsBeyond, true);

    const cmp = decodeRetinotopyCompareOutput([0.96, 40, 42, 1, 3.0, 4.0, 3]);
    assert.equal(cmp.iou, 0.96);
    assert.equal(cmp.countA, 40);
    assert.equal(cmp.points[0].mask, 3);
  });
});
