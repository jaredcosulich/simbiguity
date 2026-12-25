// flagship-bridge.js — JavaScript wrapper for the flagship period room scene in
// crates/simbiguity-render-wasm/src/flagship.rs (render_flagship_*).

import {
  bakeFlagshipProbes,
  computeRenderPhotoNoise,
  createFlagshipHandle,
  loadFlagshipBake,
  loadFlagshipScannedModel,
  readFlagshipAcousticLayout,
  readFlagshipCausticMapCpu,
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

/** Scanned CC0 household model kind codes accepted by `render_flagship_load_model`. */
export const FLAGSHIP_SCANNED_MODELS = Object.freeze({
  ceramic_vase: 0,
  brass_vase: 1,
  alarm_clock: 2,
  brass_lantern: 3,
  scanned_chair: 4,
});

/** `f64`s in the base readouts buffer (minimum accepted by `flagshipReadoutsFromArray`). */
export const FLAGSHIP_READOUT_COUNT = 13;

/** Full `f64` readout count including quality-ladder telemetry (FLAGSHIP_READOUT_COUNT in flagship.rs). */
export const FLAGSHIP_QUALITY_READOUT_COUNT = 18;

/** Ordered quality-ladder rung slugs matching `QualityRung::code` in flagship/governor.rs. */
export const FLAGSHIP_QUALITY_RUNGS = Object.freeze([
  "full",
  "gi-scale",
  "gi-samples",
  "render-scale",
  "shadows",
  "probe-gi",
]);

export const FLAGSHIP_PRESETS = Object.freeze({
  noon: 0,
  golden: 1,
  lamplight: 2,
  moonlight: 3,
});

export const FLAGSHIP_TIERS = Object.freeze({
  phone: 0,
  laptop: 1,
  desktop: 2,
});

export const FLAGSHIP_MODES = Object.freeze({
  room: 0,
  seeds: 1,
  open: 2,
  studio: 3,
  reflections: 4,
});

const PRESET_NAMES = ["noon", "golden", "lamplight", "moonlight"];
const MODE_NAMES = ["room", "seeds", "open", "studio", "reflections"];

/** Names the slots of `render_flagship_readouts`. Pure. */
export function flagshipReadoutsFromArray(r) {
  if (r.length < FLAGSHIP_READOUT_COUNT) {
    throw new RangeError(
      `flagship readouts need ${FLAGSHIP_READOUT_COUNT} numbers, got ${r.length}`,
    );
  }
  const base = {
    eye: { x: r[0], y: r[1], z: r[2] },
    yawDeg: r[3],
    pitchDeg: r[4],
    ev100: r[5],
    renderScale: r[6],
    propCount: Math.round(r[7]),
    triangleCount: Math.round(r[8]),
    preset: PRESET_NAMES[Math.round(r[9])] ?? "noon",
    mode: MODE_NAMES[Math.round(r[10])] ?? "room",
    seed: Math.round(r[11]),
    adaptationLuminance: r[12],
  };
  if (r.length >= FLAGSHIP_QUALITY_READOUT_COUNT) {
    const rungCode = Math.max(0, Math.min(FLAGSHIP_QUALITY_RUNGS.length - 1, Math.round(r[13])));
    base.qualityRungCode = rungCode;
    base.qualityRung = FLAGSHIP_QUALITY_RUNGS[rungCode] ?? "full";
    base.giScale = r[14];
    base.giSamples = r[15];
    base.shadowResolution = Math.round(r[16]);
    base.useProbeGi = r[17] >= 0.5;
  }
  if (r.length >= 19) {
    base.curtainSpeed = r[18];
  }
  return base;
}

function buildFlagshipTraceAndPhotoMethods(w, check) {
  return {
    /** Lazily bakes live irradiance and reflection probes if deferred at construction; no-op when already present. */
    bakeProbes() {
      bakeFlagshipProbes(w, check, this.handle);
    },
    /** Packs the active room's `TraceScene` into a deterministic `WGPT` `Uint8Array`. */
    packTraceScene() {
      return readFlagshipTraceScene(w, check, this.handle);
    },
    /** Returns a zero-copy linear-memory view of the packed `WGPT` `TraceScene` (consume before next WASM call). */
    packTraceSceneView() {
      return readFlagshipTraceSceneView(w, check, this.handle);
    },
    /** Refits the active room's GPU BVH/lights in-place into a compact `WGRF` packet. */
    refitTraceScene() {
      return readFlagshipTraceSceneRefit(w, check, this.handle);
    },
    /** Returns a zero-copy linear-memory view of a `WGRF` refit packet (consume before next WASM call). */
    refitTraceSceneView() {
      return readFlagshipTraceSceneRefitView(w, check, this.handle);
    },
    /** Packs the 28-float camera & environment block for WebGPU Photo Mode. */
    traceCamera(width, height) {
      return readFlagshipTraceCamera(w, check, this.handle, width, height);
    },
    /** Starts CPU progressive `PhotoRenderer` fallback at `width × height`. */
    photoBegin(width, height) {
      check(w.render_flagship_photo_begin(this.handle, width, height));
    },
    /** Steps CPU progressive `PhotoRenderer` fallback within `budgetMs` ms. */
    photoStep(budgetMs) {
      return check(w.render_flagship_photo_step(this.handle, budgetMs));
    },
    /** Fractional samples-per-pixel accumulated by CPU fallback photo mode. */
    photoProgress() {
      return w.render_flagship_photo_progress(this.handle);
    },
    /** Current RGBA8 CPU fallback photo buffer as a fresh `Uint8ClampedArray`. */
    photoPixels() {
      return readFlagshipPhotoPixels(w, check, this.handle);
    },
    /** Evaluates one frame of Rust's stillness gate (`0` moving, `1` settling, `2` ready). */
    photoStill() {
      if (typeof w.render_flagship_photo_still !== "function") return 0;
      return check(w.render_flagship_photo_still(this.handle));
    },
    /** Computes Rust's sample-doubling relative luminance RMS noise estimate. */
    photoNoise(halfF32, fullF32, width, height) {
      return computeRenderPhotoNoise(w, halfF32, fullF32, width, height);
    },
    /** Target relative luminance RMS noise constant from Rust. */
    photoNoiseTarget() {
      return readRenderPhotoNoiseTarget(w);
    },
    /** Maximum automatic photo-mode sample count constant from Rust. */
    photoMaxSpp() {
      return readRenderPhotoMaxSpp(w);
    },
    /** Encoded `AcousticLayout` `Float64Array` describing the flagship room's acoustics. */
    acousticLayout() {
      return readFlagshipAcousticLayout(w, check, this.handle);
    },
    /** Traces the CPU caustic ratio map (`{ width, height, floats }`) for WebGL2 fallback. */
    causticMapCpu(resolution = 256) {
      return readFlagshipCausticMapCpu(w, check, this.handle, resolution);
    },
    free() {
      check(w.render_flagship_free(this.handle));
    },
  };
}

function buildFlagshipControlMethods(w, check) {
  return {
    /** Per-mesh RGBA8 lived-in wear streams for fast slider restyling. */
    meshWears() {
      return readFlagshipMeshWears(w, check, this.handle);
    },
    /** Updates room lived-in Age (0..100 years) and Use (0..1) without rebuilding meshes. */
    setLivedIn(ageYears, useLevel) {
      if (typeof w.render_flagship_set_lived_in === "function") {
        w.render_flagship_set_lived_in(this.handle, Number(ageYears), Number(useLevel));
      }
    },
    setPreset(preset) {
      check(w.render_flagship_set_preset(this.handle, FLAGSHIP_PRESETS[preset] ?? 0));
    },
    setMode(mode) {
      check(w.render_flagship_set_mode(this.handle, FLAGSHIP_MODES[mode] ?? 0));
    },
    setSeed(seed) {
      check(w.render_flagship_set_seed(this.handle, Math.max(1, Math.round(seed) | 0)));
    },
    look(dYawRad, dPitchRad) {
      check(w.render_flagship_look(this.handle, dYawRad, dPitchRad));
    },
    setPose(x, y, z, yawRad, pitchRad) {
      if (typeof w.render_flagship_set_pose === "function") {
        check(w.render_flagship_set_pose(this.handle, x, y, z, yawRad, pitchRad));
      }
    },
    step(forward, strafe, dt) {
      check(w.render_flagship_step(this.handle, forward, strafe, dt));
    },
    stepExposure(dt) {
      if (w.render_flagship_step_exposure) {
        check(w.render_flagship_step_exposure(this.handle, dt));
      }
    },
    reportFrameMs(ms) {
      check(w.render_flagship_report_frame_ms(this.handle, ms));
    },
    setRenderScale(scale) {
      if (typeof w.render_flagship_set_render_scale === "function") {
        check(w.render_flagship_set_render_scale(this.handle, scale));
      }
    },
    setTier(tier) {
      if (typeof w.render_flagship_set_tier === "function") {
        const code = typeof tier === "number" ? tier : (FLAGSHIP_TIERS[tier] ?? 2);
        check(w.render_flagship_set_tier(this.handle, code));
      }
    },
    reset() {
      check(w.render_flagship_reset(this.handle));
    },
    setBakeEnabled(enabled) {
      if (w.render_flagship_set_bake_enabled) {
        check(w.render_flagship_set_bake_enabled(this.handle, enabled ? 1 : 0));
      }
    },
    setLightScales(s0, s1, s2, s3, sky) {
      if (w.render_flagship_set_light_scales) {
        check(w.render_flagship_set_light_scales(this.handle, s0, s1, s2, s3, sky));
      }
    },
    setCarriedBox(t) {
      if (w.render_flagship_set_carried_box) {
        check(w.render_flagship_set_carried_box(this.handle, t));
      }
    },
    setEv100(ev100) {
      if (w.render_flagship_set_ev100) {
        check(w.render_flagship_set_ev100(this.handle, ev100));
      }
    },
    /** Enables or disables volumetric light in the air (froxel shafts). */
    setAirEnabled(enabled) {
      if (typeof w.render_flagship_set_air === "function") {
        check(w.render_flagship_set_air(this.handle, enabled ? 1 : 0));
      }
    },
    /** Enables or disables GPU-driven static segments and frustum culling (WebGPU only). */
    setGpuDriven(enabled) {
      if (typeof w.render_flagship_set_gpu_driven === "function") {
        check(w.render_flagship_set_gpu_driven(this.handle, enabled ? 1 : 0));
      }
    },
    /** Invalidates cached static segments so the next frame re-records them. */
    invalidateSegments() {
      if (typeof w.render_flagship_invalidate_segments === "function") {
        check(w.render_flagship_invalidate_segments(this.handle));
      }
    },
  };
}

/** Builds the `Flagship` class over instantiated render-wasm exports `w`. */
export function flagshipClass(w, check) {
  class Flagship {
    constructor(opts = {}) {
      this.handle = createFlagshipHandle(w, opts, FLAGSHIP_PRESETS, FLAGSHIP_MODES);
    }

    /** Every mesh in the scene, copied out of linear memory for upload. */
    meshes() {
      return readFlagshipMeshes(w, check, this.handle);
    }

    /** Every procedural RGBA8 texture in the scene. */
    textures() {
      return readFlagshipTextures(w, check, this.handle);
    }

    /** Progressive scanned CC0 and 1024px procedural texture upgrade descriptors. */
    textureBindings() {
      return readFlagshipTextureBindings(w, check, this.handle);
    }

    /** Per-binding requested texture tiers from the Rust residency planner. */
    textureNeeds() {
      return readFlagshipTextureNeeds(w, check, this.handle);
    }

    /** Sets the GPU memory budget and format byte-density multiplier (`4` compressed, `16` RGBA8). */
    setTextureBudget(bytes, bytesPerTexelX4 = 4) {
      setFlagshipTextureBudget(w, check, this.handle, bytes, bytesPerTexelX4);
    }

    /** Toggles detail maps, stochastic anti-tiling and macro variation (for before/after comparison). */
    setSurfaceDetail(enabled) {
      if (typeof w.render_flagship_set_surface_detail === "function") {
        check(w.render_flagship_set_surface_detail(this.handle, enabled ? 1 : 0));
      }
    }

    /** Loads a `.sbbake` byte array into this flagship view and packs lightmap UVs. */
    loadBake(bytes) {
      loadFlagshipBake(w, check, this.handle, bytes);
    }

    /** Installs a CC0 `.sbmesh` model into matching dressed slots of this flagship room. */
    loadModel(kind, bytes) {
      const code = typeof kind === "number" ? kind : FLAGSHIP_SCANNED_MODELS[kind];
      if (code === undefined) return 0;
      return loadFlagshipScannedModel(w, check, this.handle, code, bytes);
    }

    frame(width, height) {
      return readFlagshipCommands(w, check, this.handle, width, height);
    }

    readouts() {
      return readFlagshipReadouts(w, check, this.handle, flagshipReadoutsFromArray);
    }
  }
  Object.assign(
    Flagship.prototype,
    buildFlagshipControlMethods(w, check),
    buildFlagshipTraceAndPhotoMethods(w, check),
  );
  return Flagship;
}
