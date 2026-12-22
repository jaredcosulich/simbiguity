import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { loadGlaciers } from "../js/engines/glaciers.js";
import { withChromiumLock } from "../../scripts/browser-bench/chromium-lock.js";

describe("glaciers_deterministic", () => {
  // Real compiled simbiguity_glaciers_wasm.wasm runs deterministically across all three presets,
  // records warming-century retreat up-valley, and carves a U-shaped trough in carve mode.
  it("runs all three alpine glacier presets deterministically in WebAssembly", async () => {
    await withChromiumLock("shared", async () => {
      const wasmBytes = fs.readFileSync(
        new URL("../pkg/simbiguity_glaciers_wasm.wasm", import.meta.url),
      );
      const glaciers = await loadGlaciers(wasmBytes);

      const a = glaciers.scene("grow");
      const b = glaciers.scene("grow");
      a.advance(10.0);
      b.advance(10.0);
      const fpA = a.fingerprint();
      const fpB = b.fingerprint();
      assert.notEqual(fpA, 0n);
      assert.equal(fpA, fpB);

      const gro = a.readouts();
      assert.equal(gro.scene, "grow");
      assert.ok(gro.maxThicknessM > 30, `expected valley glacier thickness > 30 m, got ${gro.maxThicknessM}`);
      assert.ok(gro.terminus !== null, "expected non-null glacier terminus");
      assert.equal(a.meshes().length, 2);
      assert.equal(a.textures().length, 4);

      a.advance(10.0);
      assert.notEqual(a.fingerprint(), fpA);
      a.free();
      b.free();

      const retreat = glaciers.scene("retreat");
      const rro = retreat.readouts();
      assert.equal(rro.scene, "retreat");
      assert.ok(rro.terminusHistory.length >= 5, `expected >= 5 retreat snapshots, got ${rro.terminusHistory.length}`);
      const first = rro.terminusHistory[0];
      const last = rro.terminusHistory[rro.terminusHistory.length - 1];
      assert.ok(
        last.bedElevM > first.bedElevM && last.xM < first.xM,
        `expected warming retreat up-valley: start=${JSON.stringify(first)}, end=${JSON.stringify(last)}`,
      );
      retreat.free();

      const carve = glaciers.scene("carve");
      const cro = carve.readouts();
      assert.equal(cro.scene, "carve");
      assert.ok(cro.maxCarveDepthM > 30, `expected carved U-trough depth > 30 m, got ${cro.maxCarveDepthM}`);
      assert.ok(cro.crossSection.orig.length === 48);
      carve.free();
    });
  });
});
