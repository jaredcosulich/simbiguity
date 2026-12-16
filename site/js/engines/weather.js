import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./weather.exports.js";

export { EXPORTS };

export const ENGINE = "weather";
export const EXPORT_PREFIX = "weather_";
export const ABI_VERSION = 1;

export function decodeParcelOutput(buf) {
  const count = buf[12] | 0;
  const summary = {
    lclM: buf[0],
    espyLclM: buf[1],
    lclTempC: buf[2],
    lfcM: buf[3] >= 0 ? buf[3] : null,
    equilibriumLevelM: buf[4] >= 0 ? buf[4] : null,
    capeJPerKg: buf[5],
    cinJPerKg: buf[6],
    maxUpdraftMS: buf[7],
    dryLapseKPerKm: buf[8],
    moistLapseAtLclKPerKm: buf[9],
    surfaceRh: buf[10],
    topM: buf[11],
  };
  const profile = [];
  let offset = 13;
  for (let i = 0; i < count; i++) {
    profile.push({
      altitudeM: buf[offset],
      pressureHpa: buf[offset + 1],
      parcelTempC: buf[offset + 2],
      envTempC: buf[offset + 3],
      envDewPointC: buf[offset + 4],
      buoyancyMS2: buf[offset + 5],
      saturated: buf[offset + 6] > 0.5,
    });
    offset += 7;
  }
  return { summary, profile };
}

export function decodeNightOutput(buf) {
  const count = buf[10] | 0;
  const summary = {
    surfaceTempC: buf[0],
    airTempC: buf[1],
    dewPointC: buf[2],
    relativeHumidity: buf[3],
    dewMm: buf[4],
    frostMm: buf[5],
    fogLwcGPerM3: buf[6],
    visibilityM: buf[7],
    dewOnsetHour: buf[8] >= 0 ? buf[8] : null,
    fogOnsetHour: buf[9] >= 0 ? buf[9] : null,
  };
  const series = [];
  let offset = 11;
  for (let i = 0; i < count; i++) {
    series.push({
      hour: buf[offset],
      surfaceTempC: buf[offset + 1],
      airTempC: buf[offset + 2],
      dewPointC: buf[offset + 3],
      dewMm: buf[offset + 4],
      frostMm: buf[offset + 5],
      fogLwcGPerM3: buf[offset + 6],
      visibilityM: buf[offset + 7],
    });
    offset += 8;
  }
  return { summary, series };
}

export function decodeJarOutput(buf) {
  const count = buf[11] | 0;
  const summary = {
    vapourPressureHpa: buf[0],
    saturationPressureHpa: buf[1],
    esWaterHpa: buf[2],
    esLidHpa: buf[3],
    relativeHumidity: buf[4],
    dewPointC: buf[5],
    vapourMassG: buf[6],
    lidCondensateG: buf[7],
    evaporationRateGPerH: buf[8],
    condensationRateGPerH: buf[9],
    lidMisting: buf[10] > 0.5,
  };
  const series = [];
  let offset = 12;
  for (let i = 0; i < count; i++) {
    series.push({
      minutes: buf[offset],
      relativeHumidity: buf[offset + 1],
      vapourPressureHpa: buf[offset + 2],
      vapourMassG: buf[offset + 3],
      lidCondensateG: buf[offset + 4],
      dewPointC: buf[offset + 5],
    });
    offset += 6;
  }
  return { summary, series };
}

