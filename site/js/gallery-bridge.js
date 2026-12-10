// gallery-bridge.js — the material library demo's side of the 3D view bridge
// (crates/simbiguity-render-wasm/src/gallery.rs): procedural wood, plaster,
// wallpaper and brass under a moving bulb. `loadCircuit3D` builds the class
// with `galleryClass(exports, check)` and returns it as `Gallery`.

/** `f64`s in the gallery readouts buffer (GAL_READOUT_COUNT in gallery.rs). */
export const GAL_READOUT_COUNT = 9;

/**
 * A 64-bit hash sent as two 32-bit halves (an f64 holds any 32-bit integer
 * exactly, but not every 64-bit one), as 16 hex digits. Pure.
 * @param {number} hi upper 32 bits
 * @param {number} lo lower 32 bits
 */
export function hexHash(hi, lo) {
  return hi.toString(16).padStart(8, "0") + lo.toString(16).padStart(8, "0");
}

/**
 * Names the slots of the buffer `render_gallery_readouts` fills. Pure.
 * @param {ArrayLike<number>} r at least `GAL_READOUT_COUNT` numbers
 * @returns {{ mode: number, textures: number, bulb: number[], hashes: string[] }}
 */
export function galleryReadoutsFromArray(r) {
  if (r.length < GAL_READOUT_COUNT) {
    throw new RangeError(`gallery readouts need ${GAL_READOUT_COUNT} numbers, got ${r.length}`);
  }
  return {
    mode: r[0],
    textures: r[1],
    bulb: [r[2], r[3], r[4]],
    hashes: [hexHash(r[5], r[6]), hexHash(r[7], r[8])],
  };
}

/**
 * The `Gallery` class over instantiated bridge exports `w`; `check` turns a
 * negative status into a thrown error with the bridge's message.
 * @param {object} w the wasm instance's exports
 * @param {(code: number) => number} check
 */
export function galleryClass(w, check) {
  return class Gallery {
    /**
     * `mode`: 0 gallery, 1 normal-map comparison of preset `material`,
     * 2 two oak seeds, 3 aging & weathering, 4 marble/granite parallax.
     * Textures are `size` texels square, baked from `seed`.
     */
    constructor({ mode = 0, material = 3, seed = 1, size = 256, age, env, focus } = {}) {
      const useWeathered = w.render_gallery_new_weathered
        && (age !== undefined || env !== undefined || focus !== undefined || mode >= 3);
      const h = useWeathered
        ? w.render_gallery_new_weathered(mode, material, seed, size, age ?? 25, env ?? 0, focus ?? 0)
        : w.render_gallery_new(mode, material, seed, size);
      if (h === 0) check(-7);
      this.handle = h;
    }

    /** Every mesh with its UV + tangent floats, copied out for upload. */
    meshes() {
      const h = this.handle;
      const out = [];
      const count = check(w.render_gallery_mesh_count(h));
      for (let i = 0; i < count; i++) {
        const f32 = (ptr, len) => new Float32Array(w.memory.buffer, ptr, len).slice();
        out.push({
          id: i,
          vertices: f32(w.render_gallery_mesh_vertices_ptr(h, i), check(w.render_gallery_mesh_vertices_len(h, i))),
          surface: f32(w.render_gallery_mesh_surface_ptr(h, i), check(w.render_gallery_mesh_surface_len(h, i))),
          indices: new Uint32Array(w.memory.buffer, w.render_gallery_mesh_indices_ptr(h, i), check(w.render_gallery_mesh_indices_len(h, i))).slice(),
        });
      }
      return out;
    }

    /** Every baked texture: `{ id, width, height, srgb, pixels }`. */
    textures() {
      const h = this.handle;
      const out = [];
      const count = check(w.render_gallery_texture_count(h));
      for (let i = 0; i < count; i++) {
        const len = check(w.render_gallery_texture_pixels_len(h, i));
        out.push({
          id: i,
          width: check(w.render_gallery_texture_width(h, i)),
          height: check(w.render_gallery_texture_height(h, i)),
          srgb: check(w.render_gallery_texture_srgb(h, i)) === 1,
          pixels: new Uint8Array(w.memory.buffer, w.render_gallery_texture_pixels_ptr(h, i), len).slice(),
        });
      }
      return out;
    }

    /** Moves the bulb to where it is `t` seconds into its loop. */
    setTime(t) { check(w.render_gallery_set_time(this.handle, t)); }
    orbit(dYawDeg, dPitchDeg) { check(w.render_gallery_orbit(this.handle, dYawDeg, dPitchDeg)); }
    zoom(factor) { check(w.render_gallery_zoom(this.handle, factor)); }

    frame(width, height) {
      const len = check(w.render_gallery_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.render_gallery_commands_ptr(this.handle), len).slice();
    }

    /** `{ mode, textures, bulb: [x, y, z], hashes: [hexA, hexB] }`. */
    readouts() {
      const len = check(w.render_gallery_readouts(this.handle));
      return galleryReadoutsFromArray(new Float64Array(w.memory.buffer, w.render_gallery_readouts_ptr(this.handle), len));
    }

    free() { check(w.render_gallery_free(this.handle)); }
  };
}
