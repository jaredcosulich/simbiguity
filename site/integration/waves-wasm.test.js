import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { Waves } from "../js/simbiguity-waves.js";

async function runOceanFixture(relPath) {
  const wasmBytes = fs.readFileSync(new URL(relPath, import.meta.url));
  const { instance } = await WebAssembly.instantiate(wasmBytes, {});
  const ocean = new Waves(instance.exports).ocean({
    windSpeed: 9.0,
    depth: 80.0,
    fetch: 250000.0,
    hour: 18.85,
    seed: 42,
  });
  for (let i = 0; i < 8; i++) ocean.step(0.25);
  const samples = [
    ocean.heightAt(0.0, 0.0),
    ocean.heightAt(7.5, -13.25),
    ocean.velocityYAt(7.5, -13.25),
    ocean.significantHeight(),
    ocean.dominantWavelength(),
    ocean.phaseSpeed(),
    ocean.buoyHeight(),
    ocean.buoyTiltDeg(),
    ocean.foamCoverage(),
  ];
  ocean.free();
  let hash = 0xcbf29ce484222325n;
  const buf = new ArrayBuffer(8);
  const f64 = new Float64Array(buf);
  const u8 = new Uint8Array(buf);
  for (const v of samples) {
    f64[0] = v;
    for (let i = 0; i < 8; i++) {
      hash ^= BigInt(u8[i]);
      hash = BigInt.asUintN(64, hash * 0x100000001b3n);
    }
  }
  return { samples, hash };
}

describe("Ocean", () => {
  // Plan acceptance test: compiled scalar and SIMD WASM ocean builds produce
  // identical wave samples and the exact bit-identical FNV-1a sample hash as
  // the native Rust ocean_deterministic test.
  it("ocean_deterministic matches native Rust bit-for-bit in WASM", async () => {
    const { samples: scalarSamples, hash } = await runOceanFixture("../pkg/simbiguity_waves_wasm.wasm");
    assert.equal(hash.toString(), "4626124139108492220");
    const { samples: simdSamples, hash: simdHash } = await runOceanFixture("../pkg/simbiguity_waves_wasm.simd.wasm");
    assert.deepEqual(simdSamples, scalarSamples);
    assert.equal(simdHash.toString(), hash.toString());
  });
});
