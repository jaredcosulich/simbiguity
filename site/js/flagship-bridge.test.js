import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  FLAGSHIP_MODES,
  FLAGSHIP_PRESETS,
  FLAGSHIP_QUALITY_READOUT_COUNT,
  FLAGSHIP_QUALITY_RUNGS,
  FLAGSHIP_READOUT_COUNT,
  FLAGSHIP_SCANNED_MODELS,
  FLAGSHIP_TIERS,
  flagshipClass,
  flagshipReadoutsFromArray,
} from "./flagship-bridge.js";
import {
  bakeFlagshipProbes,
  computeRenderPhotoNoise,
  createFlagshipHandle,
  loadFlagshipBake,
  loadFlagshipScannedModel,
  readFlagshipAcousticLayout,
  readFlagshipCommands,
  readFlagshipMeshWears,
  readFlagshipMeshes,
  readFlagshipPhotoPixels,
  readFlagshipReadouts,
  readFlagshipTextureBindings,
  readFlagshipTextureNeeds,
  readFlagshipTextures,
  readFlagshipTraceCamera,
  readFlagshipTraceScene,
  readFlagshipTraceSceneRefit,
  readFlagshipTraceSceneRefitView,
  readFlagshipTraceSceneView,
  readRenderPhotoMaxSpp,
  readRenderPhotoNoiseTarget,
  setFlagshipTextureBudget,
} from "./flagship-bridge-io.js";

describe("flagshipReadoutsFromArray", () => {
  // Decodes all 13 numeric slots into named camera, lighting, geometry, seed and adaptation fields.
  it("decodes a full readout array into structured fields", () => {
    const arr = new Float64Array([
      -1.35, 1.65, 1.55,
      -39.0, -8.0,
      7.4, 0.85,
      22, 36314,
      FLAGSHIP_PRESETS.golden,
      FLAGSHIP_MODES.room,
      101,
      4.25,
    ]);
    assert.deepEqual(flagshipReadoutsFromArray(arr), {
      eye: { x: -1.35, y: 1.65, z: 1.55 },
      yawDeg: -39.0,
      pitchDeg: -8.0,
      ev100: 7.4,
      renderScale: 0.85,
      propCount: 22,
      triangleCount: 36314,
      preset: "golden",
      mode: "room",
      seed: 101,
      adaptationLuminance: 4.25,
    });
  });

  // Throws a RangeError when the buffer has fewer slots than FLAGSHIP_READOUT_COUNT.
  it("throws RangeError on short readout buffers", () => {
    assert.throws(() => flagshipReadoutsFromArray(new Float64Array(FLAGSHIP_READOUT_COUNT - 1)), RangeError);
  });

  // Unknown preset or mode indices fall back safely to noon and room.
  it("falls back to noon and room for unknown codes", () => {
    const out = flagshipReadoutsFromArray([0, 0, 0, 0, 0, 0, 1, 3, 100, 99, 99, 7, 1.0]);
    assert.equal(out.preset, "noon");
    assert.equal(out.mode, "room");
  });

  // Decodes open, studio, and reflections showcase mode indices into named mode strings.
  it("decodes open studio and reflections showcase mode codes", () => {
    const open = flagshipReadoutsFromArray([
      0, 1.6, 1.4, 0, -12, 5.4, 0.85, 5, 12000, 0, FLAGSHIP_MODES.open, 101, 1.0,
    ]);
    const studio = flagshipReadoutsFromArray([
      0, 1.6, 2.3, 0, -11, 5.4, 0.85, 6, 18000, 0, FLAGSHIP_MODES.studio, 101, 1.0,
    ]);
    const refl = flagshipReadoutsFromArray([
      0, 1.6, 2.0, 0, -10, 8.0, 0.85, 31, 40000, 0, FLAGSHIP_MODES.reflections, 101, 1.0,
    ]);
    assert.equal(open.mode, "open");
    assert.equal(studio.mode, "studio");
    assert.equal(refl.mode, "reflections");
    assert.equal(FLAGSHIP_MODES.reflections, 4);
  });

  // Decodes the 18-slot readout buffer including quality-ladder rung, GI scale/samples, shadow resolution, and probe fallback flag.
  it("decodes extended 18 slot quality ladder telemetry and clamps rung codes", () => {
    assert.equal(FLAGSHIP_QUALITY_READOUT_COUNT, 18);
    assert.deepEqual(FLAGSHIP_QUALITY_RUNGS, [
      "full",
      "gi-scale",
      "gi-samples",
      "render-scale",
      "shadows",
      "probe-gi",
    ]);
    const giScale = flagshipReadoutsFromArray([
      -1.35, 1.65, 1.55, -39, -8, 7.4, 1.0, 35, 42000, 0, 0, 101, 4.25,
      1, 0.5, 1.0, 2048, 0.0,
    ]);
    assert.equal(giScale.qualityRungCode, 1);
    assert.equal(giScale.qualityRung, "gi-scale");

    const renderScale = flagshipReadoutsFromArray([
      -1.35, 1.65, 1.55, -39, -8, 7.4, 0.8, 35, 42000, 0, 0, 101, 4.25,
      3, 0.5, 0.5, 2048, 0.0,
    ]);
    assert.equal(renderScale.qualityRungCode, 3);
    assert.equal(renderScale.qualityRung, "render-scale");

    const withCurtain = flagshipReadoutsFromArray([
      -1.35, 1.65, 1.55, -39, -8, 7.4, 0.8, 35, 42000, 0, 0, 101, 4.25,
      0, 1.0, 1.0, 2048, 0.0, 0.42,
    ]);
    assert.equal(withCurtain.curtainSpeed, 0.42);

    const full = flagshipReadoutsFromArray([
      -1.35, 1.65, 1.55, -39, -8, 7.4, 0.75, 35, 42000, 0, 0, 101, 4.25,
      5, 0.5, 0.5, 1024, 1.0,
    ]);
    assert.equal(full.qualityRungCode, 5);
    assert.equal(full.qualityRung, "probe-gi");
    assert.equal(full.giScale, 0.5);
    assert.equal(full.giSamples, 0.5);
    assert.equal(full.shadowResolution, 1024);
    assert.equal(full.useProbeGi, true);

    const clamped = flagshipReadoutsFromArray([
      0, 1.6, 0, 0, 0, 6.0, 1.0, 10, 1000, 0, 0, 101, 1.0,
      99, 1.0, 1.0, 2048, 0.0,
    ]);
    assert.equal(clamped.qualityRungCode, 5);
    assert.equal(clamped.qualityRung, "probe-gi");
    assert.equal(clamped.useProbeGi, false);
  });
});

