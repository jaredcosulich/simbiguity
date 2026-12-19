import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { loadWind } from "../js/engines/wind.js";

/** Matches `GOLDEN_RIDGE_FINGERPRINT` in `crates/simbiguity-wind-wasm/src/tests.rs`. */
const GOLDEN_RIDGE_FINGERPRINT = 4288617992353376105n;

describe("wind_deterministic", () => {
  // Real compiled simbiguity_wind_wasm.wasm reproduces the exact native Rust
  // 64-bit FNV-1a fingerprint with zero divergence and verifies ridge speed-up
  // and forest-edge slowdown across presets.
  it("matches the native Rust fingerprint bit for bit in WebAssembly", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_wind_wasm.wasm", import.meta.url),
    );
    const wind = await loadWind(wasmBytes);

    const a = wind.scene("ridge");
    const b = wind.scene("ridge");
    a.advance(1.0);
    b.advance(1.0);
    assert.equal(a.fingerprint(), GOLDEN_RIDGE_FINGERPRINT);
    assert.equal(b.fingerprint(), GOLDEN_RIDGE_FINGERPRINT);

    const ro = a.readouts();
    assert.ok(ro.speed_up_pct > 15, `expected ridge speed-up > 15%, got ${ro.speed_up_pct}`);
    assert.ok(ro.max_divergence <= 1e-6, `expected divergence <= 1e-6, got ${ro.max_divergence}`);
    assert.equal(ro.profile_z.length, 10);

    a.advance(0.5);
    assert.notEqual(a.fingerprint(), GOLDEN_RIDGE_FINGERPRINT);
    a.free();
    b.free();

    const forest = wind.scene("forest");
    const fro = forest.readouts();
    assert.ok(fro.lee_ratio < 0.70, `expected forest slowdown ratio < 0.70, got ${fro.lee_ratio}`);
    forest.free();

    const calm = wind.scene("calm");
    assert.ok(calm.readouts().mean_speed_m_s < 4.0);
    calm.free();

    const gusty = wind.scene("gusty");
    const tex = gusty.packFieldTexture(10);
    assert.equal(tex.length, 48 * 48 * 4);
    gusty.free();
  });
});
