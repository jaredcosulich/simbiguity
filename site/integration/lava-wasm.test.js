import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { loadLava } from "../js/engines/lava.js";

describe("lava_deterministic", () => {
  // Real compiled simbiguity_lava_wasm.wasm runs deterministically across all three presets,
  // conserves closed-basin volume, stalls when cooled, and shows basalt outrunning andesite.
  it("runs all three volcanic lava presets deterministically in WebAssembly", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_lava_wasm.wasm", import.meta.url),
    );
    const lava = await loadLava(wasmBytes);

    const a = lava.scene("channel");
    const b = lava.scene("channel");
    a.advance(10.0);
    b.advance(10.0);
    const fpA = a.fingerprint();
    const fpB = b.fingerprint();
    assert.notEqual(fpA, 0n);
    assert.equal(fpA, fpB);

    const ro = a.readouts();
    assert.equal(ro.scene, "channel");
    assert.equal(ro.vent_open, true);
    assert.ok(ro.runout_m > 30, `expected channel runout > 30 m, got ${ro.runout_m}`);
    assert.ok(Math.abs(ro.vol_err_pct) <= 1e-4, `volume conservation error ${ro.vol_err_pct}%`);
    assert.equal(ro.curve_t.length, 29);
    assert.equal(ro.curve_log_mu_basalt.length, 29);
    assert.equal(ro.curve_log_mu_andesite.length, 29);
    assert.equal(a.meshes().length, 2);
    assert.equal(a.textures().length, 2);

    a.advance(10.0);
    assert.notEqual(a.fingerprint(), fpA);
    a.free();
    b.free();

    const stall = lava.scene("stall");
    const sro = stall.readouts();
    assert.equal(sro.scene, "stall");
    assert.equal(sro.vent_open, false);
    assert.ok(sro.crust_pct > 20, `expected significant crust on stalling front, got ${sro.crust_pct}%`);
    stall.free();

    const cmp = lava.scene("compare");
    const cro = cmp.readouts();
    assert.equal(cro.scene, "compare");
    assert.equal(cro.is_compare, true);
    assert.ok(
      cro.runout_m > cro.compare_runout_m * 1.5,
      `expected basalt (${cro.runout_m} m) to outrun andesite (${cro.compare_runout_m} m)`,
    );
    cmp.free();
  });
});
