import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

import { ABI_VERSION, ENGINE, EXPORTS, loadPerception, perceptionFromExports } from "../js/engines/perception.js";

const WASM_PATH = new URL("../pkg/simbiguity_perception_wasm.wasm", import.meta.url);

describe("loadPerception", () => {
  // Loads the compiled perception WASM artifact and validates ABI version and exports.
  it("loads compiled wasm and exposes expected abi version", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadPerception(bytes);
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.bridge.abiVersion, ABI_VERSION);
    assert.ok(EXPORTS.includes("perception_retinotopy_compare"));
    const wrapped = perceptionFromExports(api.bridge.exports);
    assert.equal(wrapped.bridge.abiVersion, ABI_VERSION);
  });

  // Verifies Weber JND, equal-variance SDT, Hick law and Donders subtraction through WASM.
  it("evaluates weber sdt staircase and reaction times via wasm", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadPerception(bytes);

    const web = api.weberEval(100.0, 0.02, 10.0, 0.33);
    assert.ok(Math.abs(web.jnd - 2.0) < 1e-12);

    const fromRates = api.sdtFromRates(0.8413, 0.1587);
    assert.ok(Math.abs(fromRates.dPrime - 2.0) <= 0.002);
    assert.ok(Math.abs(fromRates.criterion) <= 1e-6);

    const sdt = api.sdtEval(2.0, 0.7, -0.7, 65);
    assert.ok(sdt.observerB.hitRate > sdt.observerA.hitRate);
    assert.ok(sdt.observerB.falseAlarmRate > sdt.observerA.falseAlarmRate);
    assert.equal(sdt.roc.length, 65);

    const sc = api.runStaircase({ trials: 60, seed: 42 });
    assert.ok(Math.abs(sc.targetProp - Math.SQRT1_2) < 1e-12);
    assert.equal(sc.history.length, 60);

    const rt = api.reactionEval({ trials: 200, seed: 7, hickA: 0.2, hickB: 0.15 });
    assert.ok(Math.abs(rt.hick[2].rt - 0.5) < 1e-12);
    assert.ok(Math.abs(rt.decisionTime * 1000 - 80.0) <= 5.0);
  });

  // Verifies V1 cortical distance, forward lesion scotoma and equivalent lesion compare via WASM.
  it("evaluates retinotopy forward compare and inverse via wasm", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadPerception(bytes);

    const fwd = api.retinotopyForward({ hemisphere: "left", uMm: 18.0, vMm: -3.0, radiusMm: 10.0 });
    assert.ok(Math.abs(fwd.dist10Mm - 46.06) <= 0.05);
    assert.ok(fwd.points.length > 0);
    assert.ok(fwd.points.every((p) => p.x >= 0));

    const cmp = api.retinotopyCompare({
      hemisphere: "left",
      lesionA: { uMm: 36.0, vMm: -27.5, radiusMm: 6.0 },
      lesionB: { uMm: 35.8, vMm: -29.2, radiusMm: 7.6 },
      gridRadiusDeg: 16.0,
      gridStepDeg: 0.5,
    });
    assert.ok(cmp.iou >= 0.9);
  });

  // Surfaces bridged WASM error messages when given invalid parameters.
  it("surfaces wasm error messages on invalid parameters", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadPerception(bytes);
    assert.throws(() => api.weberEval(-10, 0.02), /intensity/);
    assert.throws(() => api.sdtFromRates(0.0, 0.5), /hit_rate/);
  });
});
