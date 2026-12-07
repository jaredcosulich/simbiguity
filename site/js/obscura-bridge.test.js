import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { OBSCURA_READOUT_COUNT, OBSCURA_SKIES, obscuraClass, obscuraReadoutsFromArray } from "./obscura-bridge.js";

const READOUTS = [2.44, 3, 0, 5.2e-3, 2.5, 2.44, 1230, 1.4e-3, -0.15, 0];

describe("obscuraReadoutsFromArray", () => {
  // Every slot gets its name, in the order obscura.rs writes them: the
  // hole and screen, the sky (named), the light on the screen, the blur,
  // Rayleigh's best hole, the f-number, the screen's brightness, the
  // picture's magnification and whether the eyes have adjusted.
  it("names every obscura readout slot", () => {
    assert.deepEqual(obscuraReadoutsFromArray(READOUTS), {
      holeMm: 2.44,
      screenM: 3,
      sky: "sunny",
      lux: 5.2e-3,
      blurMm: 2.5,
      bestHoleMm: 2.44,
      fNumber: 1230,
      screenNits: 1.4e-3,
      magnification: -0.15,
      adjusted: false,
    });
    const moon = [...READOUTS];
    moon[2] = 3;
    moon[9] = 1;
    assert.equal(obscuraReadoutsFromArray(moon).sky, "moonlight");
    assert.equal(obscuraReadoutsFromArray(moon).adjusted, true);
  });

  // A sky number the page does not know reads as sunny rather than as
  // undefined.
  it("falls back to sunny for an unknown sky number", () => {
    const odd = [...READOUTS];
    odd[2] = 9;
    assert.equal(obscuraReadoutsFromArray(odd).sky, "sunny");
  });

  // A short buffer means the page and the bridge disagree; it is reported
  // instead of being read as undefined.
  it("rejects a short obscura readout buffer", () => {
    assert.throws(() => obscuraReadoutsFromArray(new Float64Array(OBSCURA_READOUT_COUNT - 1)), /need 10 numbers, got 9/);
  });

  // The skies are listed in the bridge's order and cannot be changed by
  // a page script.
  it("lists the four skies in bridge order, frozen", () => {
    assert.deepEqual(OBSCURA_SKIES, ["sunny", "overcast", "dusk", "moonlight"]);
    assert.ok(Object.isFrozen(OBSCURA_SKIES));
  });
});

/** Fake bridge exports: one view with one 3-vertex mesh and one 1×1 texture. */
function fakeExports() {
  const memory = { buffer: new ArrayBuffer(1024) };
  new Float32Array(memory.buffer, 0, 9).set([0, 1, 2, 3, 4, 5, 6, 7, 8]);
  new Uint32Array(memory.buffer, 128, 3).set([0, 1, 2]);
  new Uint32Array(memory.buffer, 256, 4).set([1, 2, 3, 4]);
  new Uint8Array(memory.buffer, 320, 4).set([10, 20, 30, 255]);
  new Float64Array(memory.buffer, 512, 10).set(READOUTS);
  const calls = [];
  const w = {
    memory,
    render_obscura_new: (...a) => { calls.push(["new", ...a]); return 3; },
    render_obscura_mesh_count: () => 1,
    render_obscura_mesh_vertices_ptr: () => 0, render_obscura_mesh_vertices_len: () => 9,
    render_obscura_mesh_indices_ptr: () => 128, render_obscura_mesh_indices_len: () => 3,
    render_obscura_texture_count: () => 1,
    render_obscura_texture_width: () => 1, render_obscura_texture_height: () => 1,
    render_obscura_texture_srgb: () => 1,
    render_obscura_texture_pixels_ptr: () => 320, render_obscura_texture_pixels_len: () => 4,
    render_obscura_encode: (...a) => { calls.push(["encode", ...a]); return 4; },
    render_obscura_commands_ptr: () => 256,
    render_obscura_readouts: () => 10, render_obscura_readouts_ptr: () => 512,
    render_obscura_orbit: (...a) => { calls.push(["orbit", ...a]); return 0; },
    render_obscura_zoom: (...a) => { calls.push(["zoom", ...a]); return 0; },
    render_obscura_free: (h) => { calls.push(["free", h]); return -1; },
  };
  return { w, calls };
}

const check = (s) => {
  if (s < 0) throw new Error(`status ${s}`);
  return s;
};

describe("obscuraClass", () => {
  // Skies cross the bridge as their index in OBSCURA_SKIES and the eyes
  // as 1 or 0; with no options the room opens on Rayleigh's 2.44 mm hole,
  // the screen 3 m away, a sunny garden and eyes just walked in. An
  // unknown sky becomes 0 rather than -1.
  it("passes the sky as its number and the eyes as one or zero", () => {
    const { w, calls } = fakeExports();
    const Obscura = obscuraClass(w, check);
    assert.equal(new Obscura().handle, 3);
    new Obscura({ holeMm: 20, screenM: 1.5, sky: "dusk", adjusted: true });
    new Obscura({ sky: "fog" });
    assert.deepEqual(calls, [["new", 2.44, 3, 0, 0], ["new", 20, 1.5, 2, 1], ["new", 2.44, 3, 0, 0]]);
  });

  // Meshes, the garden picture and frames are copied out of linear
  // memory, so later wasm calls that move or reuse that memory cannot
  // change them.
  it("copies obscura meshes, textures and frames out of linear memory", () => {
    const { w } = fakeExports();
    const view = new (obscuraClass(w, check))();
    const [m] = view.meshes();
    const [t] = view.textures();
    const frame = view.frame(320, 200);
    new Uint32Array(w.memory.buffer).fill(0);
    assert.deepEqual(Array.from(m.vertices), [0, 1, 2, 3, 4, 5, 6, 7, 8]);
    assert.deepEqual(Array.from(m.indices), [0, 1, 2]);
    assert.deepEqual({ ...t, pixels: Array.from(t.pixels) }, { id: 0, width: 1, height: 1, srgb: true, pixels: [10, 20, 30, 255] });
    assert.deepEqual(Array.from(frame), [1, 2, 3, 4]);
  });

  // Readouts come back named, straight from the buffer the bridge filled.
  it("reads named obscura readouts", () => {
    const { w } = fakeExports();
    const r = new (obscuraClass(w, check))().readouts();
    assert.equal(r.sky, "sunny");
    assert.equal(r.lux, 5.2e-3);
    assert.equal(r.bestHoleMm, 2.44);
  });

  // Orbit, zoom and encode forward to the bridge with the handle; an
  // error status (here from free) is thrown by `check` instead of ignored.
  it("forwards orbit, zoom and encode and throws on error status", () => {
    const { w, calls } = fakeExports();
    const view = new (obscuraClass(w, check))();
    view.orbit(10, -5);
    view.zoom(0.8);
    view.frame(640, 400);
    assert.deepEqual(calls.slice(1), [["orbit", 3, 10, -5], ["zoom", 3, 0.8], ["encode", 3, 640, 400]]);
    assert.throws(() => view.free(), /status -1/);
  });
});
