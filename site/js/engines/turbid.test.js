import assert from "node:assert/strict";
import { test } from "node:test";

import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  decodeHandOutput,
  decodeHeadOutput,
  decodeSlabOutput,
  turbidFromExports,
} from "./turbid.js";

function makeFakeWasm(payload, ok = 1, errMsg = "bad input") {
  const mem = new WebAssembly.Memory({ initial: 2 });
  const f64View = new Float64Array(mem.buffer, 256, payload.length);
  f64View.set(payload);
  const errBytes = new TextEncoder().encode(errMsg);
  new Uint8Array(mem.buffer, 0, errBytes.length).set(errBytes);

  const exports = {
    memory: mem,
    turbid_abi_version: () => ABI_VERSION,
    turbid_out_ptr: () => 256,
    turbid_out_len: () => (ok ? payload.length : 0),
    turbid_last_error_ptr: () => 0,
    turbid_last_error_len: () => errBytes.length,
    turbid_slab_eval: () => ok,
    turbid_head_eval: () => ok,
    turbid_hand_eval: () => ok,
    turbid_fingerprint: () => 1n,
    turbid_det_probe: () => 1n,
    turbid_det_replay: () => 1n,
  };
  return exports;
}

// turbid exports metadata matches the expected engine name, ABI version, and export list
test("turbid_exports_metadata_matches_abi_contract", () => {
  assert.equal(ENGINE, "turbid");
  assert.equal(ABI_VERSION, 1);
  assert.ok(EXPORTS.includes("turbid_slab_eval"));
  assert.ok(EXPORTS.includes("turbid_head_eval"));
  assert.ok(EXPORTS.includes("turbid_hand_eval"));
});

// decodeSlabOutput parses the slab summary, radial reflectance curves, banana grid, and photon traces
test("decodeSlabOutput_parses_summary_radial_banana_and_traces", () => {
  // 11 header + 2 radial*(3) + 2*2 banana + 1 trace(outcome, weight, 2 pts => 4 coords)
  const payload = Float64Array.from([
    0.17407, 5.745, 7.28, 182.0, 1.79e-6, 0.61, 0.36, 0.028, 2, 2, 2,
    0.5, 1e-2, 9.8e-3,
    1.5, 5e-3, 4.9e-3,
    0.1, 0.8, 0.4, 0.2,
    1, 0, 0.75, 2, 0.0, 0.0, 3.0, 1.5,
  ]);
  const decoded = decodeSlabOutput(payload);
  assert.equal(decoded.summary.muEff, 0.17407);
  assert.equal(decoded.radial.length, 2);
  assert.equal(decoded.radial[1].rhoMm, 1.5);
  assert.equal(decoded.banana.length, 4);
  assert.equal(decoded.traces.length, 1);
  assert.equal(decoded.traces[0].outcome, "reflected");
  assert.equal(decoded.traces[0].points.length, 4);

  const api = turbidFromExports(makeFakeWasm(payload, 1));
  const viaBridge = api.evalSlab({ rhoMm: 25 });
  assert.equal(viaBridge.summary.penetrationDepthMm, 5.745);
});

// decodeHeadOutput parses fNIRS signals, MBLL recovery, layer sensitivities, and Prahl spectra
test("decodeHeadOutput_parses_signals_mbll_sensitivities_and_spectra", () => {
  const payload = Float64Array.from([
    797.0, 0.64, -2.38, 0.01, -0.02, 6.06, -3.03, 6.0, -3.0, 0.994, 0.18,
    20.0, 0.1, 45.0, 18.0, 8.0, 30.0, 2, 4, -0.006,
    0.85, 0.144, 0.005, 0.001,
    0.40, 0.34, 0.08, 0.18,
    760, 586.0, 1548.5,
    850, 1058.0, 691.3,
  ]);
  const decoded = decodeHeadOutput(payload);
  assert.equal(decoded.summary.isosbesticNm, 797.0);
  assert.equal(decoded.summary.cleanDeltaHbo2Um, 6.0);
  assert.equal(decoded.shortSensitivity.length, 4);
  assert.equal(decoded.longSensitivity.length, 4);
  assert.equal(decoded.spectra.length, 2);
  assert.equal(decoded.spectra[0].wavelengthNm, 760);

  const api = turbidFromExports(makeFakeWasm(payload, 1));
  const viaBridge = api.evalHead({ brainDeltaHbo2: 6.0, brainDeltaHbr: -3.0 });
  assert.equal(viaBridge.summary.shortScalpSkullFraction, 0.994);
});

// decodeHandOutput parses RGB finger transmittance, material profiles, and per-channel photon traces
test("decodeHandOutput_parses_transmittance_materials_and_channel_traces", () => {
  // 13 header + 1 material*(3 mfp + 2 bins*3) + 3 channel trace lists (0, 1, 0)
  const payload = Float64Array.from([
    10.0, 0.0415, 0.0007, 1e-6, 0.35, 0.20, 0.12, 0.0415, 0.0003, 1e-7,
    1, 2, 0.5,
    10.9, 6.6, 2.5,
    0.05, 0.04, 0.02,
    0.02, 0.015, 0.006,
    0,
    1, 1, 0.5, 2, 0, 0, 1, 10,
    0,
  ]);
  const decoded = decodeHandOutput(payload);
  assert.equal(decoded.summary.thicknessMm, 10.0);
  assert.equal(decoded.materials.length, 1);
  assert.equal(decoded.materials[0].name, "Milk");
  assert.equal(decoded.materials[0].profile.length, 2);
  assert.equal(decoded.channelTraces[1].length, 1);
  assert.equal(decoded.channelTraces[1][0].outcome, "transmitted");

  const api = turbidFromExports(makeFakeWasm(payload, 1));
  const viaBridge = api.evalHand({ thicknessMm: 10 });
  assert.equal(viaBridge.summary.transmittanceRgb[0], 0.0415);
});

// turbid wrapper surfaces the bridge error message whenever a WASM evaluation returns 0
test("turbid_wrapper_throws_bridge_error_message_on_zero_return", () => {
  const api = turbidFromExports(makeFakeWasm(new Float64Array(0), 0, "invalid optical coefficient"));
  assert.throws(() => api.evalSlab({ muA: -1 }), /invalid optical coefficient/);
  assert.throws(() => api.evalHead({}), /invalid optical coefficient/);
  assert.throws(() => api.evalHand({}), /invalid optical coefficient/);
});
