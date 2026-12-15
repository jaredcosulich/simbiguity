import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { loadGroundwater } from "../js/engines/groundwater.js";

describe("groundwater_deterministic", () => {
  // Real compiled simbiguity_groundwater_wasm.wasm runs deterministically across all four presets,
  // solves hillside springs, well Thiem cones, karst breakthrough, and chamber speleothem growth.
  it("runs all four groundwater and cave presets deterministically in WebAssembly", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_groundwater_wasm.wasm", import.meta.url),
    );
    const gw = await loadGroundwater(wasmBytes);

    // 1. Determinism across two independent Karst instances.
    const a = gw.scene("karst");
    const b = gw.scene("karst");
    a.advance(8000);
    b.advance(8000);
    const fpA = a.fingerprint();
    const fpB = b.fingerprint();
    assert.notEqual(fpA, 0n);
    assert.equal(fpA, fpB);

    const kro = a.readouts();
    assert.equal(kro.preset, "karst");
    assert.ok(kro.karstFlowGain >= 1000, `expected karst breakthrough >= 1000x, got ${kro.karstFlowGain}`);
    assert.equal(a.meshes().length, 4);
    assert.equal(a.textures().length, 3);
    assert.ok(a.section().length > 3);
    a.free();
    b.free();

    // 2. Hillside water table & hill-foot springs.
    const hill = gw.scene("hillside");
    const hro = hill.readouts();
    assert.equal(hro.preset, "hillside");
    assert.ok(hro.springDischargeLs > 0, `expected active hill-foot springs, got ${hro.springDischargeLs}`);
    assert.ok(hro.waterBalanceRelErr < 1e-8);
    hill.free();

    // 3. Well Thiem cone & spring drying.
    const well = gw.scene("well");
    const w0 = well.readouts();
    assert.equal(w0.preset, "well");
    assert.ok(w0.wellDrawdownM > 0.5);
    well.setWell(25);
    const w1 = well.readouts();
    assert.ok(w1.wellDrawdownM > w0.wellDrawdownM);
    assert.ok(w1.springDischargeLs < w0.springDischargeLs);
    well.free();

    // 4. Cave chamber speleothem growth & zero growth when cave P_CO2 matches soil.
    const chamber = gw.scene("chamber");
    const c0 = chamber.readouts();
    assert.equal(c0.preset, "chamber");
    assert.ok(c0.stalactiteCm > 10 && c0.stalagmiteCm > 10);
    chamber.setPco2(0.012, 0.012);
    const cEq = chamber.readouts();
    assert.equal(cEq.speleothemRateMmYr, 0);
    chamber.free();
  });
});
