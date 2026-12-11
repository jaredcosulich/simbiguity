import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, existsSync } from "node:fs";

import { loadTerrain } from "../js/engines/terrain.js";

describe("TerrainWorld", () => {
  // Loads the real compiled WASM module and verifies bit-exact determinism and frame encoding.
  it("runs compiled simbiguity_terrain_wasm deterministically", async () => {
    const wasmPath = new URL("../pkg/simbiguity_terrain_wasm.wasm", import.meta.url);
    if (!existsSync(wasmPath)) return;
    const bytes = readFileSync(wasmPath);
    const api = await loadTerrain(bytes);
    const w1 = api.world({ preset: "plateau", seed: 42, size: 32 });
    const w2 = api.world({ preset: "plateau", seed: 42, size: 32 });
    w1.stepYears(250_000);
    w2.stepYears(250_000);
    const h1 = w1.hash();
    const h2 = w2.hash();
    assert.equal(h1, h2, "two WASM runs with identical seed and steps must match bit-for-bit");
    assert.equal(
      h1,
      0x32c8_efb1_6168_f845n,
      "WASM height_hash must match native Rust height_hash bit-for-bit",
    );
    const cmds = w1.frame(320, 200);
    assert.ok(cmds.length > 0);
    w1.free();
    w2.free();
  });
});
