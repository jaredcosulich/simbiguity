// walk-bridge.js — the `Walk` wrapper reused by `./engines/walk.js`
// (crates/simbiguity-walk-wasm/src/walk.rs). Outside callers and demos load
// the bridge through `./engines/walk.js`:
//
//   import { loadWalk } from "./engines/walk.js";
//   const { Walk } = await loadWalk("./pkg/simbiguity_walk_wasm.wasm");
//
// The character controller, collisions and crosshair ray cast all run in Rust;
// this only moves numbers.

import {
  readWalkAcousticLayout,
  readWalkMeshes,
  readWalkTextures,
  stepWalkExposureRgb,
} from "./walk-bridge-io.js";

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
    meshes() { return readWalkMeshes(w, check, this.handle); }

    /** Every procedural texture registered on the walk scene, copied out for upload. */
    textures() { return readWalkTextures(w, check, this.handle); }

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

    /**
     * Advances eye auto-exposure by `dt` seconds from the `16 × 16` GPU
     * luminance-reduction RGB frame, falling back to scene-based exposure when
     * no GPU pixels are available.
     */
    stepExposureRgb(rgb, dt) {
      if (!stepWalkExposureRgb(w, check, this.handle, rgb, dt)) {
        this.stepExposure(dt);
      }
    }

    /**
     * Advances Rust's `Look::step_resolution` dynamic-resolution governor with
     * measured frame timings and returns the next internal render scale.
     */
    stepResolution(costMs, intervalMs = null, gpuMs = null) {
      if (typeof w.walk_step_resolution !== "function") return 1;
      const iv = typeof intervalMs === "number" && Number.isFinite(intervalMs) ? intervalMs : -1;
      const g = typeof gpuMs === "number" && Number.isFinite(gpuMs) ? gpuMs : -1;
      const scale = w.walk_step_resolution(this.handle, costMs, iv, g);
      return Number.isFinite(scale) ? scale : 1;
    }

    /** Sets `[minScale, maxScale]` bounds on Rust's dynamic-resolution governor. */
    setResolutionBounds(minScale, maxScale) {
      if (typeof w.walk_set_resolution_bounds === "function") {
        check(w.walk_set_resolution_bounds(this.handle, minScale, maxScale));
      }
    }

    /** Overrides Rust's active dynamic render scale (clamped to bounds). */
    setRenderScale(scale) {
      if (typeof w.walk_set_render_scale === "function") {
        check(w.walk_set_render_scale(this.handle, scale));
      }
    }

    /** Current Rust dynamic internal render scale (`minScale..=maxScale`). */
    renderScale() {
      if (typeof w.walk_render_scale !== "function") return 1;
      const s = w.walk_render_scale(this.handle);
      return Number.isFinite(s) ? s : 1;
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
    acousticLayout() { return readWalkAcousticLayout(w, check, this.handle); }

    free() { check(w.walk_free(this.handle)); }
  };
}
