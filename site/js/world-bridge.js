// world-bridge.js — JavaScript wrapper for the unified walkable world in
// crates/simbiguity-render-wasm/src/world.rs (render_world_*).

/** `f64`s in the readouts buffer (WORLD_READOUT_COUNT in world.rs). */
export const WORLD_READOUT_COUNT = 20;

export const WORLD_PLACES = Object.freeze({
  inside: 0,
  doorway: 1,
  hillside: 2,
  "look-back": 3,
});

export const STREAM_STAGES = Object.freeze([
  "core",
  "rings",
  "rocks",
  "fields",
  "colliders",
  "done",
]);

/** Names the slots of `render_world_readouts`. Pure. */
export function worldReadoutsFromArray(r) {
  if (r.length < WORLD_READOUT_COUNT) {
    throw new RangeError(`world readouts need ${WORLD_READOUT_COUNT} numbers, got ${r.length}`);
  }
  const stageIdx = Math.max(0, Math.min(STREAM_STAGES.length - 1, Math.round(r[10])));
  return {
    eye: { x: r[0], y: r[1], z: r[2] },
    inside: r[3] >= 0.5,
    cellsDrawn: Math.round(r[4]),
    outsideSeen: r[5] >= 0.5,
    nodesDrawn: Math.round(r[6]),
    clipmapVertices: Math.round(r[7]),
    ev100: r[8],
    adaptationLuminance: r[9],
    streamStageCode: stageIdx,
    streamStage: STREAM_STAGES[stageIdx],
    streamPct: r[11],
    hour: r[12],
    doorOpen: r[13] >= 0.5,
    stageMs: {
      core: r[14],
      rings: r[15],
      rocks: r[16],
      fields: r[17],
      colliders: r[18],
    },
    rocksVisible: Math.round(r[19]),
  };
}

/** Builds the `World` class over instantiated render-wasm exports `w`. */
export function worldClass(w, check) {
  return class World {
    constructor({ seed = 1, hour = 12.0 } = {}) {
      this.handle = w.render_world_new(seed >>> 0, hour);
      this._streamStage = 0;
    }

    /** Every mesh in the scene, copied out of linear memory for upload. */
    meshes() {
      const h = this.handle;
      const count = check(w.render_world_mesh_count(h));
      const out = [];
      for (let i = 0; i < count; i++) {
        const vlen = check(w.render_world_mesh_vertices_len(h, i));
        const ilen = check(w.render_world_mesh_indices_len(h, i));
        const slen = check(w.render_world_mesh_surface_len(h, i));
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.render_world_mesh_vertices_ptr(h, i), vlen).slice(),
          indices: new Uint32Array(w.memory.buffer, w.render_world_mesh_indices_ptr(h, i), ilen).slice(),
          surface: slen > 0
            ? new Float32Array(w.memory.buffer, w.render_world_mesh_surface_ptr(h, i), slen).slice()
            : null,
        });
      }
      return out;
    }

    /** Every uploaded RGBA8 texture in the scene. */
    textures() {
      const h = this.handle;
      const count = check(w.render_world_texture_count(h));
      const out = [];
      for (let i = 0; i < count; i++) {
        const width = check(w.render_world_texture_width(h, i));
        const height = check(w.render_world_texture_height(h, i));
        const srgb = check(w.render_world_texture_srgb(h, i)) !== 0;
        const len = check(w.render_world_texture_pixels_len(h, i));
        out.push({
          id: i,
          width,
          height,
          srgb,
          pixels: new Uint8Array(w.memory.buffer, w.render_world_texture_pixels_ptr(h, i), len).slice(),
        });
      }
      return out;
    }

    /** Advances staged streaming load up to `budgetMs` and returns the stage code (`0..=5`). */
    streamStep(budgetMs = 4.0) {
      const stage = check(w.render_world_stream_step(this.handle, budgetMs));
      this._streamStage = stage;
      return stage;
    }

    isStreamDone() {
      return this._streamStage >= 5;
    }

    step(forward, strafe, dt) { check(w.render_world_step(this.handle, forward, strafe, dt)); }
    look(dYawRad, dPitchRad) { check(w.render_world_look(this.handle, dYawRad, dPitchRad)); }
    setHour(hour) { check(w.render_world_set_hour(this.handle, hour)); }
    setDoor(open) { check(w.render_world_set_door(this.handle, open ? 1 : 0)); }
    setPlace(place) { check(w.render_world_set_place(this.handle, WORLD_PLACES[place] ?? 0)); }
    setPose(x, z, yawDeg, pitchDeg) {
      check(w.render_world_set_pose(this.handle, x, z, yawDeg, pitchDeg));
    }

    loadRock(slot, bytes) {
      if (
        typeof w.render_world_load_rock !== "function" ||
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
        check(w.render_world_load_rock(this.handle, slot, ptr, len));
      } finally {
        w.render_mem_free(ptr, len);
      }
    }

    frame(width, height) {
      const len = check(w.render_world_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.render_world_commands_ptr(this.handle), len).slice();
    }

    readouts() {
      const len = check(w.render_world_readouts(this.handle));
      return worldReadoutsFromArray(
        new Float64Array(w.memory.buffer, w.render_world_readouts_ptr(this.handle), len),
      );
    }

    free() { check(w.render_world_free(this.handle)); }
  };
}
