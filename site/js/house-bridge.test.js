import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  HOUSE_READOUT_COUNT,
  HOUSE_SCANNED_MODELS,
  houseClass,
  houseReadoutsFromArray,
} from "./house-bridge.js";
import {
  computeHousePhotoNoise,
  createHouseHandle,
  loadHouseScannedModel,
  readHouseAcousticLayout,
  readHouseCommands,
  readHouseMeshes,
  readHousePhotoMaxSpp,
  readHousePhotoNoiseTarget,
  readHousePose,
  readHouseReadouts,
  readHouseTextureBindings,
  readHouseTextureNeeds,
  readHouseTextures,
  readHouseTraceCamera,
  setHouseTextureBudget,
  stepHouseExposureRgb,
} from "./house-bridge-io.js";

describe("houseReadoutsFromArray", () => {
  // Every slot gets its name, in the order house.rs writes them.
  it("names every house readout slot", () => {
    const r = houseReadoutsFromArray([3, 10, 40, 200, 2, 3, 10, 1, 2, 1, 4, 30, 5.5, 3.2]);
    assert.deepEqual(r, {
      roomsDrawn: 3, rooms: 10, objectsDrawn: 40, objects: 200, portals: 2, lightsInFrame: 3, lights: 10,
      room: 1, lightsHere: 2, doorsClosed: 1, reducedDetail: 4, lodObjects: 30,
      ev100: 5.5, adaptationLuminance: 3.2,
    });
  });

  // A short buffer means the page and the bridge disagree; it is reported instead of read as zeros.
  it("rejects a short house readout buffer", () => {
    assert.throws(() => houseReadoutsFromArray(new Float64Array(HOUSE_READOUT_COUNT - 1)), /need 14 numbers, got 13/);
  });
});

/** Fake bridge exports: one 3-vertex mesh, readouts, a two-word frame, and a log of calls. */
function fakeExports() {
  const memory = { buffer: new ArrayBuffer(2048) };
  new Float32Array(memory.buffer, 0, 18).set(Array.from({ length: 18 }, (_, i) => i));
  new Uint32Array(memory.buffer, 128, 3).set([0, 1, 2]);
  new Float64Array(memory.buffer, 256, 14).set([3, 10, 40, 200, 2, 3, 10, 1, 2, 0, 4, 30, 5.2, 2.8]);
  new Uint32Array(memory.buffer, 512, 2).set([7, 8]);
  const calls = [];
  const log = (name, ret = 0) => (...args) => { calls.push([name, ...args]); return ret; };
  const w = {
    memory,
    house_new: () => 4,
    house_mesh_count: () => 1,
    house_mesh_vertices_ptr: () => 0, house_mesh_vertices_len: () => 18,
    house_mesh_indices_ptr: () => 128, house_mesh_indices_len: () => 3,
    house_encode: log("encode", 2), house_commands_ptr: () => 512,
    house_readouts: () => 14, house_readouts_ptr: () => 256,
    house_pose: () => 4,
    house_look: log("look"), house_walk: log("walk", 1), house_step_exposure: log("stepExposure"), house_set_pose: log("pose"),
    house_set_door: log("door"), house_door_count: () => 11, house_set_view: log("view"),
    house_set_head_bob: log("bob"),
    house_set_autofocus: log("autofocus"),
    house_focus_m: () => 3.25,
    house_free: log("free"),
  };
  return { w, calls };
}

const check = (s) => {
  if (s < 0) throw new Error(`status ${s}`);
  return s;
};

