// house-bridge.js — the `House` wrapper reused by `./engines/house.js`
// (crates/simbiguity-house-wasm/src/house.rs). Outside callers and demos load
// the bridge through `./engines/house.js`:
//
//   import { loadHouse } from "./engines/house.js";
//   const { House } = await loadHouse("./pkg/simbiguity_house_wasm.wasm");
//
// All culling, walking and collision decisions are made in Rust; this only
// moves numbers.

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

/** `f64`s in the house readouts buffer (HOUSE_READOUT_COUNT in house.rs). */
export const HOUSE_READOUT_COUNT = 14;

/**
 * Names the slots of the buffer `house_readouts` fills. Pure.
 * @param {ArrayLike<number>} r at least `HOUSE_READOUT_COUNT` numbers
 */
export function houseReadoutsFromArray(r) {
  if (r.length < HOUSE_READOUT_COUNT) {
    throw new RangeError(`house readouts need ${HOUSE_READOUT_COUNT} numbers, got ${r.length}`);
  }
  return {
    roomsDrawn: r[0],
    rooms: r[1],
    objectsDrawn: r[2],
    objects: r[3],
    portals: r[4],
    lightsInFrame: r[5],
    lights: r[6],
    room: r[7],
    lightsHere: r[8],
    doorsClosed: r[9],
    reducedDetail: r[10],
    lodObjects: r[11],
    ev100: r[12],
    adaptationLuminance: r[13],
  };
}

/** Scanned CC0 household/furniture model kind codes accepted by `house_load_scanned_model`. */
export const HOUSE_SCANNED_MODELS = Object.freeze({
  ceramic_vase: 0,
  brass_vase: 1,
  alarm_clock: 2,
  brass_lantern: 3,
  scanned_chair: 4,
});

function buildHouseTraceAndPhotoMethods(w, check) {
  return {
    /** Encoded `AcousticLayout` `Float64Array` describing the ten-room house's acoustics. */
    acousticLayout() { return readHouseAcousticLayout(w, check, this.handle); },
    /** Progressive scanned CC0 and 1024px procedural texture upgrade descriptors. */
    textureBindings() { return readHouseTextureBindings(w, check, this.handle); },
    /** Per-binding requested texture tiers from the Rust residency planner. */
    textureNeeds() { return readHouseTextureNeeds(w, check, this.handle); },
    /** Sets the GPU memory budget and format byte-density multiplier (`4` compressed, `16` RGBA8). */
    setTextureBudget(bytes, bytesPerTexelX4 = 4) {
      setHouseTextureBudget(w, check, this.handle, bytes, bytesPerTexelX4);
    },
    /** Toggles detail maps, stochastic anti-tiling and macro variation across the house scene. */
    setSurfaceDetail(enabled) {
      if (typeof w.house_set_surface_detail === "function") {
        check(w.house_set_surface_detail(this.handle, enabled ? 1 : 0));
      }
    },
    /** Updates house-wide lived-in wear (`ageYears` in `0..100`, `useLevel` in `0..1`). */
    setLivedIn(ageYears, useLevel) {
      if (typeof w.house_set_lived_in === "function") {
        check(w.house_set_lived_in(this.handle, Number(ageYears), Number(useLevel)));
      }
    },
    /** Enables or disables GPU-driven per-cell static segments and frustum culling (WebGPU only). */
    setGpuDriven(enabled) {
      if (typeof w.house_set_gpu_driven === "function") {
        check(w.house_set_gpu_driven(this.handle, enabled ? 1 : 0));
      }
    },
    /** Invalidates cached static segments so the next frame re-records them. */
    invalidateSegments() {
      if (typeof w.house_invalidate_segments === "function") {
        check(w.house_invalidate_segments(this.handle));
      }
    },
    /** Packs the house's triangle BVH and lights into a deterministic `WGPT` `Uint8Array`. */
    packTraceScene() {
      if (typeof w.house_trace_scene_pack !== "function") return null;
      const len = check(w.house_trace_scene_pack(this.handle));
      return new Uint8Array(w.memory.buffer, w.house_trace_scene_pack_ptr(this.handle), len).slice();
    },
    /** Refits the house's GPU BVH and lights in-place into a compact `WGRF` packet. */
    refitTraceScene() {
      if (typeof w.house_trace_scene_refit !== "function") return this.packTraceScene();
      const len = check(w.house_trace_scene_refit(this.handle));
      return new Uint8Array(w.memory.buffer, w.house_trace_scene_pack_ptr(this.handle), len).slice();
    },
    /** Packs the 28-float camera & environment block for WebGPU Photo Mode. */
    traceCamera(width, height) { return readHouseTraceCamera(w, check, this.handle, width, height); },
    /** Evaluates one frame of Rust's stillness gate (`0` moving, `1` settling, `2` ready). */
    photoStill() {
      if (typeof w.house_photo_still !== "function") return 0;
      return check(w.house_photo_still(this.handle));
    },
    /** Computes Rust's sample-doubling relative luminance RMS noise estimate. */
    photoNoise(halfF32, fullF32, width, height) {
      return computeHousePhotoNoise(w, halfF32, fullF32, width, height);
    },
    /** Target relative luminance RMS noise constant from Rust. */
    photoNoiseTarget() { return readHousePhotoNoiseTarget(w); },
    /** Maximum automatic photo-mode sample count constant from Rust. */
    photoMaxSpp() { return readHousePhotoMaxSpp(w); },
    /** Lazily bakes CPU irradiance probes if deferred at construction; returns `true` when newly baked. */
    bakeProbes() {
      if (typeof w.house_bake_probes !== "function") return false;
      return check(w.house_bake_probes(this.handle)) === 1;
    },
    free() { check(w.house_free(this.handle)); },
  };
}

