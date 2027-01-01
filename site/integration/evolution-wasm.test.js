import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { loadEvolution } from "../js/engines/evolution.js";

describe("evolution_deterministic", () => {
  // Compiled simbiguity_evolution_wasm.wasm produces bit-identical fingerprints across equal presets and steps.
  it("produces bit-identical fingerprints and valid woodland readouts in WebAssembly", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_evolution_wasm.wasm", import.meta.url),
    );
    const api = await loadEvolution(wasmBytes);
    const a = api.scene("industrial-1895");
    const b = api.scene("industrial-1895");
    assert.equal(a.advance(10), 0);
    assert.equal(b.advance(10), 0);

    const fpA = a.fingerprint();
    const fpB = b.fingerprint();
    assert.notEqual(fpA, 0n);
    assert.equal(fpA, fpB);

    const ro = a.readouts();
    assert.equal(ro.preset, "industrial-1895");
    assert.ok(ro.melanic > 0.9, `expected industrial melanic > 0.9, got ${ro.melanic}`);
    assert.ok(a.meshes().length >= 4);
    assert.ok(a.textures().length >= 3);
    assert.ok(a.frame(320, 240).length > 0);
    assert.ok(a.series().length > 0);

    a.free();
    b.free();

    // Verify Nagylaki step-cline closed-form exports and cline preset readouts in WASM.
    assert.ok(Math.abs(api.stepClineWidth(0.32, 0.005) - Math.sqrt(192)) <= 1e-9);
    assert.equal(api.stepClineFrequency(0.32, 0.005, 0), 0.5);
    assert.ok(Math.abs(api.stepClineFrequency(0.32, 0.005, 0.5) - 0.464891) <= 1e-5);
    const cline = api.scene("cline");
    const clineRo = cline.readouts();
    assert.equal(clineRo.preset, "cline");
    assert.ok(Number.isFinite(clineRo.clineTheoryWidth) && clineRo.clineTheoryWidth > 0);
    assert.equal(clineRo.clineTheory.length, clineRo.cline.length);
    cline.free();
  });
});