function wrapCloudScene(bridge) {
  const wasm = bridge.exports;
  const handle = wasm.weather_clouds_scene_new();
  if (handle === 0) throw new Error(bridge.lastError());

  const check = (code) => {
    if (code < 0) throw new Error(bridge.lastError());
    return code;
  };

  return {
    handle,
    setParcel({
      surfaceTempC = 25.0,
      surfaceDewPointC = 15.0,
      envLapseKPerKm = 6.8,
      capAltitudeM = 2600.0,
      capStrengthC = 3.5,
      tropopauseM = 11500.0,
    } = {}) {
      return check(
        wasm.weather_clouds_set_parcel(
          handle,
          surfaceTempC,
          surfaceDewPointC,
          envLapseKPerKm,
          capAltitudeM,
          capStrengthC,
          tropopauseM,
        ),
      );
    },

    setNight({
      airTempC = 10.1,
      surfaceTempC = 7.2,
      dewPointC = 10.1,
      fogLwcGPerM3 = 0.22,
      cloudCover = 0.0,
      inspectHour = 10.0,
    } = {}) {
      return check(
        wasm.weather_clouds_set_night(
          handle,
          airTempC,
          surfaceTempC,
          dewPointC,
          fogLwcGPerM3,
          cloudCover,
          inspectHour,
        ),
      );
    },

    tick(dtS) {
      return check(wasm.weather_clouds_tick(handle, dtS));
    },

    orbit(dYaw, dPitch) {
      return check(wasm.weather_clouds_orbit(handle, dYaw, dPitch));
    },

    zoom(factor) {
      return check(wasm.weather_clouds_zoom(handle, factor));
    },

    meshes() {
      const count = check(wasm.weather_clouds_mesh_count(handle));
      const out = [];
      for (let id = 0; id < count; id++) {
        const surfLen = wasm.weather_clouds_mesh_surface_len(handle, id);
        out.push({
          id,
          vertices: new Float32Array(
            wasm.memory.buffer,
            wasm.weather_clouds_mesh_vertices_ptr(handle, id),
            wasm.weather_clouds_mesh_vertices_len(handle, id),
          ).slice(),
          indices: new Uint32Array(
            wasm.memory.buffer,
            wasm.weather_clouds_mesh_indices_ptr(handle, id),
            wasm.weather_clouds_mesh_indices_len(handle, id),
          ).slice(),
          surface:
            surfLen > 0
              ? new Float32Array(
                  wasm.memory.buffer,
                  wasm.weather_clouds_mesh_surface_ptr(handle, id),
                  surfLen,
                ).slice()
              : null,
        });
      }
      return out;
    },

    textures() {
      const count = check(wasm.weather_clouds_texture_count(handle));
      const out = [];
      for (let id = 0; id < count; id++) {
        const srgb = check(wasm.weather_clouds_texture_srgb(handle, id)) === 1;
        out.push({
          id,
          width: wasm.weather_clouds_texture_width(handle, id),
          height: wasm.weather_clouds_texture_height(handle, id),
          srgb,
          pixels: new Uint8Array(
            wasm.memory.buffer,
            wasm.weather_clouds_texture_pixels_ptr(handle, id),
            wasm.weather_clouds_texture_pixels_len(handle, id),
          ).slice(),
        });
      }
      return out;
    },

    cloudVolume() {
      const size = wasm.weather_clouds_volume_size(handle);
      const len = wasm.weather_clouds_volume_len(handle);
      if (size === 0 || len === 0) return null;
      return {
        size,
        data: new Uint8Array(
          wasm.memory.buffer,
          wasm.weather_clouds_volume_ptr(handle),
          len,
        ).slice(),
      };
    },

    renderFrame(width, height) {
      const words = check(wasm.weather_clouds_render_frame(handle, width, height));
      return new Uint32Array(
        wasm.memory.buffer,
        wasm.weather_clouds_commands_ptr(handle),
        words,
      ).slice();
    },

    free() {
      wasm.weather_clouds_scene_free(handle);
    },
  };
}

function wrapBridge(bridge) {
  const wasm = bridge.exports;
  const readFloatOutput = () => bridge.f64(wasm.weather_out_ptr(), wasm.weather_out_len()).slice();

  return {
    bridge,
    createCloudScene() {
      return wrapCloudScene(bridge);
    },
    evalParcel({
      surfaceTempC = 25.0,
      surfaceDewPointC = 15.0,
      envLapseKPerKm = 6.8,
      capAltitudeM = 2600.0,
      capStrengthC = 3.5,
      tropopauseM = 11500.0,
    } = {}) {
      const ok = wasm.weather_parcel_eval(
        surfaceTempC,
        surfaceDewPointC,
        envLapseKPerKm,
        capAltitudeM,
        capStrengthC,
        tropopauseM,
      );
      if (ok === 0) throw new Error(bridge.lastError());
      return decodeParcelOutput(readFloatOutput());
    },

    evalNight({
      initialSurfaceC = 14.0,
      initialAirC = 15.0,
      dewPointC = 11.5,
      netLongwave = 72.0,
      cloudCover = 0.0,
      windSpeed = 0.5,
      hours = 10.0,
      seed = 42,
    } = {}) {
      const ok = wasm.weather_night_eval(
        initialSurfaceC,
        initialAirC,
        dewPointC,
        netLongwave,
        cloudCover,
        windSpeed,
        hours,
        seed,
      );
      if (ok === 0) throw new Error(bridge.lastError());
      return decodeNightOutput(readFloatOutput());
    },

    evalJar({
      waterTempC = 32.0,
      airTempC = 26.0,
      lidTempC = 14.0,
      initialRh = 0.35,
      minutes = 45.0,
      seed = 42,
    } = {}) {
      const ok = wasm.weather_jar_eval(waterTempC, airTempC, lidTempC, initialRh, minutes, seed);
      if (ok === 0) throw new Error(bridge.lastError());
      return decodeJarOutput(readFloatOutput());
    },
  };
}

export function weatherFromExports(exports) {
  const bridge = bridgeFromExports(exports, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}

export async function loadWeather(
  url = new URL("../../pkg/simbiguity_weather_wasm.wasm", import.meta.url),
) {
  const bridge = await loadBridge(url, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}
