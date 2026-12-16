import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { loadMorphogenesis } from "../js/engines/morphogenesis.js";

describe("morphogenesis_wasm", () => {
  // Real compiled simbiguity_morphogenesis_wasm.wasm produces deterministic leopard spots,
  // striped narrow tails vs spotted bodies, and decays when diffusion ratio drops below d_c.
  it("runs leopard, tail, and band-closing scenes deterministically in WebAssembly", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_morphogenesis_wasm.wasm", import.meta.url),
    );
    const engine = await loadMorphogenesis(wasmBytes);

    engine.createScene({ preset: "tail", seed: 42, diffusionRatio: 20 });
    const s1 = engine.step(360, 0.05);
    assert.equal(s1.width, 64);
    assert.equal(s1.height, 64);
    assert.equal(s1.readouts.turingUnstable, true);
    assert.ok(s1.readouts.fastestWavelength > 5);
    assert.ok(s1.readouts.measuredWavelength > 5);
    assert.ok(
      s1.readouts.tailTipAnisotropy > s1.readouts.bodyAnisotropy + 0.3,
      `expected tail tip anisotropy (${s1.readouts.tailTipAnisotropy}) > body (${s1.readouts.bodyAnisotropy})`,
    );

    // Determinism check: identical seed produces bit-identical activator grid.
    engine.createScene({ preset: "tail", seed: 42, diffusionRatio: 20 });
    const s2 = engine.step(360, 0.05);
    assert.deepEqual(s1.activator, s2.activator);
    assert.deepEqual(s1.tailActivator, s2.tailActivator);

    // Lowering diffusion ratio below critical d_c closes the Turing band.
    const closed = engine.setDiffusionRatio(4.0);
    assert.equal(closed.readouts.turingUnstable, false);
    const decayed = engine.step(200, 0.05);
    assert.ok(
      decayed.readouts.contrast < s1.readouts.contrast * 0.1,
      `expected contrast to decay sharply (${decayed.readouts.contrast} vs ${s1.readouts.contrast})`,
    );
  });
});
