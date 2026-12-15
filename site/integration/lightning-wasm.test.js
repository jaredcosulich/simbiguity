import assert from "node:assert/strict";
import fs from "node:fs";
import { describe, it } from "node:test";

import {
  decodeReadouts,
  lightningFromExports,
  loadLightning,
  sceneCodeFor,
} from "../js/engines/lightning.js";

describe("lightning_wasm_integration", () => {
  // sceneCodeFor and decodeReadouts handle valid scene names, numeric codes, and invalid inputs
  it("validates scene codes and decodes readout buffers", () => {
    assert.equal(sceneCodeFor("storm"), 0);
    assert.equal(sceneCodeFor("rod"), 1);
    assert.equal(sceneCodeFor("eta"), 2);
    assert.equal(sceneCodeFor("lichtenberg"), 3);
    assert.equal(sceneCodeFor(2), 2);
    assert.throws(() => sceneCodeFor("unknown"));

    const decoded = decodeReadouts(
      new Float64Array([1.5, 90, 30, 88.5, 40.5, 1, 1, 1.72, 0.98, 3.0, 0.25, 1, 10, 7, 26, 45]),
    );
    assert.equal(decoded.eta, 1.5);
    assert.equal(decoded.contacted, true);
    assert.equal(decoded.houseProtected, true);
    assert.equal(decoded.primaryTargetHits, 7);
  });

  // Real compiled simbiguity_lightning_wasm.wasm reproduces deterministic strikes, rolling-sphere protection, and thunder timing
  it("loads the compiled WASM bridge and runs all four lightning presets deterministically", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_lightning_wasm.wasm", import.meta.url),
    );
    const api = await loadLightning(wasmBytes);

    const a = api.createScene({ scene: "storm", eta: 2.0, seed: 42, listenerDist: 1029 });
    const b = api.createScene({ scene: "storm", eta: 2.0, seed: 42, listenerDist: 1029 });
    assert.equal(a.width, 120);
    assert.equal(a.height, 84);
    assert.ok(a.segmentCount > 10);
    assert.deepEqual(Array.from(a.segments), Array.from(b.segments));
    assert.ok(
      Math.abs(a.readouts.thunderDelayS - 3.0) < 0.15,
      `expected thunder delay near 3.0 s, got ${a.readouts.thunderDelayS}`,
    );

    const rodProtected = api.createScene({ scene: "rod", rodHeight: 26, sphereRadius: 45, seed: 19 });
    assert.equal(rodProtected.readouts.houseProtected, true);
    const rodExposed = api.setParams({ eta: 2.0, rodHeight: 8, sphereRadius: 45, listenerDist: 686 });
    assert.equal(rodExposed.readouts.houseProtected, false);

    const etaSnap = api.createScene({ scene: "eta", eta: 0.5, seed: 11 });
    assert.ok(etaSnap.segmentCount > 50);

    const woodSnap = api.createScene({ scene: "lichtenberg", eta: 1.2, seed: 7 });
    assert.equal(woodSnap.width, 97);
    assert.ok(woodSnap.segmentCount > 50);

    const wrapped = lightningFromExports(api.bridge.exports);
    const wrappedSnap = wrapped.snapshot();
    assert.equal(wrappedSnap.width, 97);
    assert.equal(wrappedSnap.segmentCount, woodSnap.segmentCount);

    // 3D WebGL2 renderer exports: camera, flash timing, meshes, textures, cloud volume, and command buffer.
    api.createScene({ scene: "storm", eta: 2.0, seed: 42, listenerDist: 1029 });
    assert.notEqual(api.fingerprint(), 0n);
    assert.ok(api.meshCount() > 0);
    assert.ok(api.textureCount() > 0);
    const vol = api.cloudVolume();
    assert.ok(vol && vol.size > 0 && vol.data.length > 0);
    api.setViewFlags({ showSphere: true, showField: true });
    api.orbit(0.15, 0.05);
    api.zoom(0.95);
    api.setFlashTime(0.02);
    api.tick(0.03);
    const cmds = api.renderFrame(320, 200);
    assert.ok(cmds.length > 0);
  });
});
