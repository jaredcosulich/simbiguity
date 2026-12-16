import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { CAMERA_MODES, loadHurricanes } from "../js/engines/hurricanes.js";

describe("hurricanes_wasm_integration", () => {
  // Compiled simbiguity_hurricanes_wasm.wasm produces bit-identical fingerprints and physics readouts.
  it("produces bit-identical fingerprints and valid physics in WebAssembly", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_hurricanes_wasm.wasm", import.meta.url),
    );
    const api = await loadHurricanes(wasmBytes);
    const a = api.scene("orbit");
    const b = api.scene("orbit");
    assert.equal(a.step(6), 0);
    assert.equal(b.step(6), 0);

    const fpA = a.fingerprint();
    const fpB = b.fingerprint();
    assert.notEqual(fpA, 0n);
    assert.equal(fpA, fpB);

    const ro = a.readouts();
    assert.equal(ro.category, "Category 4");
    assert.ok(ro.vmaxMs > 55 && ro.centralPressureHpa < 965);
    assert.ok(ro.eyeWindMs < 0.1 * ro.vmaxMs);
    assert.ok(ro.radialProfile.length > 20);

    // Eye camera mode and SST sweep work end-to-end in WASM.
    const piBefore = ro.potentialIntensityMs;
    assert.equal(a.setSst(31.5), 0);
    assert.ok(a.readouts().potentialIntensityMs > piBefore);
    assert.equal(a.setCameraMode(CAMERA_MODES.eye), 0);
    assert.ok(a.frame(320, 240).length > 100);

    a.free();
    b.free();
  });
});
