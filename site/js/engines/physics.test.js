// Unit tests for site/js/engines/physics.js: preset/scene resolution, World
// factories, error handling, buffer readers, setters, and loader checks.

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { BridgeError, BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  CLOTH_SCENES,
  ENGINE,
  EXPORTS,
  Integrator,
  PRESETS,
  PhysicsWorld,
  loadPhysics,
  physicsFromExports,
  readWorldMeshSurface,
  readWorldTexture,
  resolveClothSceneCode,
  resolvePresetExport,
} from "./physics.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function makeFakePhysicsExports(overrides = {}) {
  const mem = new ArrayBuffer(4096);
  const w = { memory: { buffer: mem } };
  for (const name of EXPORTS) w[name] = () => 0;
  w.physics_abi_version = () => ABI_VERSION;
  return Object.assign(w, overrides);
}

describe("resolvePresetExport", () => {
  // Resolves every known preset slug to its physics_new_* export name and rejects unknown slugs.
  it("resolves known presets and rejects unknown names", () => {
    for (const [slug, fn] of Object.entries(PRESETS)) {
      assert.equal(resolvePresetExport(slug), fn);
    }
    assert.throws(() => resolvePresetExport("nonexistent"), /unknown physics preset "nonexistent"/);
    assert.throws(() => resolvePresetExport(""), /unknown physics preset/);
  });
});

describe("resolveClothSceneCode", () => {
  // Resolves cloth scene slugs and numeric codes while rejecting invalid names.
  it("resolves cloth scene names and numeric ids", () => {
    assert.equal(resolveClothSceneCode("curtain"), CLOTH_SCENES.curtain);
    assert.equal(resolveClothSceneCode("rope"), CLOTH_SCENES.rope);
    assert.equal(resolveClothSceneCode("tablecloth"), CLOTH_SCENES.tablecloth);
    assert.equal(resolveClothSceneCode("flag"), CLOTH_SCENES.flag);
    assert.equal(resolveClothSceneCode("hanging_chain"), CLOTH_SCENES.hanging_chain);
    assert.equal(CLOTH_SCENES.hanging_chain, 4);
    assert.equal(resolveClothSceneCode(2), 2);
    assert.throws(() => resolveClothSceneCode("cape"), /unknown cloth scene "cape"/);
    assert.throws(() => resolveClothSceneCode(undefined), /unknown cloth scene/);
  });
});

describe("readWorldMeshSurface and readWorldTexture", () => {
  // Returns a Float32Array view when surface floats exist, null when length is zero, and throws BridgeError on failure.
  it("reads optional mesh surface buffers and propagates negative status", () => {
    const w = makeFakePhysicsExports({
      physics_mesh_surface_len: (_h, i) => (i === 0 ? 4 : i === 1 ? 0 : -2),
      physics_mesh_surface_ptr: () => 64,
    });
    new Float32Array(w.memory.buffer, 64, 4).set([0.25, 0.5, 1.0, -1.0]);
    const { bridge } = physicsFromExports(w);

    const surf = readWorldMeshSurface(bridge, 1, 0);
    assert.deepEqual(Array.from(surf), [0.25, 0.5, 1.0, -1.0]);
    assert.equal(readWorldMeshSurface(bridge, 1, 1), null);
    assert.throws(() => readWorldMeshSurface(bridge, 1, 2), BridgeError);
  });

  // Copies procedural texture metadata and pixels out of WASM linear memory so caller buffers survive memory growth.
  it("copies procedural textures as detached Uint8Array buffers", () => {
    const w = makeFakePhysicsExports({
      physics_texture_width: () => 2,
      physics_texture_height: () => 1,
      physics_texture_srgb: (_h, i) => (i === 0 ? 1 : 0),
      physics_texture_pixels_len: () => 8,
      physics_texture_pixels_ptr: () => 128,
    });
    const src = new Uint8Array(w.memory.buffer, 128, 8);
    src.set([10, 20, 30, 255, 40, 50, 60, 255]);
    const { bridge } = physicsFromExports(w);

    const tex = readWorldTexture(bridge, 1, 0);
    assert.equal(tex.id, 0);
    assert.equal(tex.width, 2);
    assert.equal(tex.height, 1);
    assert.equal(tex.srgb, true);
    assert.deepEqual(Array.from(tex.pixels), [10, 20, 30, 255, 40, 50, 60, 255]);

    src[0] = 99;
    assert.equal(tex.pixels[0], 10);

    const linearTex = readWorldTexture(bridge, 1, 1);
    assert.equal(linearTex.srgb, false);
  });
});

function makeFactoryFixture() {
  const calls = [];
  const errBytes = new TextEncoder().encode("invalid parameter");
  const w = makeFakePhysicsExports({
    physics_new_box_drop: () => { calls.push(["box_drop"]); return 1; },
    physics_new_ball_pit: (n) => { calls.push(["ball_pit", n]); return 2; },
    physics_new_cloth: (n) => { calls.push(["cloth", n]); return 3; },
    physics_new_cloth_scene: (code) => { calls.push(["cloth_scene", code]); return 4; },
    physics_new_double_pendulum: (off) => { calls.push(["double_pendulum", off]); return 5; },
    physics_new_driven_oscillator: (...args) => { calls.push(["driven", ...args]); return 6; },
    physics_new_pendulum: () => 0,
    physics_last_error_ptr: () => 512,
    physics_last_error_len: () => errBytes.length,
  });
  new Uint8Array(w.memory.buffer, 512, errBytes.length).set(errBytes);
  return { w, calls };
}

