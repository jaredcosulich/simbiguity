import assert from "node:assert/strict";
import fs from "node:fs";
import { describe, it } from "node:test";

import { loadSurf } from "../js/engines/surf.js";

describe("surf_deterministic", () => {
  // Verifies loadSurf runs the compiled simbiguity_surf_wasm.wasm deterministically across presets and generates the offshore rip jet
  it("runs compiled surf wasm presets deterministically with offshore rip jet", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_surf_wasm.wasm", import.meta.url),
    );
    const surf = await loadSurf(wasmBytes);
    const a = surf.scene("rip");
    const b = surf.scene("rip");
    try {
      a.step(0.4);
      b.step(0.4);
      const fpA = a.fingerprint();
      const fpB = b.fingerprint();
      assert.notEqual(fpA, 0n);
      assert.equal(fpA, fpB);

      const r = a.readouts();
      assert.equal(r.preset, "rip");
      assert.ok(r.maxRipSpeed >= 0.5, `expected rip speed >= 0.5, got ${r.maxRipSpeed}`);
      assert.ok(a.meshes().length >= 5);
      assert.equal(a.textures().length, 5);
      assert.ok(a.frame(320, 200).length > 0);
    } finally {
      a.free();
      b.free();
    }
  });
});
