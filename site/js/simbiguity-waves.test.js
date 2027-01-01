import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { Waves, WavesError, play, unsharedView } from "./simbiguity-waves.js";

/**
 * A stand-in for the WASM exports: 64 KB of memory with an error message at
 * byte 0 and four f32 audio samples at byte 1024, and every call recorded.
 */
function fakeBridge(overrides = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const message = new TextEncoder().encode("time step too large");
  new Uint8Array(memory.buffer).set(message, 0);
  new Float32Array(memory.buffer, 1024, 4).set([0.1, -0.2, 0.3, -0.4]);
  const calls = [];
  const log = (name, value) => (...args) => {
    calls.push([name, ...args]);
    return typeof value === "function" ? value(...args) : value;
  };
  const w = {
    memory,
    waves_last_error_ptr: () => 0,
    waves_last_error_len: () => message.length,
    waves_sample_rate: () => 4,
    waves_string_new: log("waves_string_new", 1),
    waves_pipe_new: log("waves_pipe_new", 2),
    waves_tank_double_slit: log("waves_tank_double_slit", 3),
    waves_tank_drum: log("waves_tank_drum", 4),
    waves_tank_closed_rect: log("waves_tank_closed_rect", 5),
    waves_excite: log("waves_excite", 0),
    waves_record: log("waves_record", (h, n) => n),
    waves_audio_ptr: () => 1024,
    waves_measured_partial: log("waves_measured_partial", 2666.63),
    waves_free: log("waves_free", 0),
    waves_tank_advance: log("waves_tank_advance", -2),
    waves_tank_predicted_spacing: () => 0.18,
    waves_tank_predicted_overtone_ratio: () => 1.59334,
    waves_tank_measured_overtone_ratio: () => 1.5931,
    waves_image_width: () => 0,
    waves_image_height: () => 0,
    ...overrides,
  };
  return { w, calls };
}

describe("Waves", () => {
  // A refused build (handle 0) becomes a WavesError carrying the engine's
  // own explanation, read out of WASM memory as UTF-8.
  it("turns a refused build into a WavesError with the engine's message", () => {
    const { w } = fakeBridge({ waves_tank_double_slit: () => 0 });
    const waves = new Waves(w);
    assert.throws(
      () => waves.doubleSlit({ separation: 0.2, wavelength: 0.04, courant: 1 }),
      (err) => err instanceof WavesError && err.message === "time step too large",
    );
  });

  // A pipe's open/closed choice crosses the bridge as 1 for closed, 0 for open.
  it("passes a closed pipe as 1 and an open one as 0", () => {
    const { w, calls } = fakeBridge();
    const waves = new Waves(w);
    waves.pipe({ length: 0.6, radius: 0.02, closed: true });
    waves.pipe({ length: 0.6, radius: 0.02, closed: false, damping: 2 });
    assert.deepEqual(calls.filter((c) => c[0] === "waves_pipe_new"), [
      ["waves_pipe_new", 0.6, 0.02, 1, 0],
      ["waves_pipe_new", 0.6, 0.02, 0, 2],
    ]);
  });

  // A negative status from any call is an error, not a number to display.
  it("throws on a negative status", () => {
    const { w } = fakeBridge();
    const tank = new Waves(w).doubleSlit({ separation: 0.2, wavelength: 0.04, courant: 0.6 });
    assert.equal(tank.predictedSpacing(), 0.18);
    assert.throws(() => tank.advance(10), WavesError);
  });

  // Recording one second at the fake 4 Hz rate asks for 4 samples and
  // returns a copy, so later WASM writes cannot change audio already queued.
  it("records the right number of samples and copies them out", () => {
    const { w, calls } = fakeBridge();
    const s = new Waves(w).string({ length: 0.65, waveSpeed: 143 });
    const samples = s.record(1);
    assert.deepEqual(calls.at(-1), ["waves_record", 1, 4]);
    assert.deepEqual([...samples].map((x) => Math.round(x * 10) / 10), [0.1, -0.2, 0.3, -0.4]);
    new Float32Array(w.memory.buffer, 1024, 4).fill(0);
    assert.notEqual(samples[0], 0);
  });

  // Nothing is drawn before the bridge has rendered a picture.
  it("skips blitting an image that has no size yet", () => {
    const { w } = fakeBridge();
    const canvas = { width: 7, height: 7, getContext: () => assert.fail("should not draw") };
    new Waves(w).blit(1, canvas);
    assert.equal(canvas.width, 7);
  });

  // Circular drum and closed rectangular tanks forward parameters and expose overtone ratios.
  it("builds circular drum and closed rect tanks and reads overtone ratios", () => {
    const { w, calls } = fakeBridge();
    const waves = new Waves(w);
    const drum = waves.drum({ radius: 0.45, strikeOffset: 0.48, courant: 0.5 });
    const rect = waves.closedRect({ width: 1.0, height: 0.8, courant: 0.5 });
    assert.deepEqual(calls.filter((c) => c[0] === "waves_tank_drum"), [["waves_tank_drum", 0.45, 0.48, 0.5]]);
    assert.deepEqual(calls.filter((c) => c[0] === "waves_tank_closed_rect"), [["waves_tank_closed_rect", 1.0, 0.8, 0.5]]);
    assert.equal(drum.predictedOvertoneRatio(), 1.59334);
    assert.equal(drum.measuredOvertoneRatio(), 1.5931);
    assert.equal(rect.predictedOvertoneRatio(), 1.59334);
  });

  // Stiff piano strings forward stiffness to waves_string_new and expose measuredPartial.
  it("forwards string stiffness and reads measured partials", () => {
    const { w, calls } = fakeBridge();
    const piano = new Waves(w).string({
      length: 0.62,
      waveSpeed: 324.4212,
      damping: 1.2,
      stiffness: 1.261886,
    });
    assert.deepEqual(calls.filter((c) => c[0] === "waves_string_new"), [
      ["waves_string_new", 0.62, 324.4212, 1.2, 1.261886],
    ]);
    assert.equal(piano.measuredPartial(10), 2666.63);
    assert.deepEqual(calls.at(-1), ["waves_measured_partial", 1, 10]);
  });
});

