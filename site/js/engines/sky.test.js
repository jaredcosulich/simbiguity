import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  ABI_VERSION,
  CONSTITUENT_CODES,
  ENGINE,
  EXPORTS,
  TIDE_STATIONS,
  decodeBulgeRingOutput,
  decodeConstituentsOutput,
  decodeEquilibriumOutput,
  decodeNightSkyOutput,
  decodeStationPredictOutput,
  loadSky,
  skyFromExports,
  stationIndex,
} from "./sky.js";
import { BridgeVersionError } from "./bridge.js";

describe("stationIndex", () => {
  // Resolves known station slugs, numeric indices, and defaults unknown slugs to Boston.
  it("resolves station slugs and clamps numeric indices", () => {
    assert.equal(stationIndex("boston"), 0);
    assert.equal(stationIndex("pensacola"), 1);
    assert.equal(stationIndex("san-francisco"), 2);
    assert.equal(stationIndex("unknown"), 0);
    assert.equal(stationIndex(2), 2);
    assert.equal(stationIndex(99), TIDE_STATIONS.length - 1);
    assert.equal(stationIndex(-4), 0);
  });
});

describe("skyDecoders", () => {
  // Decodes equilibrium tide output buffer and rejects short buffers.
  it("decodes equilibrium output into named physical fields", () => {
    const out = decodeEquilibriumOutput([0.52, 0.357, 0.163, 12.5, 18.0, 5.5, 384400, 0.357, 0.164]);
    assert.equal(out.totalM, 0.52);
    assert.equal(out.lunarM, 0.357);
    assert.equal(out.solarM, 0.163);
    assert.equal(out.elongationDeg, 5.5);
    assert.equal(out.meanLunarAmplitudeM, 0.357);
    assert.throws(() => decodeEquilibriumOutput([1, 2]), RangeError);
  });

  // Decodes equatorial vs latitude bulge ring geometry and sample points.
  it("decodes bulge ring output with sub-lunar and sub-solar longitudes", () => {
    const raw = [
      180.0,
      45.0,
      -135.0,
      2.5,
      -1.0,
      385000,
      0.78,
      0.19,
      2,
      -180.0,
      0.2,
      0.1,
      0.3,
      0.4,
      0.0,
      -0.1,
      -0.05,
      -0.15,
      -0.25,
    ];
    const out = decodeBulgeRingOutput(raw);
    assert.equal(out.elongationDeg, 180.0);
    assert.equal(out.moonSubLonDeg, 45.0);
    assert.equal(out.equatorRangeM, 0.78);
    assert.equal(out.latitudeRangeM, 0.19);
    assert.equal(out.points.length, 2);
    assert.equal(out.points[1].equatorTotalM, -0.25);
    assert.throws(() => decodeBulgeRingOutput([]), RangeError);
  });

  // Decodes station harmonic prediction curve, turning points, and daily lunar elongations.
  it("decodes station prediction curve extrema and lunar phases", () => {
    const raw = [
      2.4,
      1.563,
      0.16,
      42.35,
      -71.05,
      178.0,
      0.31,
      0.14,
      14.5,
      3.1,
      20.7,
      0.2,
      2,
      0.0,
      1.5,
      1.0,
      2.1,
      2,
      1.0,
      14.5,
      3.1,
      0.0,
      20.7,
      0.2,
      1,
      0.0,
      175.0,
    ];
    const out = decodeStationPredictOutput(raw);
    assert.equal(out.currentHeightM, 2.4);
    assert.equal(out.formNumber, 0.16);
    assert.equal(out.nextHigh.hours, 14.5);
    assert.equal(out.nextLow.heightM, 0.2);
    assert.equal(out.curve.length, 2);
    assert.equal(out.extrema.length, 2);
    assert.equal(out.extrema[0].kind, "high");
    assert.equal(out.extrema[1].kind, "low");
    assert.equal(out.lunarDays.length, 1);
    assert.throws(() => decodeStationPredictOutput([0]), RangeError);
  });

  // Decodes constituent table into named codes, periods, amplitudes, and phases.
  it("decodes station harmonic constituents table", () => {
    const out = decodeConstituentsOutput([2, 0, 12.4206, 1.367, 108.9, 4, 23.9345, 0.141, 200.6]);
    assert.equal(out.length, 2);
    assert.equal(out[0].code, "M2");
    assert.equal(out[0].amplitudeM, 1.367);
    assert.equal(out[1].code, "K1");
    assert.equal(CONSTITUENT_CODES[0], "M2");
    assert.throws(() => decodeConstituentsOutput([]), RangeError);
  });

  // Decodes Krisciunas-Schaefer night sky moonlight buffer and rejects short buffers.
  it("decodes night sky output into moon altitude lux and color temperature", () => {
    const out = decodeNightSkyOutput([26.5, 162.0, 0.98, 16.0, 0.18, 0.08, 0.002, 0.082, 4120, -24.0]);
    assert.equal(out.moonAltDeg, 26.5);
    assert.equal(out.illuminatedFraction, 0.98);
    assert.equal(out.horizontalLux, 0.082);
    assert.equal(out.colorTempK, 4120);
    assert.equal(out.sunElevationDeg, -24.0);
    assert.throws(() => decodeNightSkyOutput([1, 2, 3]), RangeError);
  });
});