describe("physicsFromExports and World", () => {
  // Exercises all World factory methods including clothScene, doublePendulum, drivenOscillator, and handle <= 0 refusal.
  it("constructs worlds via all static factories and rejects non-positive handles", () => {
    const fixture = makeFactoryFixture();
    const { bridge, World } = physicsFromExports(fixture.w);
    assert.equal(bridge.engine, ENGINE);
    assert.equal(bridge.abiVersion, ABI_VERSION);

    const box = World.create("box_drop");
    assert.ok(box instanceof PhysicsWorld);
    assert.equal(box.handle, 1);
    assert.equal(World.ballPit(50).handle, 2);
    assert.equal(World.cloth(16).handle, 3);
    assert.equal(World.clothScene("flag").handle, 4);
    assert.equal(World.doublePendulum(1e-6).handle, 5);
    assert.equal(World.drivenOscillator(2, 80, 0.3, 1.5, 9).handle, 6);

    assert.deepEqual(fixture.calls, [
      ["box_drop"],
      ["ball_pit", 50],
      ["cloth", 16],
      ["cloth_scene", 3],
      ["double_pendulum", 1e-6],
      ["driven", 2, 80, 0.3, 1.5, 9],
    ]);

    assert.throws(() => World.create("pendulum"), /physics: invalid parameter/);
  });

  // Exercises stepping, readouts, setters, mesh/texture readers, command encoding, and freeing on PhysicsWorld.
  it("delegates stepping setters geometry textures encoding and free to bridge exports", () => {
    const log = [];
    const w = makeFakePhysicsExports({
      physics_new_pendulum: () => 7,
      physics_advance: (h, dt) => { log.push(["step", h, dt]); return 0; },
      physics_push: (h, i, fx, fy, fz) => { log.push(["push", h, i, fx, fy, fz]); return 0; },
      physics_time: () => 1.5,
      physics_momentum: () => 2.25,
      physics_step_time_ms: () => 0.4,
      physics_particle_count: () => 2,
      physics_positions_ptr: () => 64,
      physics_results_ptr: () => 128,
      physics_set_integrator: (h, k) => { log.push(["integrator", h, k]); return 0; },
      physics_set_driven_oscillator_omega: (h, v) => { log.push(["omega", h, v]); return 0; },
      physics_set_driven_oscillator_c: (h, v) => { log.push(["c", h, v]); return 0; },
      physics_set_pendulum_angle: (h, v) => { log.push(["pendulumAngle", h, v]); return 0; },
      physics_set_cradle_speed: (h, v) => { log.push(["cradleSpeed", h, v]); return 0; },
      physics_set_time_scale: (h, v) => { log.push(["timeScale", h, v]); return 0; },
      physics_set_wind: (h, v) => { log.push(["wind", h, v]); return 0; },
      physics_set_restitution: (h, v) => { log.push(["restitution", h, v]); return 0; },
      physics_set_friction: (h, v) => { log.push(["friction", h, v]); return 0; },
      physics_set_camera: (h, y, p, d) => { log.push(["camera", h, y, p, d]); return 0; },
      physics_mesh_count: () => 1,
      physics_mesh_vertices_ptr: () => 256,
      physics_mesh_vertices_len: () => 3,
      physics_mesh_indices_ptr: () => 288,
      physics_mesh_indices_len: () => 3,
      physics_mesh_surface_ptr: () => 320,
      physics_mesh_surface_len: () => 2,
      physics_texture_count: () => 1,
      physics_texture_width: () => 1,
      physics_texture_height: () => 1,
      physics_texture_srgb: () => 1,
      physics_texture_pixels_ptr: () => 352,
      physics_texture_pixels_len: () => 4,
      physics_encode: () => 2,
      physics_commands_ptr: () => 384,
      physics_impacts_len: () => 10,
      physics_impacts_ptr: () => 400,
      physics_free: (h) => { log.push(["free", h]); return 0; },
    });
    new Float64Array(w.memory.buffer, 64, 6).set([1, 2, 3, 4, 5, 6]);
    new Float64Array(w.memory.buffer, 128, 4).set([1.1, 2.2, 3.3, 6.6]);
    new Float32Array(w.memory.buffer, 256, 3).set([0.5, 1.5, 2.5]);
    new Uint32Array(w.memory.buffer, 288, 3).set([0, 1, 2]);
    new Float32Array(w.memory.buffer, 320, 2).set([0.1, 0.9]);
    new Uint8Array(w.memory.buffer, 352, 4).set([12, 34, 56, 255]);
    new Uint32Array(w.memory.buffer, 384, 2).set([99, 100]);
    new Float64Array(w.memory.buffer, 400, 10).set([
      1.2, 2.4, 0.2, 0.0, 0,
      3.5, 4.1, -1.5, 0.0, 1,
    ]);

    const { World } = physicsFromExports(w);
    const world = World.create("pendulum");
    world.step(1 / 60);
    world.push(0, 1, 2, 3);
    assert.equal(world.time, 1.5);
    assert.equal(world.momentum, 2.25);
    assert.equal(world.stepTimeMs, 0.4);
    assert.equal(world.particleCount, 2);
    assert.deepEqual(world.positions(), [1, 2, 3, 4, 5, 6]);
    assert.deepEqual(world.impacts(), [
      { impulse: 1.2, speed: 2.4, x: 0.2, y: 0.0, kind: 0 },
      { impulse: 3.5, speed: 4.1, x: -1.5, y: 0.0, kind: 1 },
    ]);
    assert.deepEqual(world.energy(), { kinetic: 1.1, gravity: 2.2, spring: 3.3, total: 6.6 });

    world.setIntegrator(Integrator.SYMPLECTIC_EULER);
    world.setDrivenOscillatorOmega(8.5);
    world.setDrivenOscillatorC(0.4);
    world.setPendulumAngle(15);
    world.setCradleSpeed(60);
    world.setTimeScale(0.5);
    world.setWind(6.0);
    world.setRestitution(0.7);
    world.setFriction(0.3);
    world.setCamera(30, 15, 8);

    assert.equal(world.meshCount, 1);
    assert.deepEqual(Array.from(world.meshVertices(0)), [0.5, 1.5, 2.5]);
    assert.deepEqual(Array.from(world.meshIndices(0)), [0, 1, 2]);
    assert.equal(world.meshSurface(0).length, 2);
    assert.equal(world.textureCount, 1);
    assert.deepEqual(Array.from(world.texture(0).pixels), [12, 34, 56, 255]);
    assert.deepEqual(Array.from(world.encode(800, 600)), [99, 100]);

    world.free();
    assert.equal(world.handle, 0);
    assert.equal(log.length, 13);
  });

  // Reads live and Landau tennis-racket flip intervals and maps NaN bridge values to null.
  it("reads tennisRacketFlipInterval finite values and maps NaN to null", () => {
    const wFinite = makeFakePhysicsExports({
      physics_new_tennis_racket: () => 9,
      physics_tennis_racket_readout: (_h, idx) => (idx === 0 ? 1.602 : 1.603897),
    });
    const sim = physicsFromExports(wFinite).World.create("tennis_racket");
    assert.deepEqual(sim.tennisRacketFlipInterval(), { live: 1.602, landau: 1.603897 });

    const wPending = makeFakePhysicsExports({
      physics_new_tennis_racket: () => 10,
      physics_tennis_racket_readout: (_h, idx) => (idx === 0 ? Number.NaN : 1.603897),
    });
    const pending = physicsFromExports(wPending).World.create("tennis_racket");
    assert.deepEqual(pending.tennisRacketFlipInterval(), { live: null, landau: 1.603897 });

    const wNone = makeFakePhysicsExports({
      physics_new_pendulum: () => 11,
      physics_tennis_racket_readout: () => Number.NaN,
    });
    const other = physicsFromExports(wNone).World.create("pendulum");
    assert.deepEqual(other.tennisRacketFlipInterval(), { live: null, landau: null });
  });

  // Reads live and Bernoulli hanging-chain periods and maps NaN bridge values to null.
  it("reads hangingChainPeriod finite values and maps NaN to null", () => {
    const wFinite = makeFakePhysicsExports({
      physics_new_cloth_scene: () => 12,
      physics_hanging_chain_readout: (_h, idx) => (idx === 0 ? 1.669 : 1.668368),
    });
    const sim = physicsFromExports(wFinite).World.clothScene("hanging_chain");
    assert.deepEqual(sim.hangingChainPeriod(), { live: 1.669, bernoulli: 1.668368 });

    const wPending = makeFakePhysicsExports({
      physics_new_cloth_scene: () => 13,
      physics_hanging_chain_readout: (_h, idx) => (idx === 0 ? Number.NaN : 1.668368),
    });
    const pending = physicsFromExports(wPending).World.clothScene("hanging_chain");
    assert.deepEqual(pending.hangingChainPeriod(), { live: null, bernoulli: 1.668368 });

    const wNone = makeFakePhysicsExports({
      physics_new_cloth_scene: () => 14,
      physics_hanging_chain_readout: () => Number.NaN,
    });
    const other = physicsFromExports(wNone).World.clothScene("curtain");
    assert.deepEqual(other.hangingChainPeriod(), { live: null, bernoulli: null });
  });

  // Verifies loadPhysics rejects non-bridge WASM bytes with BridgeVersionError even with options supplied.
  it("rejects non-bridge wasm via loadPhysics with options", async () => {
    await assert.rejects(() => loadPhysics(EMPTY_WASM, { simd: false }), BridgeVersionError);
  });
});
