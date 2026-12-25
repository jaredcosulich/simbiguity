import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { loadAeolian } from "../js/engines/aeolian.js";

describe("aeolian_deterministic", () => {
  // Real compiled simbiguity_aeolian_wasm.wasm runs deterministically across scenes,
  // enforces Bagnold's sub-threshold zero flux, builds a snow-fence drift, and flips wind.
  it("runs all four dune presets deterministically in WebAssembly", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_aeolian_wasm.wasm", import.meta.url),
    );
    const aeolian = await loadAeolian(wasmBytes);

    const a = aeolian.scene("barchans");
    const b = aeolian.scene("barchans");
    a.advance(6.0);
    b.advance(6.0);
    const fpA = a.fingerprint();
    const fpB = b.fingerprint();
    assert.notEqual(fpA, 0n);
    assert.equal(fpA, fpB);

    const ro = a.readouts();
    assert.equal(ro.scene, "barchans");
    assert.equal(ro.saltating, true);
    assert.ok(ro.flux_kg_m_s > 0);
    assert.ok(ro.max_slope_deg <= 34.0, `expected max slope <= 34 deg, got ${ro.max_slope_deg}`);
    assert.ok(Math.abs(ro.volume_drift_pct) <= 1e-4, `volume drift ${ro.volume_drift_pct}%`);
    assert.equal(ro.curve_u.length, 41);
    assert.equal(ro.curve_q_active.length, 41);

    a.advance(6.0);
    assert.notEqual(a.fingerprint(), fpA);
    a.free();
    b.free();

    const below = aeolian.scene("threshold");
    const bro = below.readouts();
    assert.equal(bro.saltating, false);
    assert.equal(bro.flux_kg_m_s, 0);
    below.free();

    const fence = aeolian.scene("snowfence");
    assert.equal(fence.meshes().length, 4);
    assert.equal(fence.readouts().is_snow, true);
    fence.free();

    const rev = aeolian.scene("reversal");
    const dirBefore = rev.readouts().from_deg;
    rev.flipWind();
    const dirAfter = rev.readouts().from_deg;
    assert.equal((Math.round(dirBefore) + 180) % 360, Math.round(dirAfter));
    rev.free();
  });
});