/**
 * The `House` class over instantiated bridge exports `w`; `check` turns a
 * negative status into a thrown error with the bridge's message.
 * @param {object} w the wasm instance's exports
 * @param {(code: number) => number} check
 */
export function houseClass(w, check) {
  class House {
    constructor(seed = null, opts = null) {
      this.handle = createHouseHandle(w, seed, opts);
    }

    /**
     * Installs a decoded CC0 `.sbmesh` asset (`"ceramic_vase"`, `"brass_vase"`,
     * `"alarm_clock"`, `"brass_lantern"`, or `"scanned_chair"`) into every
     * matching room slot with its LOD chain and catalog material.
     * @param {string | number} kind
     * @param {Uint8Array} bytes
     * @returns {number} number of upgraded room placements
     */
    loadScannedModel(kind, bytes) {
      const code = typeof kind === "number" ? kind : HOUSE_SCANNED_MODELS[kind];
      if (code === undefined) return 0;
      return loadHouseScannedModel(w, check, this.handle, code, bytes);
    }

    /** Every mesh, copied out of linear memory for upload. */
    meshes() {
      return readHouseMeshes(w, check, this.handle);
    }

    /** Every procedural texture registered on the house scene, copied out for upload. */
    textures() {
      return readHouseTextures(w, check, this.handle);
    }

    /** Culls and encodes one frame; returns its command words. */
    frame(width, height) {
      return readHouseCommands(w, check, this.handle, width, height);
    }

    /** Turns the player: positive yaw turns left, positive pitch looks up. */
    look(dYawDeg, dPitchDeg) { check(w.house_look(this.handle, dYawDeg, dPitchDeg)); }

    /** Walks; `true` if the player moved (walls and closed doors stop them). */
    walk(forward, strafe) { return check(w.house_walk(this.handle, forward, strafe)) === 1; }

    /** Advances eye auto-exposure by `dt` seconds. */
    stepExposure(dt) {
      if (typeof w.house_step_exposure === "function") {
        check(w.house_step_exposure(this.handle, dt));
      }
    }

    /**
     * Advances eye auto-exposure by `dt` seconds from the `16 × 16` GPU
     * luminance-reduction RGB frame, falling back to scene-based exposure when
     * no GPU pixels are available.
     */
    stepExposureRgb(rgb, dt) {
      if (!stepHouseExposureRgb(w, check, this.handle, rgb, dt)) {
        this.stepExposure(dt);
      }
    }

    /**
     * Advances Rust's `Look::step_resolution` dynamic-resolution governor with
     * measured frame timings and returns the next internal render scale.
     */
    stepResolution(costMs, intervalMs = null, gpuMs = null) {
      if (typeof w.house_step_resolution !== "function") return 1;
      const iv = typeof intervalMs === "number" && Number.isFinite(intervalMs) ? intervalMs : -1;
      const g = typeof gpuMs === "number" && Number.isFinite(gpuMs) ? gpuMs : -1;
      const scale = w.house_step_resolution(this.handle, costMs, iv, g);
      return Number.isFinite(scale) ? scale : 1;
    }

    /** Sets `[minScale, maxScale]` bounds on Rust's dynamic-resolution governor. */
    setResolutionBounds(minScale, maxScale) {
      if (typeof w.house_set_resolution_bounds === "function") {
        check(w.house_set_resolution_bounds(this.handle, minScale, maxScale));
      }
    }

    /** Overrides Rust's active dynamic render scale (clamped to governor bounds). */
    setRenderScale(scale) {
      if (typeof w.house_set_render_scale === "function") {
        check(w.house_set_render_scale(this.handle, scale));
      }
    }

    /** Current Rust dynamic internal render scale (`minScale..=maxScale`). */
    renderScale() {
      if (typeof w.house_render_scale !== "function") return 1;
      const s = w.house_render_scale(this.handle);
      return Number.isFinite(s) ? s : 1;
    }

    setPose(x, z, yawDeg, pitchDeg) { check(w.house_set_pose(this.handle, x, z, yawDeg, pitchDeg)); }

    /** `{ x, z, yaw, pitch }`, degrees. */
    pose() {
      return readHousePose(w, check, this.handle);
    }

    setDoor(i, open) { check(w.house_set_door(this.handle, i, open ? 1 : 0)); }
    doorCount() { return check(w.house_door_count(this.handle)); }
    /** `"walk"` or `"map"`. */
    setView(mode) { check(w.house_set_view(this.handle, mode === "map" ? 1 : 0)); }
    setHeadBob(metres) { check(w.house_set_head_bob(this.handle, metres)); }
    setAutofocus(enabled, fNumber = 8) {
      if (w.house_set_autofocus) check(w.house_set_autofocus(this.handle, enabled ? 1 : 0, fNumber));
    }
    focusM() { return w.house_focus_m ? w.house_focus_m(this.handle) : NaN; }

    readouts() {
      return readHouseReadouts(w, check, this.handle, houseReadoutsFromArray);
    }
  }
  Object.assign(House.prototype, buildHouseTraceAndPhotoMethods(w, check));
  return House;
}
