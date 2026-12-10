import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import {
  ABI_VERSION,
  ELECTRODE_NAMES,
  EXPORTS,
  bioelectricFromExports,
  decodeHeadOutput,
  decodeHeartOutput,
  decodeSilentOutput,
  loadBioelectric,
} from "./bioelectric.js";
import { BridgeVersionError } from "./bridge.js";

function fakeBioelectricExports(version = ABI_VERSION, overrides = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const exports = { memory };
  for (const name of EXPORTS) exports[name] = () => 0;
  exports.bioelectric_abi_version = () => version;
  return Object.assign(exports, overrides);
}

describe("decodeHeadOutput", () => {
  // Decodes summary metrics, 19 named electrodes, and EEG/MEG square grids.
  it("decodes summary 19 electrodes and both grids from flat buffer", () => {
    const res = 2;
    const buf = new Float64Array(6 + 19 * 3 + 2 * res * res);
    buf.set([res, -1.5, 2.5, 40.0, 0.25, 62.0], 0);
    buf.set([0.1, -0.2, 1.25], 6); // Fp1
    const gridStart = 6 + 19 * 3;
    buf.set([1, 2, 3, 4], gridStart);
    buf.set([5, 6, 7, 8], gridStart + 4);

    const out = decodeHeadOutput(buf);
    assert.equal(out.summary.gridRes, 2);
    assert.equal(out.summary.eegMinUv, -1.5);
    assert.equal(out.summary.megMaxAbsFt, 40.0);
    assert.equal(out.electrodes.length, ELECTRODE_NAMES.length);
    assert.deepEqual(out.electrodes[0], { name: "Fp1", u: 0.1, v: -0.2, uv: 1.25 });
    assert.deepEqual(Array.from(out.eegGrid), [1, 2, 3, 4]);
    assert.deepEqual(Array.from(out.megGrid), [5, 6, 7, 8]);
  });
});

describe("decodeHeartOutput", () => {
  // Decodes peak 6-lead values, residual, axis, and interleaved P-QRS-T traces.
  it("decodes peak leads and interleaved six-lead waveform traces", () => {
    const buf = new Float64Array([
      0.5, 1.0, 0.5, -0.75, 0.0, 0.75, 0.0, 60.0,
      0.1, 0.2, 0.1, -0.15, 0.0, 0.15,
      0.4, 0.8, 0.4, -0.6, 0.0, 0.6,
    ]);
    const out = decodeHeartOutput(buf);
    assert.equal(out.peak.leadII, 1.0);
    assert.equal(out.peak.estimatedAxisDeg, 60.0);
    assert.deepEqual(Array.from(out.traces.leadI), [0.1, 0.4]);
    assert.deepEqual(Array.from(out.traces.aVF), [0.15, 0.6]);
  });
});

describe("decodeSilentOutput", () => {
  // Decodes summary, sensor voltage pairs, and 3-component true/combined/MNE dipoles.
  it("decodes summary sensors and source dipole triplets", () => {
    const buf = new Float64Array([
      1, 1, 1e-15, 12.0, 10.0, 15.6, 0.0, 0,
      0.01, 0.09, 0.02, 1.2, 1.2,
      0.01, 0.07, 0.01, 10, 0, 0, 11, 2, -1, 9.9, 0.1, 0,
    ]);
    const out = decodeSilentOutput(buf);
    assert.equal(out.summary.sensorCount, 1);
    assert.equal(out.summary.sourceCount, 1);
    assert.equal(out.sensors.length, 1);
    assert.equal(out.sensors[0].vTrueUv, 1.2);
    assert.deepEqual(out.sources[0].trueMoment, [10, 0, 0]);
    assert.deepEqual(out.sources[0].combinedMoment, [11, 2, -1]);
  });
});

describe("bioelectricFromExports", () => {
  // Refuses an incompatible ABI version with BridgeVersionError.
  it("refuses unsupported abi version", () => {
    assert.throws(
      () => bioelectricFromExports(fakeBioelectricExports(99)),
      (err) => err instanceof BridgeVersionError,
    );
  });

  // Propagates WASM lastError text when an evaluation returns zero.
  it("throws wasm error message when eval returns zero", () => {
    const msg = new TextEncoder().encode("dipole outside head");
    const w = fakeBioelectricExports(ABI_VERSION, {
      bioelectric_head_eval: () => 0,
      bioelectric_last_error_ptr: () => 16,
      bioelectric_last_error_len: () => msg.length,
    });
    new Uint8Array(w.memory.buffer, 16, msg.length).set(msg);
    const api = bioelectricFromExports(w);
    assert.throws(
      () => api.evalHead({ posX: 1, posY: 0, posZ: 0, momX: 1, momY: 0, momZ: 0 }),
      /dipole outside head/,
    );
  });

  // Exercises the compiled WebAssembly module end-to-end across Head, Heart, and Silent views.
  it("matches physics invariants through compiled wasm binary", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../../pkg/simbiguity_bioelectric_wasm.wasm", import.meta.url),
    );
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
    const wasmBytes = fs.readFileSync(
      new URL("../../pkg/simbiguity_bioelectric_wasm.wasm", import.meta.url),
    );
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
