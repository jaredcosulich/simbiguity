// walk-bridge.js — the walk demo's side of its own bridge
// (crates/simbiguity-walk-wasm/src/walk.rs). The character controller,
// the collisions and the crosshair ray cast all run in Rust; this only
// moves numbers.
//
//   import { loadWalk } from "./walk-bridge.js";
//   const { Walk } = await loadWalk("./pkg/simbiguity_walk_wasm.wasm");

import { SimbiguityError } from "./simbiguity.js";

/**
 * Fetches and instantiates the walk bridge.
 * @param {string | URL} url where simbiguity_walk_wasm.wasm is served
 */
export async function loadWalk(url) {
  const bytes = await (await fetch(url)).arrayBuffer();
  const { instance } = await WebAssembly.instantiate(bytes, {});
  const w = instance.exports;
  const utf8 = new TextDecoder();
  function check(status) {
    if (status < 0) {
      const msg = utf8.decode(new Uint8Array(w.memory.buffer, w.walk_last_error_ptr(), w.walk_last_error_len()));
      throw new SimbiguityError(status, msg);
    }
    return status;
  }
  return { Walk: walkClass(w, check, utf8), exports: w };
}

/** `f64`s in the walk readouts buffer (WALK_READOUT_COUNT in walk.rs). */
export const WALK_READOUT_COUNT = 17;

/**
 * Names the slots of the buffer `walk_readouts` fills. Pure.
 * @param {ArrayLike<number>} r at least `WALK_READOUT_COUNT` numbers
 */
export function walkReadoutsFromArray(r) {
  if (r.length < WALK_READOUT_COUNT) {
    throw new RangeError(`walk readouts need ${WALK_READOUT_COUNT} numbers, got ${r.length}`);
  }
  return {
    x: r[0],
    y: r[1],
    z: r[2],
    yaw: r[3],
    pitch: r[4],
    grounded: r[5] === 1,
    speed: r[6],
    verticalSpeed: r[7],
    slope: r[8],
    target: r[9],
    targetDistance: r[10],
    moving: r[11],
    asleep: r[12],
    rampFriction: r[13],
    rampCrateSpeed: r[14],
    ev100: r[15],
    adaptationLuminance: r[16],
  };
}

/**
 * The `Walk` class over instantiated bridge exports `w`.
 * @param {object} w the wasm instance's exports
 * @param {(code: number) => number} check
 * @param {TextDecoder} utf8
 */
export function walkClass(w, check, utf8) {
  return class Walk {
    constructor() { this.handle = check(w.walk_new()) || check(-3); }

    /** Every mesh, copied out of linear memory for upload. */
    meshes() {
      const h = this.handle;
      const out = [];
      const count = check(w.walk_mesh_count(h));
      for (let i = 0; i < count; i++) {
        const vlen = check(w.walk_mesh_vertices_len(h, i));
        const ilen = check(w.walk_mesh_indices_len(h, i));
        const slen = typeof w.walk_mesh_surface_len === "function"
          ? check(w.walk_mesh_surface_len(h, i))
          : 0;
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.walk_mesh_vertices_ptr(h, i), vlen).slice(),
          indices: new Uint32Array(w.memory.buffer, w.walk_mesh_indices_ptr(h, i), ilen).slice(),
          surface: slen > 0
            ? new Float32Array(w.memory.buffer, w.walk_mesh_surface_ptr(h, i), slen).slice()
            : null,
        });
      }
      return out;
    }

    /** Every procedural texture registered on the walk scene, copied out for upload. */
    textures() {
      const h = this.handle;
      if (typeof w.walk_texture_count !== "function") return [];
      const out = [];
      const count = check(w.walk_texture_count(h));
      for (let i = 0; i < count; i++) {
        const width = check(w.walk_texture_width(h, i));
        const height = check(w.walk_texture_height(h, i));
        const srgb = check(w.walk_texture_srgb(h, i)) !== 0;
        const plen = check(w.walk_texture_pixels_len(h, i));
        out.push({
          id: i,
          width,
          height,
          srgb,
          pixels: new Uint8Array(w.memory.buffer, w.walk_texture_pixels_ptr(h, i), plen).slice(),
        });
      }
      return out;
    }

    /** Holds walk input: `forward` and `strafe` in −1..1. */
    setInput(forward, strafe) { check(w.walk_set_input(this.handle, forward, strafe)); }

    /** Banks `seconds` of real time; returns the fixed steps that ran. */
    advance(seconds) { return check(w.walk_advance(this.handle, seconds)); }

    /** Advances eye auto-exposure by `dt` seconds (even while standing still). */
    stepExposure(dt) {
      if (typeof w.walk_step_exposure === "function") {
        check(w.walk_step_exposure(this.handle, dt));
      }
    }

    /** Positive yaw turns left, positive pitch looks up (degrees). */
    look(dYawDeg, dPitchDeg) { check(w.walk_look(this.handle, dYawDeg, dPitchDeg)); }

    setPose(x, y, z, yawDeg, pitchDeg) { check(w.walk_set_pose(this.handle, x, y, z, yawDeg, pitchDeg)); }

    /** Pushes the prop under the crosshair if it is in reach; whether it did. */
    push() { return check(w.walk_push(this.handle)) === 1; }

    /** Puts every loose prop back where it started and dries the ramp. */
    resetProps() { check(w.walk_reset_props(this.handle)); }

    /** How wet the ramp is, 0 (dry) … 1 (soaked). */
    setRampWetness(wetness) { check(w.walk_set_ramp_wetness(this.handle, wetness)); }

    /** Encodes one frame; returns its command words. */
    frame(width, height) {
      const len = check(w.walk_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.walk_commands_ptr(this.handle), len).slice();
    }

    readouts() {
      const len = check(w.walk_readouts(this.handle));
      return walkReadoutsFromArray(new Float64Array(w.memory.buffer, w.walk_readouts_ptr(this.handle), len));
    }

    /** Name of the piece under the crosshair, or "". */
    targetLabel() {
      const len = check(w.walk_target_label_len(this.handle));
      return utf8.decode(new Uint8Array(w.memory.buffer, w.walk_target_label_ptr(this.handle), len));
    }

    /** Encoded `AcousticLayout` `Float64Array` describing the walk room and floor patches. */
    acousticLayout() {
      if (
        typeof w.walk_acoustic_layout_len !== "function" ||
        typeof w.walk_acoustic_layout_ptr !== "function"
      ) {
        return new Float64Array(0);
      }
      const len = check(w.walk_acoustic_layout_len(this.handle));
      if (len <= 0) return new Float64Array(0);
      return new Float64Array(w.memory.buffer, w.walk_acoustic_layout_ptr(this.handle), len).slice();
    }

    free() { check(w.walk_free(this.handle)); }
  };
}