describe("skyFromExports", () => {
  // Wraps verified WASM exports and routes all four tides bridge entry points.
  it("validates abi exports and invokes every bridge entry point", () => {
    assert.equal(ENGINE, "sky");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("sky_abi_version"));

    const mem = new WebAssembly.Memory({ initial: 1 });
    let outLen = 0;
    const write = (arr) => {
      new Float64Array(mem.buffer, 256, arr.length).set(arr);
      outLen = arr.length;
      return arr.length;
    };

    const fakeExports = {
      memory: mem,
      sky_abi_version: () => 1,
      sky_last_error_ptr: () => 0,
      sky_last_error_len: () => 0,
      sky_out_ptr: () => 256,
      sky_out_len: () => outLen,
      sky_night_sky: () => write([26.5, 162.0, 0.98, 16.0, 0.18, 0.08, 0.002, 0.082, 4120, -24.0]),
      sky_tides_equilibrium: () => write([0.5, 0.35, 0.15, 10, 12, 2, 384400, 0.357, 0.164]),
      sky_tides_equilibrium_bulge_ring: () =>
        write([180, 0, 180, 0, 0, 384400, 0.78, 0.22, 1, 0, 0.3, 0.1, 0.4, 0.5]),
      sky_tides_station_predict: () =>
        write([2.0, 1.56, 0.16, 42.3, -71.0, 0, 0.3, 0.15, 6, 3.0, 12, 0.1, 1, 0, 2.0, 0, 0]),
      sky_tides_station_constituents: () => write([1, 0, 12.4206, 1.367, 108.9]),
      sky_fingerprint: () => 1n,
      sky_det_probe: () => 1n,
      sky_det_replay: () => 1n,
    };

    const api = skyFromExports(fakeExports);
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.bridge.abiVersion, ABI_VERSION);
    assert.equal(api.evalEquilibrium({ year: 2025, month: 3, day: 14, hours: 12, latitude: 0, longitude: 0 }).totalM, 0.5);
    assert.equal(api.evalBulgeRing({ year: 2025, month: 3, day: 14, hours: 12, latitude: 60 }).points.length, 1);
    assert.equal(api.evalStation({ station: "boston" }).currentHeightM, 2.0);
    assert.equal(api.stationConstituents("boston")[0].code, "M2");
    assert.equal(api.evalNightSky().horizontalLux, 0.082);
  });

  // Rejects a WebAssembly module that lacks sky_abi_version when loaded via loadSky.
  it("rejects non-bridge wasm bytes via loadSky", async () => {
    const emptyWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
    await assert.rejects(() => loadSky(emptyWasm), BridgeVersionError);
  });
});
