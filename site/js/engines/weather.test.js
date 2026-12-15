import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  ABI_VERSION,
  EXPORTS,
  decodeJarOutput,
  decodeNightOutput,
  decodeParcelOutput,
  weatherFromExports,
} from "./weather.js";

function makeFakeWeatherExports(payload, failMessage = null) {
  const mem = new ArrayBuffer(4096);
  const f64 = new Float64Array(mem, 64, payload.length);
  f64.set(payload);
  const errBytes = new TextEncoder().encode(failMessage || "");
  if (errBytes.length > 0) {
    new Uint8Array(mem, 0, errBytes.length).set(errBytes);
  }
  const okVal = failMessage ? 0 : 1;
  const rcVal = failMessage ? -1 : 0;
  const u32View = new Uint32Array(mem, 512, 8);
  u32View.set([10, 20, 30, 40, 0, 1, 2, 3]);
  const f32View = new Float32Array(mem, 640, 12);
  f32View.set([0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 1, 0]);
  const u8View = new Uint8Array(mem, 768, 64);
  u8View.fill(200);
  const exports = {
    memory: { buffer: mem },
    weather_abi_version: () => ABI_VERSION,
    weather_out_ptr: () => 64,
    weather_out_len: () => payload.length,
    weather_last_error_ptr: () => 0,
    weather_last_error_len: () => errBytes.length,
    weather_parcel_eval: () => okVal,
    weather_night_eval: () => okVal,
    weather_jar_eval: () => okVal,
    weather_clouds_scene_new: () => (failMessage ? 0 : 1),
    weather_clouds_scene_free: () => {},
    weather_clouds_set_parcel: () => rcVal,
    weather_clouds_set_night: () => rcVal,
    weather_clouds_tick: () => rcVal,
    weather_clouds_orbit: () => rcVal,
    weather_clouds_zoom: () => rcVal,
    weather_clouds_render_frame: () => (failMessage ? -1 : 4),
    weather_clouds_commands_ptr: () => 512,
    weather_clouds_mesh_count: () => (failMessage ? -1 : 1),
    weather_clouds_mesh_vertices_ptr: () => 640,
    weather_clouds_mesh_vertices_len: () => 12,
    weather_clouds_mesh_surface_ptr: () => 640,
    weather_clouds_mesh_surface_len: () => 12,
    weather_clouds_mesh_indices_ptr: () => 512,
    weather_clouds_mesh_indices_len: () => 3,
    weather_clouds_texture_count: () => (failMessage ? -1 : 1),
    weather_clouds_texture_width: () => 2,
    weather_clouds_texture_height: () => 2,
    weather_clouds_texture_srgb: () => (failMessage ? -1 : 1),
    weather_clouds_texture_pixels_ptr: () => 768,
    weather_clouds_texture_pixels_len: () => 16,
    weather_clouds_volume_size: () => 4,
    weather_clouds_volume_ptr: () => 768,
    weather_clouds_volume_len: () => 64,
    weather_fingerprint: () => 1n,
    weather_det_probe: () => 1n,
    weather_det_replay: () => 1n,
  };
  for (const name of EXPORTS) {
    assert.equal(typeof exports[name], "function");
  }
  return exports;
}

describe("decodeParcelOutput", () => {
  // Decodes parcel summary fields, nullable LFC/EL sentinels, and profile rows.
  test("decodes parcel summary and vertical profile", () => {
    const buf = new Float64Array([
      1248, 1250, 12.8, 1300, 3100, 180, 12, 18.9, 9.77, 5.1, 0.54, 14000, 2,
      0, 1013.25, 25, 25, 15, 0, 0,
      1250, 875, 12.8, 13.1, 12.5, -0.01, 1,
    ]);
    const out = decodeParcelOutput(buf);
    assert.equal(out.summary.lclM, 1248);
    assert.equal(out.summary.espyLclM, 1250);
    assert.equal(out.summary.lfcM, 1300);
    assert.equal(out.summary.equilibriumLevelM, 3100);
    assert.equal(out.profile.length, 2);
    assert.equal(out.profile[0].saturated, false);
    assert.equal(out.profile[1].saturated, true);
  });

  // Maps negative LFC and EL sentinels to null for stable atmospheres.
  test("maps negative LFC and EL sentinels to null", () => {
    const buf = new Float64Array([
      1250, 1250, 7.8, -1, -1, 0, 0, 0, 9.77, 5.5, 0.53, 12000, 0,
    ]);
    const out = decodeParcelOutput(buf);
    assert.equal(out.summary.lfcM, null);
    assert.equal(out.summary.equilibriumLevelM, null);
    assert.equal(out.profile.length, 0);
  });
});

