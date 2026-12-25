import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  FLAGS,
  GI_READOUT_COUNT,
  INDIRECT_QUALITY_READOUT_COUNT,
  SHOTS,
  flagsOf,
  indirectClass,
  indirectReadoutsFromArray,
} from "./indirect-bridge.js";

describe("indirect bridge constants", () => {
  // The readouts buffer holds ten numbers, the shots are listed in the
  // order the bridge numbers them, and each effect owns its own bit, so
  // any set of effects packs into one integer without two colliding.
  it("matches the bridge's readout count, shot order and flag bits", () => {
    assert.equal(GI_READOUT_COUNT, 10);
    assert.equal(INDIRECT_QUALITY_READOUT_COUNT, 16);
    assert.deepEqual(SHOTS, ["foyer", "floor", "sofa"]);
    assert.deepEqual(FLAGS, { probes: 1, ao: 2, reflections: 4 });
    assert.ok(Object.isFrozen(SHOTS));
    assert.ok(Object.isFrozen(FLAGS));
  });
});

describe("flagsOf", () => {
  // With nothing said every effect is on: 1 + 2 + 4 = 7.
  it("turns every effect on by default", () => {
    assert.equal(flagsOf(), 7);
    assert.equal(flagsOf({}), 7);
  });

  // Switching one effect off clears just its bit and leaves the others.
  it("clears only the bit of the effect switched off", () => {
    assert.equal(flagsOf({ probes: false }), 6);
    assert.equal(flagsOf({ ao: false }), 5);
    assert.equal(flagsOf({ reflections: false }), 3);
  });

  // With every effect off no bit is set: the plain, direct-light picture.
  it("is zero with every effect off", () => {
    assert.equal(flagsOf({ probes: false, ao: false, reflections: false }), 0);
  });
});

