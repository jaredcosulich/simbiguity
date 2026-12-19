// Unit tests for site/js/engines/perception.js: ABI encoders, output decoders,
// F64 scratch allocation/freeing, API wrappers, and loader ABI verification.

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  decodeReactionOutput,
  decodeRetinotopyCompareOutput,
  decodeRetinotopyForwardOutput,
  decodeRetinotopyInverseOutput,
  decodeSdtOutput,
  decodeStaircaseReplayOutput,
  decodeStaircaseRunOutput,
  encodeHemisphere,
  encodeMonocularEye,
  loadPerception,
  perceptionFromExports,
} from "./perception.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

describe("perception encoders and decoders", () => {
  // Encodes hemisphere and monocular eye strings into the integer codes expected by WASM.
  it("encodes hemisphere and monocular eye names", () => {
    assert.equal(encodeHemisphere("left"), 0);
    assert.equal(encodeHemisphere("right"), 1);
    assert.equal(encodeMonocularEye("none"), 0);
    assert.equal(encodeMonocularEye("left"), 1);
    assert.equal(encodeMonocularEye("right"), 2);
  });

  // Decodes SDT, staircase run, staircase replay, reaction, and retinotopy buffers into structured objects.
  it("decodes sdt staircase reaction and retinotopy buffers", () => {
    const sdt = decodeSdtOutput([0.8, 0.2, 1.1, 0.6, 0.1, 1.5, 0.85, 0.86, 1, 0.2, 0.8, 1, 0.0, 0.3, 0.4], 1.5, 0.2, 0.5);
    assert.equal(sdt.dPrime, 1.5);
    assert.equal(sdt.observerA.hitRate, 0.8);
    assert.equal(sdt.roc.length, 1);
    assert.equal(sdt.pdf.length, 1);

    const run = decodeStaircaseRunOutput([0.707, 0.08, 0.082, 0.71, 6, 1, 0.35, 1.0, 0.0]);
    assert.equal(run.reversalCount, 6);
    assert.equal(run.history[0].correct, true);
    assert.equal(run.history[0].reversal, false);

    const replay = decodeStaircaseReplayOutput([0.22, Number.NaN, 2, 1, 0.24, 0.0, 1.0]);
    assert.equal(replay.estimatedThreshold, null);
    assert.equal(replay.history[0].reversal, true);

    const rx = decodeReactionOutput([
      0.2, 0.3, 0.1, 0.01, 0.19, 0.29,
      0.2, 0.25, 0.3, 0.33, 0.36, 0.38, 0.4, 0.42,
      1, 0.1, 2.0, 1.5,
      1, 0.21, 0.31,
    ]);
    assert.equal(rx.hick.length, 8);
    assert.equal(rx.pdf.length, 1);
    assert.deepEqual(rx.simpleSamples, [0.21]);
    assert.deepEqual(rx.choiceSamples, [0.31]);

    const fwd = decodeRetinotopyForwardOutput([2.0, -1.0, 5.0, 3.2, 14.0, 1, 1.0, 2.0, 1]);
    assert.equal(fwd.projectedCenter.ecc, 5.0);
    assert.equal(fwd.points.length, 1);

    const inv = decodeRetinotopyInverseOutput([1, 1.0, 12.0, 0.0, 7.0, 0.9, 0.0]);
    assert.equal(inv[0].hemisphere, "right");
    assert.equal(inv[0].extendsBeyond, false);

    const cmp = decodeRetinotopyCompareOutput([0.75, 10, 12, 1, 0.5, -0.5, 3]);
    assert.equal(cmp.iou, 0.75);
    assert.equal(cmp.countA, 10);
    assert.equal(cmp.points[0].mask, 3);
  });
});

describe("perceptionFromExports and loadPerception", () => {
  // Exercises every perception bridge method and verifies F64 scratch buffers are freed cleanly.
  it("invokes every perception api method and frees allocated f64 buffers", () => {
    const mem = new ArrayBuffer(8192);
    let outLen = 0;
    const allocs = [];
    const frees = [];
    let nextPtr = 2048;

    const writeOut = (vals) => {
      new Float64Array(mem, 64, vals.length).set(vals);
      outLen = vals.length;
      return 0;
    };

    const w = { memory: { buffer: mem } };
    for (const name of EXPORTS) w[name] = () => 0;
    Object.assign(w, {
      perception_abi_version: () => ABI_VERSION,
      perception_out_ptr: () => 64,
      perception_out_len: () => outLen,
      perception_alloc_f64: (n) => {
        const ptr = nextPtr;
        nextPtr += n * 8;
        allocs.push([ptr, n]);
        return ptr;
      },
      perception_free_f64: (ptr, n) => { frees.push([ptr, n]); },
      perception_weber_eval: () => writeOut([0.5, 1.2, 2.3]),
      perception_sdt_eval: () => writeOut([0.8, 0.2, 1.0, 0.7, 0.1, 1.3, 0.85, 0.85, 0, 0]),
      perception_sdt_from_rates: () => writeOut([1.5, 0.1, 1.1, 0.85]),
      perception_staircase_run: () => writeOut([0.7, 0.08, 0.08, 0.7, 4, 0]),
      perception_staircase_replay: () => writeOut([0.2, 0.18, 2, 0]),
      perception_reaction_eval: () => writeOut([0.2, 0.3, 0.1, 0.01, 0.2, 0.3, 1, 2, 3, 4, 5, 6, 7, 8, 0, 0]),
      perception_donders_from_samples: () => writeOut([0.2, 0.32, 0.12, 0.01]),
      perception_retinotopy_point: () => writeOut([0, 10, 2, 4.5]),
      perception_retinotopy_forward: () => writeOut([Number.NaN, 0, 0, 0, 12, 0]),
      perception_retinotopy_inverse: () => writeOut([0]),
      perception_retinotopy_compare: () => writeOut([0.5, 4, 4, 0]),
    });

    const api = perceptionFromExports(w);
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.bridge.abiVersion, ABI_VERSION);
    assert.equal(api.weberEval(10, 0.05).jnd, 0.5);
    assert.equal(api.sdtEval(1.5, 0.1, 0.2).auc, 0.85);
    assert.equal(api.sdtFromRates(0.8, 0.2).dPrime, 1.5);
    assert.equal(api.runStaircase().reversalCount, 4);
    assert.equal(api.replayStaircase([true, false]).estimatedThreshold, 0.18);
    assert.equal(api.reactionEval().decisionTime, 0.1);
    assert.equal(api.dondersFromSamples([0.2], [0.32]).decisionTime, 0.12);
    assert.equal(api.retinotopyPoint(5, 0).hemisphere, "left");
    assert.equal(api.retinotopyForward().projectedCenter, null);
    assert.deepEqual(api.retinotopyInverse([{ x: 1, y: 2 }]), []);
    assert.equal(
      api.retinotopyCompare({
        lesionA: { uMm: 10, vMm: 0, radiusMm: 5 },
        lesionB: { uMm: 11, vMm: 0, radiusMm: 5 },
      }).iou,
      0.5,
    );
    assert.equal(frees.length, allocs.length);
    assert.ok(allocs.length >= 4);
  });

  // Verifies loadPerception rejects non-bridge WASM bytes with BridgeVersionError.
  it("rejects non-bridge wasm bytes via loadPerception", async () => {
    await assert.rejects(() => loadPerception(EMPTY_WASM), BridgeVersionError);
  });
});