describe("decodeNightOutput", () => {
  // Decodes nocturnal summary metrics, onset hours, and hourly series samples.
  test("decodes night summary and cooling time series", () => {
    const buf = new Float64Array([
      7.2, 10.5, 10.5, 1.0, 0.14, 0.0, 0.21, 160, 2.3, 7.5, 1,
      4.0, 9.8, 12.0, 11.4, 0.04, 0.0, 0.0, 20000,
    ]);
    const out = decodeNightOutput(buf);
    assert.equal(out.summary.dewMm, 0.14);
    assert.equal(out.summary.dewOnsetHour, 2.3);
    assert.equal(out.summary.fogOnsetHour, 7.5);
    assert.equal(out.series.length, 1);
    assert.equal(out.series[0].hour, 4.0);
  });

  // Maps negative dew and fog onset sentinels to null when neither occurs.
  test("maps negative onset hours to null", () => {
    const buf = new Float64Array([
      13.0, 14.0, 9.0, 0.72, 0.0, 0.0, 0.0, 20000, -1, -1, 0,
    ]);
    const out = decodeNightOutput(buf);
    assert.equal(out.summary.dewOnsetHour, null);
    assert.equal(out.summary.fogOnsetHour, null);
  });
});

describe("decodeJarOutput", () => {
  // Decodes closed-jar summary, misting boolean flag, and time series rows.
  test("decodes closed jar summary and time series", () => {
    const buf = new Float64Array([
      29.5, 33.6, 47.6, 16.0, 0.88, 23.8, 0.042, 0.095, 0.22, 0.18, 1, 1,
      15.0, 0.75, 25.2, 0.036, 0.03, 21.1,
    ]);
    const out = decodeJarOutput(buf);
    assert.equal(out.summary.lidMisting, true);
    assert.equal(out.summary.esWaterHpa, 47.6);
    assert.equal(out.series.length, 1);
    assert.equal(out.series[0].minutes, 15.0);
  });
});

describe("weatherFromExports", () => {
  // Executes evalParcel, evalNight and evalJar via the bridge wrapper and decodes output.
  test("wraps eval entry points and decodes flat float output", () => {
    const parcelPayload = [
      1250, 1250, 12.8, 1400, 2800, 90, 5, 13.4, 9.77, 5.2, 0.54, 14000, 0,
    ];
    const api = weatherFromExports(makeFakeWeatherExports(parcelPayload));
    const res = api.evalParcel({ surfaceTempC: 25, surfaceDewPointC: 15 });
    assert.equal(res.summary.lclM, 1250);
  });

  // Surfaces lastError text when a WASM evaluation entry point returns 0.
  test("throws bridge error message when wasm returns zero", () => {
    const api = weatherFromExports(makeFakeWeatherExports([], "invalid weather parameter"));
    assert.throws(() => api.evalParcel(), /invalid weather parameter/);
    assert.throws(() => api.evalNight(), /invalid weather parameter/);
    assert.throws(() => api.evalJar(), /invalid weather parameter/);
    assert.throws(() => api.createCloudScene(), /invalid weather parameter/);
  });

  // Exercises 3D cloud scene wrapper methods for meshes, textures, noise volume, and frame encoding.
  test("creates 3D cloud scene and reads meshes textures volume and command buffer", () => {
    const api = weatherFromExports(makeFakeWeatherExports([]));
    const scene = api.createCloudScene();
    assert.equal(scene.setParcel({ surfaceTempC: 32, surfaceDewPointC: 23 }), 0);
    assert.equal(scene.setNight({ airTempC: 10.1, dewPointC: 10.1, fogLwcGPerM3: 0.2 }), 0);
    assert.equal(scene.tick(0.016), 0);
    assert.equal(scene.orbit(0.1, 0.05), 0);
    assert.equal(scene.zoom(0.9), 0);

    const meshes = scene.meshes();
    assert.equal(meshes.length, 1);
    assert.equal(meshes[0].vertices.length, 12);
    assert.equal(meshes[0].indices.length, 3);

    const textures = scene.textures();
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, true);
    assert.equal(textures[0].pixels.length, 16);

    const vol = scene.cloudVolume();
    assert.equal(vol.size, 4);
    assert.equal(vol.data.length, 64);

    const cmds = scene.renderFrame(640, 360);
    assert.equal(cmds.length, 4);
    assert.equal(cmds[0], 10);
    scene.free();
  });
});