describe("indirectReadoutsFromArray", () => {
  // Every slot gets its name in the order indirect.rs writes them: the
  // shot number, the switch, the filament glow, the probe count, the rays
  // traced, the ceiling's lux and red tint, the floor's lux, the seconds
  // since the switch, and the effect bits.
  it("names every indirect readout slot", () => {
    assert.deepEqual(indirectReadoutsFromArray([1, 1, 0.75, 64, 4096, 12.5, 1.8, 140, 0.25, 7]), {
      shot: "floor",
      on: true,
      glow: 0.75,
      probes: 64,
      rays: 4096,
      ceilingLux: 12.5,
      ceilingTint: 1.8,
      floorLux: 140,
      seconds: 0.25,
      effects: { probes: true, ao: true, reflections: true },
    });
    assert.equal(indirectReadoutsFromArray([0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).on, false);
  });

  // A shot number the page does not know reads as the default foyer shot
  // rather than as undefined.
  it("falls back to the foyer for an unknown shot number", () => {
    assert.equal(indirectReadoutsFromArray([9, 1, 0, 0, 0, 0, 0, 0, 0, 7]).shot, "foyer");
  });

  // The last slot carries the effect bits; each is read on its own, so
  // ao alone, 2, reads as only ambient occlusion on.
  it("decodes the effect bits one by one", () => {
    const r = (bits) => indirectReadoutsFromArray([0, 1, 0, 0, 0, 0, 0, 0, 0, bits]).effects;
    assert.deepEqual(r(0), { probes: false, ao: false, reflections: false });
    assert.deepEqual(r(2), { probes: false, ao: true, reflections: false });
    assert.deepEqual(r(5), { probes: true, ao: false, reflections: true });
  });

  // A short buffer means the page and the bridge disagree; it is reported
  // as a RangeError instead of being read as undefined.
  it("rejects a short indirect readout buffer", () => {
    assert.throws(
      () => indirectReadoutsFromArray(new Float64Array(GI_READOUT_COUNT - 1)),
      (e) => e instanceof RangeError && /need 10 numbers, got 9/.test(e.message),
    );
  });

  // Decodes optional quality-ladder slots 10..15 while clamping out-of-range rung codes.
  it("decodes extended 16-slot quality-ladder telemetry readouts", () => {
    const r = indirectReadoutsFromArray([
      0, 1, 0.9, 108, 5184, 15, 1.75, 90, 0.5, 7,
      0.85, 2, 0.5, 0.5, 1024, 1,
    ]);
    assert.equal(r.renderScale, 0.85);
    assert.equal(r.qualityRungCode, 2);
    assert.equal(r.giScale, 0.5);
    assert.equal(r.giSamples, 0.5);
    assert.equal(r.shadowResolution, 1024);
    assert.equal(r.useProbeGi, true);

    const clamped = indirectReadoutsFromArray([
      0, 1, 1, 108, 5184, 15, 1.7, 90, 0, 7,
      1, 99, 1, 1, 2048, 0,
    ]);
    assert.equal(clamped.useProbeGi, false);
    assert.ok(clamped.qualityRungCode >= 0 && typeof clamped.qualityRung === "string");
  });
});

/** Fake bridge exports: one view with one 3-vertex mesh. */
function fakeExports() {
  const memory = { buffer: new ArrayBuffer(1024) };
  new Float32Array(memory.buffer, 0, 9).set([0, 1, 2, 3, 4, 5, 6, 7, 8]);
  new Uint32Array(memory.buffer, 128, 3).set([0, 1, 2]);
  new Uint32Array(memory.buffer, 256, 4).set([1, 2, 3, 4]);
  new Float64Array(memory.buffer, 512, 10).set([1, 1, 1, 64, 4096, 12.5, 1.8, 140, 2, 3]);
  const calls = [];
  const rec = (name, ret = 0) => (...a) => { calls.push([name, ...a]); return ret; };
  const w = {
    memory,
    render_indirect_new: rec("new", 5),
    render_indirect_mesh_count: () => 1,
    render_indirect_mesh_vertices_ptr: () => 0, render_indirect_mesh_vertices_len: () => 9,
    render_indirect_mesh_indices_ptr: () => 128, render_indirect_mesh_indices_len: () => 3,
    render_indirect_encode: rec("encode", 4),
    render_indirect_commands_ptr: () => 256,
    render_indirect_readouts: () => 10, render_indirect_readouts_ptr: () => 512,
    render_indirect_set_light: rec("light"),
    render_indirect_set_flags: rec("flags"),
    render_indirect_advance: rec("advance"),
    render_indirect_orbit: rec("orbit"),
    render_indirect_zoom: rec("zoom"),
    render_indirect_set_lamp_x: rec("lampX"),
    render_indirect_report_frame_ms: rec("reportFrameMs"),
    render_indirect_set_render_scale: rec("setRenderScale"),
    render_indirect_set_rt_gi_active: rec("setRtGiActive"),
    render_indirect_trace_scene_pack: rec("pack", 8),
    render_indirect_trace_scene_refit: rec("refit", 4),
    render_indirect_trace_scene_pack_ptr: () => 256,
    render_indirect_free: rec("free", -1),
  };
  return { w, calls };
}

const check = (s) => {
  if (s < 0) throw new Error(`status ${s}`);
  return s;
};

describe("indirectClass", () => {
  // Shots cross the bridge as their index in SHOTS and the effects as
  // their bits; with no options the page opens on the foyer with all
  // three effects on, and an unknown shot becomes shot 0 rather than -1.
  it("passes the shot as its number and the effects as bits", () => {
    const { w, calls } = fakeExports();
    const Indirect = indirectClass(w, check);
    assert.equal(new Indirect().handle, 5);
    new Indirect({ shot: "floor", effects: { ao: false } });
    new Indirect({ shot: "attic", effects: { probes: false, ao: false, reflections: false } });
    assert.deepEqual(calls, [["new", 0, 7], ["new", 1, 5], ["new", 0, 0]]);
  });

  // The switch crosses as 1 or 0, the effect toggles as their bits, and
  // time as seconds, each with the view's handle.
  it("forwards the light, the effects, time, orbit and zoom", () => {
    const { w, calls } = fakeExports();
    const view = new (indirectClass(w, check))();
    view.setLight(false);
    view.setLight(true);
    view.setEffects({ reflections: false });
    view.advance(0.5);
    view.orbit(15, -5);
    view.zoom(0.9);
    view.setLampX(1.25);
    const packed = view.packTraceScene();
    const refitted = view.refitTraceScene();
    assert.equal(packed.byteLength, 8);
    assert.equal(refitted.byteLength, 4);
    assert.deepEqual(calls.slice(1), [
      ["light", 5, 0], ["light", 5, 1], ["flags", 5, 3], ["advance", 5, 0.5], ["orbit", 5, 15, -5], ["zoom", 5, 0.9],
      ["lampX", 5, 1.25], ["pack", 5], ["refit", 5],
    ]);
  });

  // Meshes and frames are copied out of linear memory, so later wasm
  // calls that move or reuse that memory cannot change them.
  it("copies indirect meshes and frames out of linear memory", () => {
    const { w, calls } = fakeExports();
    const view = new (indirectClass(w, check))();
    const [m] = view.meshes();
    const frame = view.frame(320, 200);
    new Uint32Array(w.memory.buffer).fill(0);
    assert.equal(m.id, 0);
    assert.deepEqual(Array.from(m.vertices), [0, 1, 2, 3, 4, 5, 6, 7, 8]);
    assert.deepEqual(Array.from(m.indices), [0, 1, 2]);
    assert.deepEqual(Array.from(frame), [1, 2, 3, 4]);
    assert.deepEqual(calls.at(-1), ["encode", 5, 320, 200]);
  });

  // Readouts come back named, straight from the buffer the bridge filled:
  // shot 1 is the floor, and effect bits 3 mean probes and ao on.
  it("reads named indirect readouts", () => {
    const { w } = fakeExports();
    const r = new (indirectClass(w, check))().readouts();
    assert.equal(r.shot, "floor");
    assert.equal(r.on, true);
    assert.equal(r.floorLux, 140);
    assert.deepEqual(r.effects, { probes: true, ao: true, reflections: false });
  });

  // An error status from the bridge, here from free or from building the
  // view, is thrown by `check` instead of being ignored.
  it("throws on an error status from the bridge", () => {
    const { w } = fakeExports();
    const view = new (indirectClass(w, check))();
    assert.throws(() => view.free(), /status -1/);
    w.render_indirect_new = () => -2;
    assert.throws(() => new (indirectClass(w, check))(), /status -2/);
  });

  // Forwards governor frame timings, render scale overrides, and RT GI active flags across FFI.
  it("forwards reportFrameMs setRenderScale and setRtGiActive across FFI", () => {
    const { w, calls } = fakeExports();
    const view = new (indirectClass(w, check))();
    view.reportFrameMs(18.5, true);
    view.reportFrameMs(12.0, false);
    view.reportFrameMs(15.0);
    view.setRenderScale(0.8);
    view.setRtGiActive(true);
    view.setRtGiActive(false);
    assert.deepEqual(calls.slice(1), [
      ["reportFrameMs", 5, 18.5, 1],
      ["reportFrameMs", 5, 12.0, 0],
      ["reportFrameMs", 5, 15.0, -1],
      ["setRenderScale", 5, 0.8],
      ["setRtGiActive", 5, 1],
      ["setRtGiActive", 5, 0],
    ]);
  });
});