describe("houseClass", () => {
  // Meshes are copied out of linear memory so they survive the memory growing.
  it("copies meshes out", () => {
    const { w } = fakeExports();
    const [m] = new (houseClass(w, check))().meshes();
    assert.equal(m.id, 0);
    assert.equal(m.vertices[17], 17);
    assert.deepEqual(Array.from(m.indices), [0, 1, 2]);
    assert.notEqual(m.vertices.buffer, w.memory.buffer);
  });

  // A frame is the encoded command words, copied out; readouts come back named; the pose reads the first four readout numbers.
  it("reads the frame, readouts and pose", () => {
    const { w } = fakeExports();
    const h = new (houseClass(w, check))();
    assert.deepEqual(Array.from(h.frame(640, 400)), [7, 8]);
    assert.equal(h.readouts().roomsDrawn, 3);
    assert.deepEqual(h.pose(), { x: 3, z: 10, yaw: 40, pitch: 200 });
    assert.equal(h.doorCount(), 11);
  });

  // Every control reaches the bridge with the view's handle; booleans and view names become the numbers the bridge expects.
  it("forwards controls with its handle", () => {
    const { w, calls } = fakeExports();
    const h = new (houseClass(w, check))();
    assert.equal(h.walk(1, 0), true);
    h.stepExposure(0.05);
    h.look(10, -5);
    h.setPose(1, -2, -90, 0);
    h.setDoor(1, false);
    h.setView("map");
    h.setView("walk");
    h.setHeadBob(0.03);
    h.setAutofocus(true, 1.8);
    assert.equal(h.focusM(), 3.25);
    h.free();
    assert.deepEqual(calls, [
      ["walk", 4, 1, 0], ["stepExposure", 4, 0.05], ["look", 4, 10, -5], ["pose", 4, 1, -2, -90, 0], ["door", 4, 1, 0],
      ["view", 4, 1], ["view", 4, 0], ["bob", 4, 0.03], ["autofocus", 4, 1, 1.8], ["free", 4],
    ]);
  });

  // A negative status from the bridge is thrown, not ignored.
  it("throws on a failing status", () => {
    const { w } = fakeExports();
    w.house_set_door = () => -5;
    const h = new (houseClass(w, check))();
    assert.throws(() => h.setDoor(99, true), /status -5/);
  });

  // Procedural textures are copied out of linear memory when exported, and empty otherwise.
  it("copies procedural textures out", () => {
    const { w } = fakeExports();
    const h = new (houseClass(w, check))();
    assert.deepEqual(h.textures(), []);
    new Uint8Array(w.memory.buffer, 1200, 4).set([40, 50, 60, 255]);
    w.house_texture_count = () => 1;
    w.house_texture_width = () => 1;
    w.house_texture_height = () => 1;
    w.house_texture_srgb = () => 0;
    w.house_texture_pixels_ptr = () => 1200;
    w.house_texture_pixels_len = () => 4;
    const [t] = h.textures();
    assert.equal(t.id, 0);
    assert.equal(t.srgb, false);
    assert.deepEqual(Array.from(t.pixels), [40, 50, 60, 255]);
    assert.notEqual(t.pixels.buffer, w.memory.buffer);

    // Progressive texture bindings JSON and surface detail toggle forward cleanly when exported.
    assert.deepEqual(h.textureBindings(), []);
    const bindingBytes = new TextEncoder().encode('[{"albedo":0,"surface":1,"detail":2,"scanned":"wood-floor"}]');
    new Uint8Array(w.memory.buffer, 1400, bindingBytes.length).set(bindingBytes);
    let detailCalls = [];
    w.house_texture_bindings_len = () => bindingBytes.length;
    w.house_texture_bindings_ptr = () => 1400;
    w.house_set_surface_detail = (handle, en) => {
      detailCalls = detailCalls.concat([[handle, en]]);
      return 0;
    };
    assert.equal(h.textureBindings()[0].scanned, "wood-floor");
    h.setSurfaceDetail(false);
    h.setSurfaceDetail(true);
    assert.deepEqual(detailCalls.slice(), [[4, 0], [4, 1]]);
  });

  // Copies packed WGPT and WGRF trace scene bytes out of linear memory when exported, and returns null otherwise.
  it("packs and refits house trace scene bytes", () => {
    const { w } = fakeExports();
    const h = new (houseClass(w, check))();
    assert.equal(h.packTraceScene(), null);
    assert.equal(h.refitTraceScene(), null);
    new Uint8Array(w.memory.buffer, 1400, 4).set([87, 71, 80, 84]);
    w.house_trace_scene_pack = () => 4;
    w.house_trace_scene_refit = () => 4;
    w.house_trace_scene_pack_ptr = () => 1400;
    const full = h.packTraceScene();
    const refit = h.refitTraceScene();
    assert.deepEqual([...full], [87, 71, 80, 84]);
    assert.deepEqual([...refit], [87, 71, 80, 84]);
    assert.notEqual(full.buffer, w.memory.buffer);
  });

  // Supports seeded construction, scanned .sbmesh upload with alloc/free, and direct IO helper calls.
  it("forwards seeded construction scanned model uploads and IO helpers", () => {
    const { w } = fakeExports();
    const log = [];
    let uploadedBytes = null;
    w.house_new_with_seed = (seed) => {
      log.push(["newSeed", seed]);
      return 9;
    };
    w.house_mem_alloc = (len) => {
      log.push(["alloc", len]);
      return 1600;
    };
    w.house_mem_free = (ptr, len) => {
      log.push(["freeMem", ptr, len]);
    };
    w.house_load_scanned_model = (handle, code, ptr, len) => {
      uploadedBytes = [...new Uint8Array(w.memory.buffer, ptr, len)];
      log.push(["loadScanned", handle, code, len]);
      return 3;
    };

    const House = houseClass(w, check);
    const h = new House(202);
    assert.equal(h.handle, 9);
    assert.equal(h.loadScannedModel("ceramic_vase", new Uint8Array([83, 66, 77, 83])), 3);
    assert.equal(h.loadScannedModel("unknown_kind", new Uint8Array([1, 2])), 0);
    assert.equal(h.loadScannedModel("brass_vase", new Uint8Array(0)), 0);
    assert.deepEqual(uploadedBytes, [83, 66, 77, 83]);
    assert.deepEqual(log, [
      ["newSeed", 202],
      ["alloc", 4],
      ["loadScanned", 9, HOUSE_SCANNED_MODELS.ceramic_vase, 4],
      ["freeMem", 1600, 4],
    ]);

    assert.equal(createHouseHandle(w, 303), 9);
    assert.equal(loadHouseScannedModel(w, check, 9, HOUSE_SCANNED_MODELS.alarm_clock, new Uint8Array([1, 2])), 3);
    assert.equal(readHouseMeshes(w, check, 9).length, 1);
    assert.deepEqual(readHouseTextures(w, check, 9), []);
    assert.deepEqual(readHouseTextureBindings(w, check, 9), []);
    assert.deepEqual([...readHouseCommands(w, check, 9, 320, 200)], [7, 8]);
    assert.deepEqual(readHousePose(w, check, 9), { x: 3, z: 10, yaw: 40, pitch: 200 });
    assert.equal(readHouseReadouts(w, check, 9, houseReadoutsFromArray).roomsDrawn, 3);
  });

  // Exercises readHouseTraceCamera, computeHousePhotoNoise, readHousePhotoNoiseTarget, and readHousePhotoMaxSpp directly.
  it("reads house trace camera and computes house photo noise and constants", () => {
    const { w } = fakeExports();
    const camF32 = new Float32Array(w.memory.buffer, 768, 28);
    camF32[0] = 1.5;
    camF32[3] = 0.25;
    let nextPtr = 1024;
    const freed = [];
    w.house_trace_camera = () => 28;
    w.house_trace_camera_ptr = () => 768;
    w.house_mem_alloc = (bytes) => {
      const ptr = nextPtr;
      nextPtr += bytes;
      return ptr;
    };
    w.house_mem_free = (ptr, bytes) => freed.push([ptr, bytes]);
    w.house_photo_noise_estimate = (halfPtr, fullPtr, width, height) => {
      const len = width * height * 3;
      const half = new Float32Array(w.memory.buffer, halfPtr, len);
      const full = new Float32Array(w.memory.buffer, fullPtr, len);
      return Math.abs(full[0] - half[0]);
    };
    w.house_photo_noise_target = () => 0.02;
    w.house_photo_max_spp = () => 256;

    const cam = readHouseTraceCamera(w, check, 4, 64, 40);
    assert.equal(cam.length, 28);
    assert.equal(cam[0], 1.5);
    assert.equal(cam[3], 0.25);

    const half = new Float32Array(2 * 2 * 3).fill(0.5);
    const full = new Float32Array(2 * 2 * 3).fill(0.53);
    const est = computeHousePhotoNoise(w, half, full, 2, 2);
    assert.ok(Math.abs(est - 0.03) < 1e-5);
    assert.equal(freed.length, 2);
    assert.equal(computeHousePhotoNoise({}, half, full, 2, 2), -1);
    assert.equal(readHousePhotoNoiseTarget(w), 0.02);
    assert.equal(readHousePhotoNoiseTarget({}), 0.02);
    assert.equal(readHousePhotoMaxSpp(w), 256);
    assert.equal(readHousePhotoMaxSpp({}), 256);
  });

  // Exercises readHouseTextureNeeds and setHouseTextureBudget directly including missing exports and 64-bit byte split.
  it("reads house texture needs and sets 64-bit texture budget", () => {
    const { w } = fakeExports();
    new Uint32Array(w.memory.buffer, 512, 2).set([1024, 512]);
    let budgetArgs = null;
    w.house_texture_needs_len = () => 2;
    w.house_texture_needs_ptr = () => 512;
    w.house_set_texture_budget = (h, lo, hi, mult) => {
      budgetArgs = [h, lo, hi, mult];
      return 0;
    };
    assert.deepEqual([...readHouseTextureNeeds(w, check, 4)], [1024, 512]);
    assert.deepEqual([...readHouseTextureNeeds({}, check, 4)], []);
    setHouseTextureBudget(w, check, 4, 16 * 1024 * 1024, 4);
    assert.deepEqual(budgetArgs, [4, 16 * 1024 * 1024, 0, 4]);
    setHouseTextureBudget({}, check, 4, 16 * 1024 * 1024, 16);
  });

  // Exercises readHouseAcousticLayout directly, copying f64 words out of WASM memory.
  it("reads house acoustic layout and returns empty when export is absent", () => {
    const { w } = fakeExports();
    new Float64Array(w.memory.buffer, 1024, 6).set([1, 10, 0, 11, 0, 1]);
    w.house_acoustic_layout_len = () => 6;
    w.house_acoustic_layout_ptr = () => 1024;
    assert.deepEqual([...readHouseAcousticLayout(w, check, 4)], [1, 10, 0, 11, 0, 1]);
    assert.deepEqual([...readHouseAcousticLayout({}, check, 4)], []);
  });

  // Exercises house setLivedIn forwarding and no-op fallback when export is absent.
  it("forwards setLivedIn age and use parameters to house wasm", () => {
    const { w } = fakeExports();
    let call = null;
    w.house_set_lived_in = (h, age, use) => {
      call = [h, age, use];
      return 0;
    };
    const House = houseClass(w, check);
    const h = new House();
    h.setLivedIn(0, 0);
    assert.deepEqual(call, [h.handle, 0, 0]);
    delete w.house_set_lived_in;
    h.setLivedIn(40, 0.5);
  });

  // Verifies stepHouseExposureRgb copies RGB floats into linear memory and House resolution methods forward and fall back cleanly.
  it("forwards house exposure rgb and dynamic resolution controls", () => {
    const { w } = fakeExports();
    const calls = [];
    const freed = [];
    w.house_mem_alloc = () => 1200;
    w.house_mem_free = (ptr, len) => { freed.push([ptr, len]); };
    w.house_step_exposure_rgb = (h, ptr, len, dt) => {
      const copied = Array.from(new Float32Array(w.memory.buffer, ptr, len));
      calls.push(["expRgb", h, copied, dt]);
      return 0;
    };
    w.house_step_exposure = (h, dt) => { calls.push(["expCpu", h, dt]); return 0; };
    w.house_step_resolution = (h, cost, iv, gpu) => {
      calls.push(["stepRes", h, cost, iv, gpu]);
      return 0.75;
    };
    w.house_set_resolution_bounds = (h, lo, hi) => { calls.push(["bounds", h, lo, hi]); return 0; };
    w.house_set_render_scale = (h, s) => { calls.push(["setScale", h, s]); return 0; };
    w.house_render_scale = (h) => { calls.push(["getScale", h]); return 0.75; };

    const rgb = new Float32Array([0.2, 0.4, 0.6]);
    assert.equal(stepHouseExposureRgb(w, check, 4, rgb, 0.05), true);
    assert.equal(freed.length, 1);
    assert.equal(stepHouseExposureRgb(w, check, 4, new Float32Array(2), 0.05), false);

    const House = houseClass(w, check);
    const house = new House();
    house.stepExposureRgb(rgb, 0.1);
    house.stepExposureRgb(null, 0.1);
    assert.equal(house.stepResolution(24, null, 18), 0.75);
    house.setResolutionBounds(0.5, 0.85);
    house.setRenderScale(0.75);
    assert.equal(house.renderScale(), 0.75);

    assert.deepEqual(calls, [
      ["expRgb", 4, [0.20000000298023224, 0.4000000059604645, 0.6000000238418579], 0.05],
      ["expRgb", house.handle, [0.20000000298023224, 0.4000000059604645, 0.6000000238418579], 0.1],
      ["expCpu", house.handle, 0.1],
      ["stepRes", house.handle, 24, -1, 18],
      ["bounds", house.handle, 0.5, 0.85],
      ["setScale", house.handle, 0.75],
      ["getScale", house.handle],
    ]);

    delete w.house_step_resolution;
    delete w.house_render_scale;
    assert.equal(house.stepResolution(24, 24, 24), 1);
    assert.equal(house.renderScale(), 1);
  });

  // Uses house_new_with_seed_lazy when probes lazy is requested and forwards bakeProbes cleanly.
  it("supports lazy probe construction and on-demand bakeProbes forwarding", () => {
    const { w } = fakeExports();
    let lazySeed = null;
    let bakeCalls = 0;
    let bakedHandle = null;
    w.house_new_with_seed_lazy = (seed) => {
      lazySeed = seed;
      return 12;
    };
    w.house_bake_probes = (h) => {
      bakedHandle = h;
      bakeCalls += 1;
      return bakeCalls === 1 ? 1 : 0;
    };
    const House = houseClass(w, check);
    const lazy = new House(202, { probes: "lazy" });
    assert.equal(lazy.handle, 12);
    assert.equal(lazySeed, 202);
    assert.equal(lazy.bakeProbes(), true);
    assert.equal(lazy.bakeProbes(), false);
    assert.equal(bakedHandle, 12);
    assert.equal(bakeCalls, 2);

    // Falls back gracefully when lazy exports are absent.
    delete w.house_new_with_seed_lazy;
    delete w.house_bake_probes;
    const fallback = new House(202, { probes: "lazy" });
    assert.equal(fallback.handle, 4);
    assert.equal(fallback.bakeProbes(), false);
  });
});
