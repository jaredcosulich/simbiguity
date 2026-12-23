// landscape-bridge.js — JavaScript wrapper for the outdoor landscape scene in
// crates/simbiguity-render-wasm/src/landscape.rs (render_landscape_*).

/** `f64`s in the readouts buffer (LANDSCAPE_READOUT_COUNT in landscape.rs). */
export const LANDSCAPE_READOUT_COUNT = 16;

export const LANDSCAPE_VIEWS = Object.freeze({
  walk: 0,
  fly: 1,
  path: 2,
  cliff: 3,
  "wet-valley": 4,
  "fly-2km": 5,
});
export const LANDSCAPE_WORLDS = Object.freeze({ hills: 0, empty: 1 });

/** Names the slots of `render_landscape_readouts`. Pure. */
export function landscapeReadoutsFromArray(r) {
  if (r.length < LANDSCAPE_READOUT_COUNT) {
    throw new RangeError(`landscape readouts need ${LANDSCAPE_READOUT_COUNT} numbers, got ${r.length}`);
  }
  return {
    eye: { x: r[0], y: r[1], z: r[2] },
    groundY: r[3],
    hour: r[4],
    sunElevationDeg: r[5],
    turbidity: r[6],
    transmittance10kmG: r[7],
    transmittance4km: [r[8], r[9], r[10]],
    clipmapRings: Math.round(r[11]),
    clipmapVertices: Math.round(r[12]),
    lod0Count: Math.round(r[13]),
    lodCoarseCount: Math.round(r[14]),
    impostorCount: Math.round(r[15]),
  };
}

/** Builds the `Landscape` class over instantiated render-wasm exports `w`. */
export function landscapeClass(w, check) {
  return class Landscape {
    constructor({
      hour = 12.0,
      turbidity = 2.5,
      view = "walk",
      world = "hills",
      rings = false,
      rain = undefined,
    } = {}) {
      const viewCode = LANDSCAPE_VIEWS[view] ?? 0;
      const worldCode = LANDSCAPE_WORLDS[world] ?? 0;
      this.handle = w.render_landscape_new(hour, turbidity, viewCode, worldCode, rings ? 1 : 0);
      if (rain !== undefined && typeof w.render_landscape_set_rain === "function") {
        check(w.render_landscape_set_rain(this.handle, rain));
      }
    }

    /** Every mesh in the scene, copied out of linear memory for upload. */
    meshes() {
      const h = this.handle;
      const count = check(w.render_landscape_mesh_count(h));
      const out = [];
      for (let i = 0; i < count; i++) {
        const vlen = check(w.render_landscape_mesh_vertices_len(h, i));
        const ilen = check(w.render_landscape_mesh_indices_len(h, i));
        const slen = check(w.render_landscape_mesh_surface_len(h, i));
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.render_landscape_mesh_vertices_ptr(h, i), vlen).slice(),
          indices: new Uint32Array(w.memory.buffer, w.render_landscape_mesh_indices_ptr(h, i), ilen).slice(),
          surface: slen > 0
            ? new Float32Array(w.memory.buffer, w.render_landscape_mesh_surface_ptr(h, i), slen).slice()
            : null,
        });
      }
      return out;
    }

    /** Every uploaded RGBA8 texture in the scene (octahedral impostor atlas). */
    textures() {
      const h = this.handle;
      const count = check(w.render_landscape_texture_count(h));
      const out = [];
      for (let i = 0; i < count; i++) {
        const width = check(w.render_landscape_texture_width(h, i));
        const height = check(w.render_landscape_texture_height(h, i));
        const srgb = check(w.render_landscape_texture_srgb(h, i)) !== 0;
        const len = check(w.render_landscape_texture_pixels_len(h, i));
        out.push({
          id: i,
          width,
          height,
          srgb,
          pixels: new Uint8Array(w.memory.buffer, w.render_landscape_texture_pixels_ptr(h, i), len).slice(),
        });
      }
      return out;
    }

    setSky(hour, turbidity) { check(w.render_landscape_set_sky(this.handle, hour, turbidity)); }
    setRain(wetness) {
      if (typeof w.render_landscape_set_rain === "function") {
        check(w.render_landscape_set_rain(this.handle, wetness));
      }
    }
    setView(view) { check(w.render_landscape_set_view(this.handle, LANDSCAPE_VIEWS[view] ?? 0)); }
    setWorld(world) { check(w.render_landscape_set_world(this.handle, LANDSCAPE_WORLDS[world] ?? 0)); }
    setDebugRings(on) { check(w.render_landscape_set_debug_rings(this.handle, on ? 1 : 0)); }
    setAirEnabled(enabled) {
      if (typeof w.render_landscape_set_air === "function") {
        check(w.render_landscape_set_air(this.handle, enabled ? 1 : 0));
      }
    }
    look(dYawRad, dPitchRad) { check(w.render_landscape_look(this.handle, dYawRad, dPitchRad)); }
    step(forward, strafe, dt) { check(w.render_landscape_step(this.handle, forward, strafe, dt)); }
    reset() { check(w.render_landscape_reset(this.handle)); }

    /** Positions the landscape camera at `(x, z)` metres facing `(yawDeg, pitchDeg)`. */
    setPose(x, z, yawDeg, pitchDeg) {
      if (typeof w.render_landscape_set_pose === "function") {
        check(w.render_landscape_set_pose(this.handle, x, z, yawDeg, pitchDeg));
      }
    }

    /**
     * Installs a CC0 `.sbmesh` scanned rock into species `slot` (`0` = granite
     * `boulder_01`, `1` = slate `boulder_02`) with its LOD chain, catalog stone
     * material, re-baked octahedral impostor and lowest-LOD collider.
     */
    loadRock(slot, bytes) {
      if (
        typeof w.render_landscape_load_rock !== "function" ||
        typeof w.render_mem_alloc !== "function" ||
        typeof w.render_mem_free !== "function"
      ) {
        return;
      }
      const len = bytes.byteLength;
      if (len <= 0) return;
      const ptr = w.render_mem_alloc(len);
      try {
        new Uint8Array(w.memory.buffer, ptr, len).set(bytes);
        check(w.render_landscape_load_rock(this.handle, slot, ptr, len));
      } finally {
        w.render_mem_free(ptr, len);
      }
    }

    frame(width, height) {
      const len = check(w.render_landscape_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.render_landscape_commands_ptr(this.handle), len).slice();
    }

    readouts() {
      const len = check(w.render_landscape_readouts(this.handle));
      return landscapeReadoutsFromArray(
        new Float64Array(w.memory.buffer, w.render_landscape_readouts_ptr(this.handle), len),
      );
    }

    free() { check(w.render_landscape_free(this.handle)); }
  };
}
