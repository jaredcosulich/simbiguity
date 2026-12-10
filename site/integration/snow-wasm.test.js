import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { loadSnow } from "../js/engines/snow.js";

/** Matches `GOLDEN_OVERNIGHT_FINGERPRINT` in `crates/simbiguity-snow-wasm/src/tests.rs`. */
const GOLDEN_OVERNIGHT_FINGERPRINT = 264160541290387634n;

describe("snow_deterministic", () => {
  // Real compiled simbiguity_snow_wasm.wasm reproduces the exact native Rust
  // 64-bit FNV-1a fingerprint with zero divergence and produces expected
  // winter physics across presets.
  it("matches the native Rust fingerprint bit for bit in WebAssembly", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_snow_wasm.wasm", import.meta.url),
    );
    const snow = await loadSnow(wasmBytes);

    const a = snow.scene("overnight");
    const b = snow.scene("overnight");
    assert.equal(a.fingerprint(), GOLDEN_OVERNIGHT_FINGERPRINT);
    assert.equal(b.fingerprint(), GOLDEN_OVERNIGHT_FINGERPRINT);
    const ro = a.readouts();
    assert.ok(ro.ground_depth_cm > 10);
    assert.equal(ro.wall_cm, 0);
    assert.equal(ro.steep_roof_cm, 0);

    a.advance(3600);
    assert.notEqual(a.fingerprint(), GOLDEN_OVERNIGHT_FINGERPRINT);
    a.free();
    b.free();

    const pond = snow.scene("pond");
    assert.ok(pond.readouts().ice_cm > 15);
    pond.free();

    const warm = snow.scene("warm");
    assert.equal(warm.readouts().ground_depth_cm, 0);
    assert.ok(warm.readouts().rain_mm > 10);
    warm.free();
  });
});
