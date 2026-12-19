// Unit tests for site/js/engines/render.js: verifies all 13 scene classes
// (including Night, Obscura, and Materials) and bridge error propagation.

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { BridgeError, BridgeVersionError } from "./bridge.js";
import { ABI_VERSION, ENGINE, EXPORTS, loadRender, renderFromExports } from "./render.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

const EXPECTED_CLASSES = [
  "Air",
  "Camera",
  "Flagship",
  "Gallery",
  "Indirect",
  "Landscape",
  "Materials",
  "Model",
  "Night",
  "Obscura",
  "Shadows",
  "Sun",
  "Weather",
];

function makeFakeRenderExports(overrides = {}) {
  const mem = new ArrayBuffer(4096);
  const w = { memory: { buffer: mem } };
  for (const name of EXPORTS) w[name] = () => 1;
  w.render_abi_version = () => ABI_VERSION;
  return Object.assign(w, overrides);
}

function makeRecordingRenderFixture() {
  const calls = [];
  const w = makeFakeRenderExports({
    render_night_new: (m, lux, lamp, vision) => { calls.push(["night", m, lux, lamp, vision]); return 11; },
    render_obscura_new: (...args) => { calls.push(["obscura", ...args]); return 12; },
    render_materials_new: (dist, lights) => { calls.push(["materials", dist, lights]); return 13; },
  });
  return { w, calls };
}

describe("renderFromExports", () => {
  // Verifies renderFromExports returns bridge and all 13 render scene classes including Night, Obscura, and Materials.
  it("exposes bridge and all 13 scene classes wired to render exports", () => {
    const fixture = makeRecordingRenderFixture();
    const api = renderFromExports(fixture.w);
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.bridge.abiVersion, ABI_VERSION);

    for (const cls of EXPECTED_CLASSES) {
      assert.equal(typeof api[cls], "function", `missing class ${cls}`);
    }

    const night = new api.Night({ mode: "lamp", lux: 0.5, lamp: true, vision: false });
    assert.equal(night.handle, 11);
    const obscura = new api.Obscura();
    assert.equal(obscura.handle, 12);
    const materials = new api.Materials({ distance: 2, lights: 3 });
    assert.equal(materials.handle, 13);

    assert.equal(fixture.calls.length, 3);
    assert.deepEqual(fixture.calls[0], ["night", 1, 0.5, 1, 0]);
    assert.deepEqual(fixture.calls[2], ["materials", 2, 3]);
  });

  // Verifies scene classes built by renderFromExports route negative WASM statuses through bridge.check into BridgeError.
  it("propagates negative status codes as BridgeError with render lastError", () => {
    const errBytes = new TextEncoder().encode("bad night handle");
    const w = makeFakeRenderExports({
      render_night_new: () => -3,
      render_last_error_ptr: () => 64,
      render_last_error_len: () => errBytes.length,
    });
    new Uint8Array(w.memory.buffer, 64, errBytes.length).set(errBytes);

    const api = renderFromExports(w);
    assert.throws(
      () => new api.Night(),
      (err) => err instanceof BridgeError && err.code === -3 && /bad night handle/.test(err.message),
    );
  });

  // Verifies loadRender rejects non-bridge WASM bytes with BridgeVersionError when options are passed.
  it("rejects non-bridge wasm bytes via loadRender", async () => {
    await assert.rejects(() => loadRender(EMPTY_WASM, { simd: false }), BridgeVersionError);
  });
});
