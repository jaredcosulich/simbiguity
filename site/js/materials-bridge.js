// materials-bridge.js — the materials demo's side of the 3D view bridge
// (crates/simbiguity-render-wasm/src/materials.rs): wood, brass and plaster
// under real bulbs, plus progressive reference path-traced photo mode.
// `loadCircuit3D` builds the class with `materialsClass(exports, check)` and
// returns it as `Materials`.

import {
  computeRenderPhotoNoise,
  readRenderPhotoMaxSpp,
  readRenderPhotoNoiseTarget,
} from "./flagship-bridge-io.js";

/** `f64`s in the readouts buffer (`MAT_READOUT_COUNT` in materials.rs). */
export const MAT_READOUT_COUNT = 5;

/**
 * Names the slots of the buffer `render_materials_readouts` fills. Pure.
 * @param {ArrayLike<number>} r at least `MAT_READOUT_COUNT` numbers
 */
export function materialsReadoutsFromArray(r) {
  if (r.length < MAT_READOUT_COUNT) {
    throw new RangeError(`materials readouts need ${MAT_READOUT_COUNT} numbers, got ${r.length}`);
  }
  return {
    lights: r[0],
    lumens: r[1],
    candela: r[2],
    lux: r[3],
    ev100: r[4],
  };
}

/**
 * Builds the progressive CPU & WebGPU Photo Mode prototype methods attached
 * onto `Materials.prototype`.
 */
