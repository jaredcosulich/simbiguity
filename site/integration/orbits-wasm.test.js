import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { loadOrbits } from "../js/engines/orbits.js";

const WASM_BYTES = fs.readFileSync(
  new URL("../pkg/simbiguity_orbits_wasm.wasm", import.meta.url),
);

describe("orbits_deterministic", () => {
  // Compiled simbiguity_orbits_wasm.wasm produces identical fingerprints for equal seeds.
  it("produces bit-identical fingerprints for equal seeds in WebAssembly", async () => {
    const api = await loadOrbits(WASM_BYTES);
    const a = api.scene("inner", 42);
    const b = api.scene("inner", 42);
    assert.equal(a.step(30), 0);
    assert.equal(b.step(30), 0);

    const fpA = a.fingerprint();
    const fpB = b.fingerprint();
    assert.notEqual(fpA, 0n);
    assert.equal(fpA, fpB);

    const ro = a.readouts();
    assert.equal(ro.preset, "inner");
    assert.ok(ro.equalAreaSpread <= 1e-12);
    assert.ok(ro.mercuryPeriKmS > 58 && ro.mercuryAphKmS < 40);

    a.free();
    b.free();
  });

  // Exercises Hohmann, Trojans, Resonance, and Showdown presets plus WebGL command encoding.
  it("runs all presets encodes non-empty 3D frames and exposes physics readouts", async () => {
    const api = await loadOrbits(WASM_BYTES);

    const hoh = api.scene("hohmann", 42);
    const hohRo = hoh.readouts();
    assert.ok(Math.abs(hohRo.hohmannTotalKmS - 5.594) < 0.01);
    assert.ok(Math.abs(hohRo.hohmannTimeDays - 258.87) < 0.2);
    assert.ok(hoh.textures().length >= 9);
    assert.ok(hoh.meshes().length >= 4);
    assert.ok(hoh.frame(320, 240).length > 0);
    hoh.free();

    const troj = api.scene("trojans", 42);
    const trojRo = troj.readouts();
    assert.ok(trojRo.trojansBound > 0 && trojRo.trojansTotal > 0);
    assert.ok(trojRo.l1Escaped > 0);
    troj.free();

    const res = api.scene("resonance", 42);
    const resRo = res.readouts();
    assert.equal(resRo.resonanceStatus, "Librating");
    assert.ok(resRo.resonanceHalfAmpDeg < 120);
    res.free();

    const sd = api.scene("showdown", 42);
    sd.setScaleMode("true");
    const sdRo = sd.readouts();
    assert.equal(sdRo.scaleMode, "true");
    assert.ok(sdRo.showdownSeries.length >= 2);
    sd.free();

    const koz = api.scene("kozai", 42);
    const kozRo = koz.readouts();
    assert.equal(kozRo.preset, "kozai");
    assert.ok(Math.abs(kozRo.kozaiPredictedEMax - 0.8381) < 0.002);
    koz.setKozaiInclination(35);
    assert.equal(koz.readouts().kozaiPredictedEMax, 0);
    koz.free();
  });
});