describe("flagshipClass", () => {
  // Wraps WASM handle construction, mesh/texture extraction, frame encoding, readouts and free.
  it("bridges constructor controls meshes textures frame readouts and free", () => {
    const memory = new WebAssembly.Memory({ initial: 1 });
    const f32 = new Float32Array(memory.buffer, 0, 16);
    f32.set([1, 2, 3, 0, 1, 0]);
    const u32 = new Uint32Array(memory.buffer, 128, 8);
    u32.set([0, 1, 2, 42, 43]);
    const u8 = new Uint8Array(memory.buffer, 256, 8);
    u8.set([255, 128, 64, 255]);
    const f64 = new Float64Array(memory.buffer, 512, FLAGSHIP_READOUT_COUNT);
    f64.set([0, 1.6, 0, 0, 0, 3.8, 0.85, 22, 36000, 2, 0, 202, 2.5]);

    let calls = [];
    const recordCall = (entry) => {
      calls = calls.concat([entry]);
    };
    const exports = {
      memory,
      render_flagship_new: (p, m, s) => {
        recordCall(["new", p, m, s]);
        return 7;
      },
      render_flagship_mesh_count: () => 1,
      render_flagship_mesh_vertices_len: () => 6,
      render_flagship_mesh_vertices_ptr: () => 0,
      render_flagship_mesh_indices_len: () => 3,
      render_flagship_mesh_indices_ptr: () => 128,
      render_flagship_mesh_surface_len: () => 0,
      render_flagship_mesh_surface_ptr: () => 0,
      render_flagship_texture_count: () => 1,
      render_flagship_texture_width: () => 1,
      render_flagship_texture_height: () => 1,
      render_flagship_texture_srgb: () => 1,
      render_flagship_texture_pixels_len: () => 4,
      render_flagship_texture_pixels_ptr: () => 256,
      render_flagship_set_preset: (h, p) => {
        recordCall(["preset", h, p]);
        return 0;
      },
      render_flagship_set_mode: (h, m) => {
        recordCall(["mode", h, m]);
        return 0;
      },
      render_flagship_set_seed: (h, s) => {
        recordCall(["seed", h, s]);
        return 0;
      },
      render_flagship_look: (h, dy, dp) => {
        recordCall(["look", h, dy, dp]);
        return 0;
      },
      render_flagship_step: (h, f, s, dt) => {
        recordCall(["step", h, f, s, dt]);
        return 0;
      },
      render_flagship_step_exposure: (h, dt) => {
        recordCall(["stepExposure", h, dt]);
        return 0;
      },
      render_flagship_report_frame_ms: (h, ms) => {
        recordCall(["ms", h, ms]);
        return 0;
      },
      render_flagship_set_tier: (h, tier) => {
        recordCall(["tier", h, tier]);
        return 0;
      },
      render_flagship_reset: (h) => {
        recordCall(["reset", h]);
        return 0;
      },
      render_flagship_encode: () => 2,
      render_flagship_commands_ptr: () => 128 + 12,
      render_flagship_readouts: () => FLAGSHIP_READOUT_COUNT,
      render_flagship_readouts_ptr: () => 512,
      render_flagship_free: (h) => {
        recordCall(["free", h]);
        return 0;
      },
    };
    const Flagship = flagshipClass(exports, (n) => n);
    const v = new Flagship({ preset: "lamplight", mode: "room", seed: 202 });
    assert.equal(v.meshes().length, 1);
    assert.equal(v.meshes()[0].surface, null);
    assert.equal(v.textures().length, 1);
    assert.deepEqual([...v.frame(640, 400)], [42, 43]);
    assert.equal(v.readouts().preset, "lamplight");
    assert.equal(v.readouts().adaptationLuminance, 2.5);
    v.setPreset("moonlight");
    v.setMode("seeds");
    v.setSeed(303);
    v.look(0.1, -0.05);
    v.step(1, 0, 0.016);
    v.stepExposure(0.05);
    v.reportFrameMs(8.5);
    v.setTier("laptop");
    v.setTier(FLAGSHIP_TIERS.phone);
    v.reset();
    v.free();
    assert.equal(calls[0][0], "new");
    assert.ok(calls.some(([op, h, dt]) => op === "stepExposure" && h === 7 && dt === 0.05));
    assert.ok(calls.some(([op, h, t]) => op === "tier" && h === 7 && t === 1));
    assert.ok(calls.some(([op, h, t]) => op === "tier" && h === 7 && t === 0));
    assert.equal(calls[calls.length - 1][0], "free");
  });

  // Uses fast baked construction, reads lightmap UVs, uploads sbbake bytes with alloc/free, and forwards mixing controls.
  it("supports fast baked init lightmap UVs loadBake and live mixing exports", () => {
    const memory = new WebAssembly.Memory({ initial: 1 });
    const lm = new Float32Array(memory.buffer, 1024, 4);
    lm.set([0.1, 0.2, 0.8, 0.9]);
    const calls = [];
    let copiedBake = null;
    const exports = {
      memory,
      render_flagship_new: () => {
        throw new Error("should use fast baked constructor");
      },
      render_flagship_new_baked: (p, m, s) => {
        calls.push(["newBaked", p, m, s]);
        return 11;
      },
      render_flagship_mesh_count: () => 1,
      render_flagship_mesh_vertices_len: () => 6,
      render_flagship_mesh_vertices_ptr: () => 0,
      render_flagship_mesh_indices_len: () => 3,
      render_flagship_mesh_indices_ptr: () => 64,
      render_flagship_mesh_surface_len: () => 0,
      render_flagship_mesh_surface_ptr: () => 0,
      render_flagship_mesh_lightmap_uv_len: () => 4,
      render_flagship_mesh_lightmap_uv_ptr: () => 1024,
      render_mem_alloc: (len) => {
        calls.push(["alloc", len]);
        return 2048;
      },
      render_mem_free: (ptr, len) => {
        calls.push(["freeMem", ptr, len]);
      },
      render_flagship_load_bake: (h, ptr, len) => {
        copiedBake = [...new Uint8Array(memory.buffer, ptr, len)];
        calls.push(["loadBake", h, len]);
        return 0;
      },
      render_flagship_set_bake_enabled: (h, en) => {
        calls.push(["setBakeEnabled", h, en]);
        return 0;
      },
      render_flagship_set_light_scales: (h, ...s) => {
        calls.push(["setLightScales", h, ...s]);
        return 0;
      },
      render_flagship_set_carried_box: (h, t) => {
        calls.push(["setCarriedBox", h, t]);
        return 0;
      },
      render_flagship_set_ev100: (h, ev) => {
        calls.push(["setEv100", h, ev]);
        return 0;
      },
    };
    const Flagship = flagshipClass(exports, (n) => n);
    const v = new Flagship({ preset: "lamplight", mode: "room", seed: 101, baked: true });
    const [mesh] = v.meshes();
    assert.deepEqual([...mesh.lightmapUvs].map((x) => Math.round(x * 10)), [1, 2, 8, 9]);
    v.loadBake(new Uint8Array([83, 66, 66, 75]));
    v.setBakeEnabled(true);
    v.setLightScales(0, 0.3, 0, 0, 0);
    v.setCarriedBox(0.5);
    v.setEv100(2.4);
    assert.deepEqual(copiedBake, [83, 66, 66, 75]);
    assert.deepEqual(calls, [
      ["newBaked", FLAGSHIP_PRESETS.lamplight, FLAGSHIP_MODES.room, 101],
      ["alloc", 4],
      ["loadBake", 11, 4],
      ["freeMem", 2048, 4],
      ["setBakeEnabled", 11, 1],
      ["setLightScales", 11, 0, 0.3, 0, 0, 0],
      ["setCarriedBox", 11, 0.5],
      ["setEv100", 11, 2.4],
    ]);

    // Direct calls to flagship-bridge-io helpers verify handle, mesh, texture, and bake IO.
    const texExports = {
      ...exports,
      render_flagship_texture_count: () => 1,
      render_flagship_texture_width: () => 1,
      render_flagship_texture_height: () => 1,
      render_flagship_texture_srgb: () => 1,
      render_flagship_texture_pixels_len: () => 4,
      render_flagship_texture_pixels_ptr: () => 0,
    };
    const hDirect = createFlagshipHandle(
      texExports,
      { preset: "lamplight", mode: "room", seed: 101, baked: true },
      FLAGSHIP_PRESETS,
      FLAGSHIP_MODES,
    );
    assert.equal(hDirect, 11);
    assert.equal(readFlagshipMeshes(texExports, (n) => n, hDirect).length, 1);
    const wearExports = {
      ...texExports,
      render_flagship_mesh_wear_len: () => 4,
      render_flagship_mesh_wear_ptr: () => 0,
    };
    const directWears = readFlagshipMeshWears(wearExports, (n) => n, hDirect);
    assert.equal(directWears.length, 1);
    assert.equal(directWears[0].id, 0);
    assert.equal(directWears[0].wear.length, 4);
    assert.equal(readFlagshipTextures(texExports, (n) => n, hDirect).length, 1);
    loadFlagshipBake(texExports, (n) => n, hDirect, new Uint8Array([1, 2, 3, 4]));

    // Progressive texture-bindings JSON, surface-detail toggle, trace pack/camera, and CPU photo read helpers.
    const jsonBytes = new TextEncoder().encode('[{"albedo":0,"surface":1,"detail":2,"scanned":"plaster"}]');
    new Uint8Array(memory.buffer, 3072, jsonBytes.length).set(jsonBytes);
    new Uint8Array(memory.buffer, 3584, 4).set([87, 71, 80, 84]);
    new Float32Array(memory.buffer, 3600, 4).set([1.5, 2.5, 3.5, 4.5]);
    new Uint8ClampedArray(memory.buffer, 3648, 4).set([10, 20, 30, 255]);
    let detailLog = [];
    const extExports = {
      ...texExports,
      render_flagship_texture_bindings_len: () => jsonBytes.length,
      render_flagship_texture_bindings_ptr: () => 3072,
      render_flagship_set_surface_detail: (h, en) => {
        detailLog = detailLog.concat([[h, en]]);
        return 0;
      },
      render_flagship_trace_scene_pack: () => 4,
      render_flagship_trace_scene_pack_ptr: () => 3584,
      render_flagship_trace_camera: () => 4,
      render_flagship_trace_camera_ptr: () => 3600,
      render_flagship_photo_pixels_len: () => 4,
      render_flagship_photo_pixels_ptr: () => 3648,
    };
    const bindings = readFlagshipTextureBindings(extExports, (n) => n, hDirect);
    assert.equal(bindings.length, 1);
    assert.equal(bindings[0].scanned, "plaster");
    assert.deepEqual([...readFlagshipTraceScene(extExports, (n) => n, hDirect)], [87, 71, 80, 84]);
    assert.deepEqual([...readFlagshipTraceCamera(extExports, (n) => n, hDirect, 64, 40)], [1.5, 2.5, 3.5, 4.5]);
    assert.deepEqual([...readFlagshipPhotoPixels(extExports, (n) => n, hDirect)], [10, 20, 30, 255]);

    const FlagshipExt = flagshipClass(extExports, (n) => n);
    const vExt = new FlagshipExt({ preset: "lamplight", mode: "room", seed: 101, baked: true });
    assert.equal(vExt.textureBindings()[0].scanned, "plaster");
    vExt.setSurfaceDetail(false);
    vExt.setSurfaceDetail(true);
    assert.deepEqual(detailLog.slice(), [[11, 0], [11, 1]]);
  });

  // Forwards setRenderScale and reads commands, readouts, trace scene, trace camera, and photo pixels.
  it("forwards render scale override and delegates IO buffer reads", () => {
    const memory = new WebAssembly.Memory({ initial: 1 });
    new Uint32Array(memory.buffer, 0, 3).set([7, 8, 9]);
    const readoutSlots = new Float64Array(memory.buffer, 64, FLAGSHIP_READOUT_COUNT);
    readoutSlots.set([1, 2, 3, 10, -5, 6.5, 1.0, 12, 9000, 0, 0, 101, 2.0]);
    new Uint8Array(memory.buffer, 256, 4).set([87, 71, 80, 84]);
    new Float32Array(memory.buffer, 320, 4).set([0.5, 1.5, 2.5, 3.5]);
    new Uint8ClampedArray(memory.buffer, 384, 4).set([10, 20, 30, 255]);
    const exports = {
      memory,
      render_flagship_new: () => 5,
      render_flagship_set_render_scale: (h, s) => {
        assert.equal(h, 5);
        readoutSlots[6] = s;
        return 0;
      },
      render_flagship_encode: () => 3,
      render_flagship_commands_ptr: () => 0,
      render_flagship_readouts: () => FLAGSHIP_READOUT_COUNT,
      render_flagship_readouts_ptr: () => 64,
      render_flagship_trace_scene_pack: () => 4,
      render_flagship_trace_scene_refit: () => 4,
      render_flagship_trace_scene_pack_ptr: () => 256,
      render_flagship_trace_camera: () => 4,
      render_flagship_trace_camera_ptr: () => 320,
      render_flagship_photo_pixels_len: () => 4,
      render_flagship_photo_pixels_ptr: () => 384,
    };
    const Flagship = flagshipClass(exports, (n) => n);
    const v = new Flagship();
    assert.equal(v.readouts().renderScale, 1.0);
    v.setRenderScale(0.67);
    assert.equal(v.readouts().renderScale, 0.67);
    assert.deepEqual([...v.frame(64, 40)], [7, 8, 9]);
    assert.deepEqual([...v.packTraceScene()], [87, 71, 80, 84]);
    assert.deepEqual([...v.refitTraceScene()], [87, 71, 80, 84]);
    assert.deepEqual([...v.traceCamera(64, 40)], [0.5, 1.5, 2.5, 3.5]);
    assert.deepEqual([...v.photoPixels()], [10, 20, 30, 255]);

    assert.deepEqual([...readFlagshipCommands(exports, (n) => n, 5, 64, 40)], [7, 8, 9]);
    assert.equal(readFlagshipReadouts(exports, (n) => n, 5, flagshipReadoutsFromArray).renderScale, 0.67);
    assert.deepEqual([...readFlagshipTraceScene(exports, (n) => n, 5)], [87, 71, 80, 84]);
    assert.deepEqual([...readFlagshipTraceSceneRefit(exports, (n) => n, 5)], [87, 71, 80, 84]);
    assert.deepEqual(
      [...readFlagshipTraceSceneRefit({ ...exports, render_flagship_trace_scene_refit: undefined }, (n) => n, 5)],
      [87, 71, 80, 84],
    );
    assert.deepEqual([...readFlagshipTraceCamera(exports, (n) => n, 5, 64, 40)], [0.5, 1.5, 2.5, 3.5]);
    assert.deepEqual([...readFlagshipPhotoPixels(exports, (n) => n, 5)], [10, 20, 30, 255]);
  });

  // Uploads scanned CC0 .sbmesh assets into matching flagship slots with alloc and free.
  it("uploads scanned models via loadModel and loadFlagshipScannedModel", () => {
    const memory = new WebAssembly.Memory({ initial: 1 });
    const log = [];
    let copied = null;
    const exports = {
      memory,
      render_flagship_new: () => 12,
      render_mem_alloc: (len) => {
        log.push(["alloc", len]);
        return 512;
      },
      render_mem_free: (ptr, len) => {
        log.push(["free", ptr, len]);
      },
      render_flagship_load_model: (h, code, ptr, len) => {
        copied = [...new Uint8Array(memory.buffer, ptr, len)];
        log.push(["loadModel", h, code, len]);
        return 2;
      },
    };
    const Flagship = flagshipClass(exports, (n) => n);
    const v = new Flagship();
    assert.equal(v.loadModel("brass_vase", new Uint8Array([83, 66, 77, 83])), 2);
    assert.equal(v.loadModel("unknown", new Uint8Array([1])), 0);
    assert.equal(loadFlagshipScannedModel(exports, (n) => n, 12, FLAGSHIP_SCANNED_MODELS.alarm_clock, new Uint8Array([9, 8])), 2);
    assert.deepEqual(copied, [9, 8]);
    assert.deepEqual(log, [
      ["alloc", 4],
      ["loadModel", 12, FLAGSHIP_SCANNED_MODELS.brass_vase, 4],
      ["free", 512, 4],
      ["alloc", 2],
      ["loadModel", 12, FLAGSHIP_SCANNED_MODELS.alarm_clock, 2],
      ["free", 512, 2],
    ]);
  });

  // Uses fast new_baked constructor for probes lazy, delegates bakeProbes, and exposes zero-copy WASM trace views.
  it("supports lazy probe startup bakeProbes and zero-copy trace scene views", () => {
    const memory = new WebAssembly.Memory({ initial: 1 });
    new Uint8Array(memory.buffer, 256, 4).set([87, 71, 80, 84]);
    new Uint8Array(memory.buffer, 320, 4).set([87, 71, 82, 70]);
    const calls = [];
    const exports = {
      memory,
      render_flagship_new: (p, m, s) => {
        calls.push(["new", p, m, s]);
        return 1;
      },
      render_flagship_new_baked: (p, m, s) => {
        calls.push(["newBaked", p, m, s]);
        return 2;
      },
      render_flagship_bake_probes: (h) => {
        calls.push(["bakeProbes", h]);
        return 0;
      },
      render_flagship_trace_scene_pack: () => 4,
      render_flagship_trace_scene_refit: () => 4,
      render_flagship_trace_scene_pack_ptr: () => 256,
    };
    const Flagship = flagshipClass(exports, (n) => n);
    const lazyView = new Flagship({ preset: "golden", mode: "room", seed: 101, probes: "lazy" });
    assert.equal(lazyView.handle, 2);
    lazyView.bakeProbes();
    bakeFlagshipProbes(exports, (n) => n, 2);
    // Missing export is a safe no-op.
    bakeFlagshipProbes({ ...exports, render_flagship_bake_probes: undefined }, (n) => n, 2);

    const fullView = lazyView.packTraceSceneView();
    assert.equal(fullView.buffer, memory.buffer);
    assert.deepEqual([...fullView], [87, 71, 80, 84]);

    const refitExports = { ...exports, render_flagship_trace_scene_pack_ptr: () => 320 };
    const refitView = readFlagshipTraceSceneRefitView(refitExports, (n) => n, 2);
    assert.equal(refitView.buffer, memory.buffer);
    assert.deepEqual([...refitView], [87, 71, 82, 70]);
    const fallbackRefit = readFlagshipTraceSceneRefitView(
      { ...exports, render_flagship_trace_scene_refit: undefined },
      (n) => n,
      2,
    );
    assert.equal(fallbackRefit.buffer, memory.buffer);
    assert.equal(readFlagshipTraceSceneView(exports, (n) => n, 2).buffer, memory.buffer);
    assert.equal(lazyView.refitTraceSceneView().buffer, memory.buffer);

    // Showcase mode stays on render_flagship_new even when probes is lazy.
    const seedsView = new Flagship({ preset: "noon", mode: "seeds", seed: 101, probes: "lazy" });
    assert.equal(seedsView.handle, 1);
    assert.deepEqual(calls, [
      ["newBaked", FLAGSHIP_PRESETS.golden, FLAGSHIP_MODES.room, 101],
      ["bakeProbes", 2],
      ["bakeProbes", 2],
      ["new", FLAGSHIP_PRESETS.noon, FLAGSHIP_MODES.seeds, 101],
    ]);
  });

  // Exercises computeRenderPhotoNoise, readRenderPhotoNoiseTarget, and readRenderPhotoMaxSpp directly including fallbacks and invalid buffers.
  it("computes render photo noise and reads noise target and max spp constants", () => {
    const memory = new WebAssembly.Memory({ initial: 1 });
    let nextPtr = 512;
    const freed = [];
    const exports = {
      memory,
      render_mem_alloc: (bytes) => {
        const ptr = nextPtr;
        nextPtr += bytes;
        return ptr;
      },
      render_mem_free: (ptr, bytes) => freed.push([ptr, bytes]),
      render_photo_noise_estimate: (halfPtr, fullPtr, width, height) => {
        const len = width * height * 3;
        const half = new Float32Array(memory.buffer, halfPtr, len);
        const full = new Float32Array(memory.buffer, fullPtr, len);
        return Math.abs(full[0] - half[0]);
      },
      render_photo_noise_target: () => 0.02,
      render_photo_max_spp: () => 256,
    };

    const half = new Float32Array(2 * 2 * 3).fill(1.0);
    const full = new Float32Array(2 * 2 * 3).fill(1.02);
    const est = computeRenderPhotoNoise(exports, half, full, 2, 2);
    assert.ok(Math.abs(est - 0.02) < 1e-5);
    assert.equal(freed.length, 2);
    assert.equal(computeRenderPhotoNoise({}, half, full, 2, 2), -1);
    assert.equal(computeRenderPhotoNoise(exports, half, full, 0, 2), -1);
    assert.equal(readRenderPhotoNoiseTarget(exports), 0.02);
    assert.equal(readRenderPhotoNoiseTarget({}), 0.02);
    assert.equal(readRenderPhotoMaxSpp(exports), 256);
    assert.equal(readRenderPhotoMaxSpp({}), 256);
  });

  // Exercises readFlagshipTextureNeeds and setFlagshipTextureBudget directly including missing exports and 64-bit byte split.
  it("reads flagship texture needs and sets 64-bit texture budget", () => {
    const memory = new WebAssembly.Memory({ initial: 1 });
    new Uint32Array(memory.buffer, 256, 3).set([2048, 1024, 512]);
    let budgetArgs = null;
    const exports = {
      memory,
      render_flagship_texture_needs_len: () => 3,
      render_flagship_texture_needs_ptr: () => 256,
      render_flagship_set_texture_budget: (h, lo, hi, mult) => {
        budgetArgs = [h, lo, hi, mult];
        return 0;
      },
    };
    const check = (n) => n;
    assert.deepEqual([...readFlagshipTextureNeeds(exports, check, 7)], [2048, 1024, 512]);
    assert.deepEqual([...readFlagshipTextureNeeds({}, check, 7)], []);
    setFlagshipTextureBudget(exports, check, 7, 48 * 1024 * 1024, 4);
    assert.deepEqual(budgetArgs, [7, 48 * 1024 * 1024, 0, 4]);
    setFlagshipTextureBudget({}, check, 7, 16 * 1024 * 1024, 16);
  });

  // Forwards absolute tour camera pose coordinates through render_flagship_set_pose and tolerates missing export.
  it("forwards absolute pose via Flagship setPose to render_flagship_set_pose", () => {
    const log = (() => {
      const rows = [];
      return { record: (row) => rows.push(row), list: () => rows };
    })();
    const Flagship = flagshipClass(
      {
        render_flagship_new: () => 5,
        render_flagship_set_pose: (h, x, y, z, yaw, pitch) => {
          log.record([h, x, y, z, yaw, pitch]);
          return 0;
        },
      },
      (n) => {
        if (n < 0) throw new Error(`status ${n}`);
        return n;
      },
    );
    const view = new Flagship({ preset: "noon", mode: "room", seed: 101 });
    view.setPose(-1.35, 1.65, 1.55, -0.68, -0.14);
    assert.deepEqual(log.list(), [[5, -1.35, 1.65, 1.55, -0.68, -0.14]]);

    const LegacyFlagship = flagshipClass({ render_flagship_new: () => 6 }, (n) => n);
    const legacy = new LegacyFlagship();
    assert.doesNotThrow(() => legacy.setPose(0, 1.6, 0, 0, 0));
  });

  // Exercises readFlagshipAcousticLayout directly, copying f64 words out of WASM memory.
  it("reads flagship acoustic layout and returns empty when export is absent", () => {
    const memory = new WebAssembly.Memory({ initial: 1 });
    new Float64Array(memory.buffer, 512, 6).set([1, 1, 1, 2, 0, 2]);
    const exports = {
      memory,
      render_flagship_acoustic_layout_len: () => 6,
      render_flagship_acoustic_layout_ptr: () => 512,
    };
    const check = (n) => n;
    assert.deepEqual([...readFlagshipAcousticLayout(exports, check, 7)], [1, 1, 1, 2, 0, 2]);
    assert.deepEqual([...readFlagshipAcousticLayout({}, check, 7)], []);
  });

  // Exercises meshWears and setLivedIn across Flagship bridge methods and fallback exports.
  it("reads per-mesh wear streams and updates lived-in age and use", () => {
    const memory = new WebAssembly.Memory({ initial: 1 });
    new Uint8Array(memory.buffer, 512, 8).set([10, 20, 30, 40, 50, 60, 70, 80]);
    let livedInCall = null;
    const exports = {
      memory,
      render_flagship_new: () => 5,
      render_flagship_mesh_count: () => 1,
      render_flagship_mesh_wear_len: () => 8,
      render_flagship_mesh_wear_ptr: () => 512,
      render_flagship_set_lived_in: (h, age, use) => { livedInCall = [h, age, use]; },
    };
    const Flagship = flagshipClass(exports, (n) => n);
    const view = new Flagship();
    const wears = view.meshWears();
    assert.equal(wears.length, 1);
    assert.equal(wears[0].id, 0);
    assert.deepEqual([...wears[0].wear], [10, 20, 30, 40, 50, 60, 70, 80]);
    view.setLivedIn(85, 0.75);
    assert.deepEqual(livedInCall, [5, 85, 0.75]);
  });
});