describe("play", () => {
  // The samples go into a one-channel buffer at the recording's rate,
  // wired to the speakers and started.
  it("queues the samples in a mono buffer and starts it", () => {
    const log = [];
    const context = {
      destination: "speakers",
      createBuffer: (channels, length, rate) => {
        log.push(["buffer", channels, length, rate]);
        return { copyToChannel: (s, ch) => log.push(["copy", s.length, ch]) };
      },
      createBufferSource: () => ({
        connect: (d) => log.push(["connect", d]),
        start: () => log.push(["start"]),
      }),
    };
    play(context, new Float32Array(3), 44100);
    assert.deepEqual(log, [["buffer", 1, 3, 44100], ["copy", 3, 0], ["connect", "speakers"], ["start"]]);
  });
});

describe("Ocean", () => {
  // Wraps waves_ocean_* exports, uploads meshes and textures, encodes commands, and exposes readouts.
  it("wraps ocean exports and uploads meshes, textures and encoded commands", () => {
    const memory = new WebAssembly.Memory({ initial: 4 });
    new Float32Array(memory.buffer, 2048, 6).set([0, 0, 0, 0, 1, 0]);
    new Uint32Array(memory.buffer, 2100, 3).set([0, 1, 2]);
    new Uint32Array(memory.buffer, 2200, 2).set([0x53424443, 1]);
    const calls = [];
    const w = {
      memory,
      waves_last_error_ptr: () => 0,
      waves_last_error_len: () => 0,
      waves_ocean_new: (...a) => { calls.push(["new", ...a]); return 7; },
      waves_ocean_set_params: (...a) => { calls.push(["params", ...a]); return 0; },
      waves_ocean_set_weather_wind: (...a) => { calls.push(["weather", ...a]); return 0; },
      waves_ocean_set_camera: (...a) => { calls.push(["camera", ...a]); return 0; },
      waves_ocean_step: (...a) => { calls.push(["step", ...a]); return 0; },
      waves_ocean_mesh_count: () => 1,
      waves_ocean_mesh_vertices_ptr: () => 2048,
      waves_ocean_mesh_vertices_len: () => 6,
      waves_ocean_mesh_indices_ptr: () => 2100,
      waves_ocean_mesh_indices_len: () => 3,
      waves_ocean_atlas_width: () => 6,
      waves_ocean_atlas_height: () => 4,
      waves_ocean_atlas_ptr: () => 4096,
      waves_ocean_atlas_tex_id: () => 0,
      waves_ocean_detail_size: () => 2,
      waves_ocean_normal_map_ptr: () => 4200,
      waves_ocean_normal_tex_id: () => 1,
      waves_ocean_roughness_map_ptr: () => 4300,
      waves_ocean_roughness_tex_id: () => 2,
      waves_ocean_encode: () => 2,
      waves_ocean_cmd_ptr: () => 2200,
      waves_ocean_height_at: () => 0.42,
      waves_ocean_velocity_y_at: () => -0.15,
      waves_ocean_significant_height: () => 2.14,
      waves_ocean_dominant_wavelength: () => 99.9,
      waves_ocean_phase_speed: () => 12.4,
      waves_ocean_buoy_height: () => 0.35,
      waves_ocean_buoy_tilt_deg: () => 6.2,
      waves_ocean_foam_coverage: () => 0.08,
      waves_ocean_wind_speed: () => 9.0,
      waves_ocean_free: (h) => { calls.push(["free", h]); return 0; },
    };
    const ocean = new Waves(w).ocean({ windSpeed: 9, depth: 80, fetch: 250000, hour: 18.85, seed: 42 });
    ocean.setParams({ windSpeed: 12, depth: 40, fetch: 100000, hour: 12 });
    ocean.setWeatherWind(true);
    ocean.setCamera({ yaw: 0.5, pitch: 0.2, distance: 15, targetY: 1 });
    ocean.step(0.25);

    const uploadedMeshes = [];
    const uploadedTex = [];
    const exec = {
      hasMesh: () => false,
      uploadMesh: (id, v, idx) => uploadedMeshes.push([id, v.length, idx.length]),
      uploadTexture: (id, tw, th, px) => uploadedTex.push([id, tw, th, px.length]),
    };
    ocean.uploadMeshes(exec);
    ocean.uploadTextures(exec);
    const words = ocean.encode(320, 200);
    assert.deepEqual(uploadedMeshes, [[0, 6, 3]]);
    assert.deepEqual(uploadedTex, [[0, 6, 4, 96], [1, 2, 2, 16], [2, 2, 2, 16]]);
    assert.deepEqual(Array.from(words), [0x53424443, 1]);
    assert.equal(ocean.heightAt(0, 0), 0.42);
    assert.equal(ocean.velocityYAt(0, 0), -0.15);
    assert.equal(ocean.significantHeight(), 2.14);
    assert.equal(ocean.dominantWavelength(), 99.9);
    assert.equal(ocean.phaseSpeed(), 12.4);
    assert.equal(ocean.buoyHeight(), 0.35);
    assert.equal(ocean.buoyTiltDeg(), 6.2);
    assert.equal(ocean.foamCoverage(), 0.08);
    assert.equal(ocean.windSpeed(), 9.0);
    ocean.free();
    assert.deepEqual(calls.at(-1), ["free", 7]);
  });

  // Uploads RGBA16F half-float ocean atlases, caches static cellular foam upload per executor, and forwards setShore.
  it("uploads half-float ocean atlas caches cellular foam texture and sets shore", () => {
    const makeMockOceanExports = () => {
      const memory = new WebAssembly.Memory({ initial: 4 });
      const calls = [];
      const uploads = [];
      const w = {
        memory,
        waves_last_error_ptr: () => 0,
        waves_last_error_len: () => 0,
        waves_ocean_new: () => 9,
        waves_ocean_set_shore: (...a) => { calls.push(["shore", ...a]); return 0; },
        waves_ocean_atlas_width: () => 8,
        waves_ocean_atlas_height: () => 4,
        waves_ocean_is_float_atlas: () => 1,
        waves_ocean_atlas_f16_ptr: () => 1024,
        waves_ocean_atlas_ptr: () => 1024,
        waves_ocean_atlas_tex_id: () => 0,
        waves_ocean_detail_size: () => 2,
        waves_ocean_normal_map_ptr: () => 2048,
        waves_ocean_normal_tex_id: () => 1,
        waves_ocean_roughness_map_ptr: () => 2100,
        waves_ocean_roughness_tex_id: () => 2,
        waves_ocean_foam_tex_id: () => 3,
        waves_ocean_foam_tex_ptr: () => 2200,
        waves_ocean_foam_tex_size: () => 4,
        waves_ocean_free: () => 0,
      };
      const exec = {
        uploadHalfFloatTexture: (id, tw, th, px) => uploads.push(["f16", id, tw, th, px.length]),
        uploadTexture: (id, tw, th, px) => uploads.push(["u8", id, tw, th, px.length]),
      };
      return { w, calls, uploads, exec };
    };
    const mock = makeMockOceanExports();
    const ocean = new Waves(mock.w).ocean();
    ocean.setShore(0.068, -9.5);
    assert.deepEqual(mock.calls, [["shore", 9, 0.068, -9.5]]);
    assert.deepEqual(ocean.textureIds(), { atlasTexId: 0, normalTexId: 1, mrTexId: 2, foamTexId: 3 });

    ocean.uploadTextures(mock.exec);
    ocean.uploadTextures(mock.exec);
    assert.equal(mock.uploads.filter((u) => u[0] === "f16" && u[1] === 0 && u[4] === 128).length, 2);
    // Static cellular foam texture (id 3) is uploaded only once per executor.
    assert.equal(mock.uploads.filter((u) => u[0] === "u8" && u[1] === 3 && u[4] === 64).length, 1);
    ocean.free();
  });

  // Exercises Waves thread-pool controls, Ocean fingerprint fallback, and SharedArrayBuffer-safe unsharedView copies.
  it("exposes setThreads threads fingerprint and copies SharedArrayBuffer views", () => {
    const { w } = fakeBridge({
      waves_set_threads: (n) => Math.min(4, Math.max(1, n)),
      waves_threads: () => 4,
      waves_ocean_new: () => 5,
      waves_ocean_fingerprint: (h) => (h === 5 ? 0x2778fe3e36e8b82dn : 0n),
      waves_ocean_free: () => 0,
    });
    const waves = new Waves(w);
    assert.equal(waves.setThreads(8), 4);
    assert.equal(waves.threads(), 4);
    const ocean = waves.ocean();
    assert.equal(ocean.fingerprint(), 0x2778fe3e36e8b82dn);
    ocean.free();

    // Missing optional exports fall back cleanly to 1 thread and 0n fingerprint.
    const minimal = new Waves(fakeBridge({ waves_ocean_new: () => 6, waves_ocean_free: () => 0 }).w);
    assert.equal(minimal.setThreads(4), 1);
    assert.equal(minimal.threads(), 1);
    assert.equal(minimal.ocean().fingerprint(), 0n);

    // ArrayBuffer stays a zero-copy view; SharedArrayBuffer is copied out to an unshared ArrayBuffer.
    const ab = new ArrayBuffer(16);
    new Uint16Array(ab).set([1, 2, 3, 4]);
    const direct = unsharedView(Uint16Array, ab, 0, 4);
    assert.equal(direct.buffer, ab);
    assert.deepEqual(Array.from(direct), [1, 2, 3, 4]);

    const sab = new SharedArrayBuffer(16);
    new Uint16Array(sab).set([5, 6, 7, 8]);
    const copied = unsharedView(Uint16Array, sab, 0, 4);
    assert.equal(copied.buffer instanceof ArrayBuffer, true);
    assert.notEqual(copied.buffer, sab);
    assert.deepEqual(Array.from(copied), [5, 6, 7, 8]);
  });
});