function buildMaterialsPhotoMethods(w, check) {
  return {
    /** Starts (or restarts) progressive path tracing of the current view. */
    photoBegin(width, height) { check(w.render_photo_begin(this.handle, width, height)); },

    /** Traces tiles within `budgetMs` ms; returns tiles traced. */
    photoStep(budgetMs) { return check(w.render_photo_step(this.handle, budgetMs)); },

    /** Fractional samples-per-pixel accumulated so far. */
    photoProgress() { return w.render_photo_progress(this.handle); },

    /** Current RGBA8 photo buffer as a fresh `Uint8ClampedArray` copy. */
    photoPixels() {
      const len = check(w.render_photo_pixels_len(this.handle));
      return new Uint8ClampedArray(w.memory.buffer, w.render_photo_pixels_ptr(this.handle), len).slice();
    },

    /** Packs the active materials `TraceScene` into a deterministic `WGPT` `Uint8Array`. */
    packTraceScene() {
      const len = check(w.render_materials_trace_scene_pack(this.handle));
      return new Uint8Array(
        w.memory.buffer,
        w.render_materials_trace_scene_pack_ptr(this.handle),
        len,
      ).slice();
    },

    /** Packs the 28-float camera & environment block for WebGPU Photo Mode. */
    traceCamera(width, height) {
      const len = check(w.render_materials_trace_camera(this.handle, width, height));
      return new Float32Array(
        w.memory.buffer,
        w.render_materials_trace_camera_ptr(this.handle),
        len,
      ).slice();
    },

    /** Evaluates one frame of Rust's stillness gate (`0` moving, `1` settling, `2` ready). */
    photoStill() {
      if (typeof w.render_materials_photo_still !== "function") return 0;
      return check(w.render_materials_photo_still(this.handle));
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

    /** Sets the monochrome probe wavelength in nm (`0` = white hero sampling). */
    setProbeWavelength(nm) {
      if (typeof w.render_materials_set_probe_wavelength !== "function") return;
      check(w.render_materials_set_probe_wavelength(this.handle, nm));
    },

    /** Measured spectroscope slit deviation angle (degrees), or `NaN`. */
    measuredDeviationDeg() {
      if (typeof w.render_materials_measured_deviation_deg !== "function") return Number.NaN;
      return w.render_materials_measured_deviation_deg(this.handle);
    },

    /** Feeds a GPU linear HDR RGB float readback into Rust's deviation estimator. */
    setPhotoReadback(rgbF32, width, height) {
      if (
        typeof w.render_materials_set_photo_readback !== "function" ||
        typeof w.render_mem_alloc !== "function" ||
        typeof w.render_mem_free !== "function" ||
        !rgbF32
      ) {
        return;
      }
      const bytes = rgbF32.byteLength;
      const ptr = w.render_mem_alloc(bytes);
      if (!ptr) return;
      try {
        new Float32Array(w.memory.buffer, ptr, rgbF32.length).set(rgbF32);
        check(w.render_materials_set_photo_readback(this.handle, ptr, width, height));
      } finally {
        w.render_mem_free(ptr, bytes);
      }
    },
  };
}

/**
 * The `Materials` class over instantiated bridge exports `w`; `check` turns a
 * negative status into a thrown error with the bridge's message.
 * @param {object} w the wasm instance's exports
 * @param {(code: number) => number} check
 */
export function materialsClass(w, check) {
  class Materials {
    /** `distance`: metres from the bulb to the spheres; `lights`: 1 bulb, or 2..8 in a ring. */
    constructor({ distance = 1, lights = 1 } = {}) {
      this.handle = w.render_materials_new(distance, lights);
    }

    /** Every mesh's vertex floats, indices, and optional UV+tangent surface buffer, copied out for upload. */
    meshes() {
      const h = this.handle;
      const out = [];
      const count = check(w.render_materials_mesh_count(h));
      for (let i = 0; i < count; i++) {
        const vlen = check(w.render_materials_mesh_vertices_len(h, i));
        const ilen = check(w.render_materials_mesh_indices_len(h, i));
        const slen = typeof w.render_materials_mesh_surface_len === "function"
          ? check(w.render_materials_mesh_surface_len(h, i))
          : 0;
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.render_materials_mesh_vertices_ptr(h, i), vlen).slice(),
          indices: new Uint32Array(w.memory.buffer, w.render_materials_mesh_indices_ptr(h, i), ilen).slice(),
          surface: slen > 0
            ? new Float32Array(w.memory.buffer, w.render_materials_mesh_surface_ptr(h, i), slen).slice()
            : null,
        });
      }
      return out;
    }

    /** Every texture (e.g. the 32×32 multiscatter directional-albedo LUT), copied out for upload. */
    textures() {
      const h = this.handle;
      if (typeof w.render_materials_texture_count !== "function") return [];
      const out = [];
      const count = check(w.render_materials_texture_count(h));
      for (let i = 0; i < count; i++) {
        const width = check(w.render_materials_texture_width(h, i));
        const height = check(w.render_materials_texture_height(h, i));
        const srgb = check(w.render_materials_texture_srgb(h, i)) !== 0;
        const plen = check(w.render_materials_texture_pixels_len(h, i));
        out.push({
          id: i,
          width,
          height,
          srgb,
          pixels: new Uint8Array(w.memory.buffer, w.render_materials_texture_pixels_ptr(h, i), plen).slice(),
        });
      }
      return out;
    }

    orbit(dYawDeg, dPitchDeg) { check(w.render_materials_orbit(this.handle, dYawDeg, dPitchDeg)); }
    zoom(factor) { check(w.render_materials_zoom(this.handle, factor)); }

    /** One frame's command words, copied out of linear memory. */
    frame(width, height) {
      const len = check(w.render_materials_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.render_materials_commands_ptr(this.handle), len).slice();
    }

    /** `{ lights, lumens, candela, lux, ev100 }` for the first light. */
    readouts() {
      const len = check(w.render_materials_readouts(this.handle));
      return materialsReadoutsFromArray(
        new Float64Array(w.memory.buffer, w.render_materials_readouts_ptr(this.handle), len),
      );
    }

    /** Switches the scene preset (0..=7: materials, mis, sky, glass, bottle, frosted, prism, underwater). */
    setPhotoScene(preset) { check(w.render_photo_scene(this.handle, preset)); }

    /** Updates interactive glass-of-water parameters `(ior, roughness, tint)`. */
    setGlass(ior, roughness, tint) { check(w.render_materials_set_glass(this.handle, ior, roughness, tint)); }

    /** Updates interactive metal picker index (`0..=6`) and thin-film thickness (nm, `0..=400`). */
    setMetalFilm(metalIdx, thicknessNm) {
      check(w.render_materials_set_metal_film(this.handle, metalIdx, thicknessNm));
    }

    free() { check(w.render_materials_free(this.handle)); }

    /**
     * Minimum deviation angle in degrees predicted by Snell's law for a 60°
     * prism of glass `(nD, b)` at wavelength `nm` (computed in Rust).
     */
    static minDeviationDeg(nD, b, nm) {
      if (typeof w.render_glass_min_deviation_deg !== "function") return Number.NaN;
      return w.render_glass_min_deviation_deg(nD, b, nm);
    }

    /**
     * Asks the Rust decoder whether a frame may carry `n` lights. Returns
     * `null` when it may, otherwise the decoder's reason.
     */
    static checkLights(n) {
      try {
        check(w.render_materials_check_lights(n));
        return null;
      } catch (e) {
        return e.message;
      }
    }
  }
  Object.assign(Materials.prototype, buildMaterialsPhotoMethods(w, check));
  return Materials;
}
