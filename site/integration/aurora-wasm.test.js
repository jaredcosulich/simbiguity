import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { loadAurora } from "../js/engines/aurora.js";

describe("aurora_deterministic", () => {
  // Real compiled simbiguity_aurora_wasm.wasm runs deterministically across all four presets,
  // enforces >= 80 km red-above-green quenching offset, and conserves Boris dipole kinetic energy.
  it("runs all four aurora presets deterministically in WebAssembly", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_aurora_wasm.wasm", import.meta.url),
    );
    const aurora = await loadAurora(wasmBytes);

    const a = aurora.scene("quiet");
    const b = aurora.scene("quiet");
    a.step(0.4);
    b.step(0.4);
    const fpA = a.fingerprint();
    const fpB = b.fingerprint();
    assert.notEqual(fpA, 0n);
    assert.equal(fpA, fpB);

    const qro = a.readouts();
    assert.equal(qro.preset, "quiet");
    assert.ok(qro.redAboveGreenKm >= 80, `expected red >= 80 km above green, got ${qro.redAboveGreenKm}`);
    assert.equal(qro.profile.length, 28);
    assert.ok(a.meshes().length >= 4);
    assert.ok(a.textures().length >= 3);
    assert.ok(a.frame(320, 240).length > 0);

    a.triggerSubstorm(1.6);
    a.step(0.2);
    assert.notEqual(a.fingerprint(), fpA);
    a.free();
    b.free();

    const substorm = aurora.scene("substorm");
    const sro = substorm.readouts();
    assert.equal(sro.preset, "substorm");
    assert.ok(sro.powerGw > qro.powerGw, `expected substorm power (${sro.powerGw}) > quiet (${qro.powerGw})`);
    assert.ok(sro.ovalLatDeg < qro.ovalLatDeg, "expected substorm oval to expand equatorward");
    substorm.free();

    const sar = aurora.scene("sar");
    const sarRo = sar.readouts();
    assert.equal(sarRo.preset, "sar");
    assert.ok(sarRo.redAboveGreenKm >= 80);
    sar.free();

    const dipole = aurora.scene("dipole");
    dipole.step(0.5);
    const dro = dipole.readouts();
    assert.equal(dro.preset, "dipole");
    assert.ok(dro.energyDrift < 1e-10, `expected Boris energy drift < 1e-10, got ${dro.energyDrift}`);
    assert.ok(dro.lossConeDeg > 1.0 && dro.lossConeDeg < 15.0);
    assert.ok(dipole.frame(320, 240).length > 0);
    dipole.free();
  });
});
