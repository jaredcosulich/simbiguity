import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { bioelectricFromExports, loadBioelectric } from "../js/engines/bioelectric.js";

const WASM_PATH = new URL("../pkg/simbiguity_bioelectric_wasm.wasm", import.meta.url);

describe("bioelectricFromExports (WASM)", () => {
  // Exercises the compiled WebAssembly module end-to-end across Head, Heart, and Silent views.
  it("matches physics invariants through compiled wasm binary", async () => {
    const wasmBytes = fs.readFileSync(WASM_PATH);
    const { instance } = await WebAssembly.instantiate(wasmBytes, {});
    const api = bioelectricFromExports(instance.exports);

    // Radial dipole produces zero MEG field while retaining EEG signal.
    const radial = api.evalHead({
      posX: 0, posY: 0.06, posZ: 0,
      momX: 0, momY: 10e-9, momZ: 0,
      model: "shells", reference: "average", gridRes: 15,
    });
    assert.equal(radial.summary.megMaxAbsFt, 0);
    assert.ok(radial.summary.eegMaxUv - radial.summary.eegMinUv > 0.1);

    // Central dipole produces zero MEG and 3x homogeneous sphere potential over infinite medium.
    const centerInf = api.evalHead({
      posX: 0, posY: 0, posZ: 0,
      momX: 10e-9, momY: 0, momZ: 0,
      model: "infinite", reference: "average", gridRes: 11,
    });
    const centerSph = api.evalHead({
      posX: 0, posY: 0, posZ: 0,
      momX: 10e-9, momY: 0, momZ: 0,
      model: "sphere", reference: "average", gridRes: 11,
    });
    assert.equal(centerSph.summary.megMaxAbsFt, 0);
    const ratio = centerSph.summary.eegMaxUv / centerInf.summary.eegMaxUv;
    assert.ok(Math.abs(ratio - 3.0) < 1e-6);

    // Heart obeys Einthoven's law and LA-RA swap inverts Lead I by exactly -1.
    const normalHeart = api.evalHeart({ axisDeg: 60, swap: "none", samples: 64 });
    const swapHeart = api.evalHeart({ axisDeg: 60, swap: "ra-la", samples: 64 });
    assert.ok(Math.abs(normalHeart.peak.einthovenResidual) < 1e-12);
    assert.ok(Math.abs(swapHeart.peak.leadI / normalHeart.peak.leadI + 1.0) < 1e-12);

    // Silent source produces identical readings across all 32 sensors and MNE localizes within 10 mm.
    const silent = api.evalSilent({ trueIdx: 3, silentAmp: 1.5, lambdaScale: 1e-6 });
    assert.equal(silent.summary.sensorCount, 32);
    assert.ok(silent.summary.maxSensorDiffUv < 1e-9);
    assert.ok(silent.summary.mneLocErrorMm <= 10.0);
  });
});

describe("loadBioelectric", () => {
  // Fetches and instantiates the compiled bioelectric wasm module through loadBioelectric.
  it("loads compiled wasm via fetch and evaluates heart leads", async () => {
    const wasmBytes = fs.readFileSync(WASM_PATH);
    const origFetch = globalThis.fetch;
    globalThis.fetch = async () =>
      new Response(wasmBytes, { status: 200, headers: { "content-type": "application/wasm" } });
    try {
      const api = await loadBioelectric("pkg/simbiguity_bioelectric_wasm.wasm");
      const res = api.evalHeart({ axisDeg: 60, swap: "none", samples: 32 });
      assert.ok(Math.abs(res.peak.einthovenResidual) < 1e-12);
    } finally {
      globalThis.fetch = origFetch;
    }
  });
});
