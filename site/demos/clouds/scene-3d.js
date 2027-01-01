// scene-3d.js — manages the WebGL2 3D volumetric cloud & atmospheric valley
// fog viewport driven by simbiguity-weather-wasm and WebGL2Executor.

import { canvasSize } from "../circuit-3d/pointer.js";

const DEG_TO_RAD = Math.PI / 180;

/**
 * Uploads static valley mesh, procedural albedo texture, and 3D Perlin-Worley
 * volumetric cloud noise field from `cloudScene` into `exec`.
 */
export function uploadCloudSceneAssets(cloudScene, exec) {
  let textureCount = 0;
  for (const t of cloudScene.textures()) {
    exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    textureCount += 1;
  }
  let meshCount = 0;
  for (const m of cloudScene.meshes()) {
    exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    meshCount += 1;
  }
  const vol = cloudScene.cloudVolume();
  let hasVolume = false;
  if (vol) {
    exec.uploadVolume(0, vol.size, vol.size, vol.size, vol.data, true);
    hasVolume = true;
  }
  return { textureCount, meshCount, hasVolume };
}

/**
 * Computes the effective inversion cap altitude sent to the 3D cloud scene
 * from parcel panel state.
 */
export function resolveParcelCapAltitude(state) {
  return state.capStrengthC > 0.05 ? Math.max(1800, state.capAltitudeM || 2600) : 0;
}

/**
 * Synchronizes the 3D atmospheric scene with the active UI panel (`parcel` or
 * `night`) and sampled thermodynamics state.
 */
export function syncCloudSceneState(cloudScene, state, nightSample = null) {
  if (!cloudScene) return;
  if (state.panel === "night") {
    const airTempC = nightSample ? nightSample.airTempC : state.initialAirC;
    const surfaceTempC = nightSample ? nightSample.surfaceTempC : state.initialSurfaceC;
    const dewPointC = nightSample ? nightSample.dewPointC : state.nightDewPointC;
    const fogLwcGPerM3 = nightSample ? nightSample.fogLwcGPerM3 : 0.0;
    cloudScene.setNight({
      airTempC,
      surfaceTempC,
      dewPointC,
      fogLwcGPerM3,
      cloudCover: state.cloudCover,
      inspectHour: state.inspectHour,
    });
  } else {
    cloudScene.setParcel({
      surfaceTempC: state.surfaceTempC,
      surfaceDewPointC: state.surfaceDewPointC,
      envLapseKPerKm: state.envLapseKPerKm,
      capAltitudeM: resolveParcelCapAltitude(state),
      capStrengthC: state.capStrengthC,
      tropopauseM: state.tropopauseM,
    });
  }
}

/**
 * Creates a 3D volumetric cloud viewport controller wrapping `cloudScene` and
 * `exec`, exposing orbit/zoom, state sync, animation ticking, and drawing.
 */
export function createCloudSceneController({ canvas, cloudScene, exec, timer = null }) {
  timer?.mark("clouds:upload-start");
  uploadCloudSceneAssets(cloudScene, exec);
  timer?.mark("clouds:upload-end");
  timer?.measure("clouds:uploadCloudSceneAssets", "clouds:upload-start", "clouds:upload-end");

  function draw() {
    if (!canvas || canvas.clientWidth <= 0 || canvas.clientHeight <= 0) return false;
    const dpr = typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1;
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    const commands = cloudScene.renderFrame(w, h);
    exec.execute(commands);
    return true;
  }

  return {
    draw,
    sync(state, nightSample = null) {
      syncCloudSceneState(cloudScene, state, nightSample);
      draw();
    },
    tick(dtS) {
      cloudScene.tick(dtS);
      draw();
    },
    orbit(dYawDeg, dPitchDeg) {
      cloudScene.orbit(dYawDeg * DEG_TO_RAD, dPitchDeg * DEG_TO_RAD);
    },
    zoom(factor) {
      cloudScene.zoom(factor);
    },
    free() {
      cloudScene.free();
    },
  };
}
