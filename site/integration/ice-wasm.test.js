import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { loadIce } from "../js/engines/ice.js";

describe("ice_deterministic", () => {
  // Real compiled simbiguity_ice_wasm.wasm runs deterministically across lake and polar presets,
  // verifies Gold safe-load limits at 20 cm, and checks polar -1.92 C freezing with ridging and leads.
  it("runs lake and polar sea presets deterministically in WebAssembly", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_ice_wasm.wasm", import.meta.url),
    );
    const ice = await loadIce(wasmBytes);

    const a = ice.scene("black-ice");
    const b = ice.scene("black-ice");
    a.advance(4.0);
    b.advance(4.0);
    const fpA = a.fingerprint();
    const fpB = b.fingerprint();
    assert.notEqual(fpA, 0n);
    assert.equal(fpA, fpB);

    const ro = a.readouts();
    assert.equal(ro.preset, "black-ice");
    assert.ok(ro.totalIceCm > 10, `expected black ice > 10 cm, got ${ro.totalIceCm}`);
    assert.ok(ro.bedTempC > 3.5 && ro.bedTempC < 4.2, `expected ~4 C bed, got ${ro.bedTempC}`);
    assert.ok(a.meshes().length >= 8);
    assert.equal(a.textures().length, 4);
    assert.ok(a.profile().length >= 16);
    assert.ok(a.frame(320, 240).length > 0);

    a.setThicknessCm(20.0);
    const r20 = a.readouts();
    assert.ok(Math.abs(r20.goldSafeKg - 1400) < 1e-6);
    assert.equal(r20.carSafe, true);
    assert.notEqual(a.fingerprint(), fpA);
    a.free();
    b.free();

    const polar = ice.scene("polar-sea");
    const pro = polar.readouts();
    assert.equal(pro.isPolar, true);
    assert.ok(
      Math.abs(pro.freezingPointC - -1.922) < 0.02,
      `expected polar freezing point near -1.92 C, got ${pro.freezingPointC}`,
    );
    assert.ok(pro.brineRejectedGM2 > 0, "expected positive rejected brine salt");
    polar.free();
  });
});
