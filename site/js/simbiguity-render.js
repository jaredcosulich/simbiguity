// simbiguity-render.js — the `Circuit3D` wrapper reused by
// `./engines/circuits-view.js`.
//
// Outside callers and demos load bridges through the version-checked engine
// modules:
//   - `./engines/circuits-view.js` (`loadCircuitsView`) for `Circuit3D`, puzzle
//     and sandbox boards (pkg/simbiguity_circuits_view_wasm.wasm).
//   - `./engines/render.js` (`loadRender`) for the 3D render showcase scenes
//     (pkg/simbiguity_render_wasm.wasm).

import { SimbiguityError } from "./simbiguity.js";

/** What `pick` can return. */
export const Pick = Object.freeze({ NOTHING: 0, BATTERY: 1, SWITCH: 2, BULB: 3 });

/** `f64`s in the readouts buffer (crates/simbiguity-circuits-view-wasm/src/readouts.rs). */
export const READOUT_COUNT = 14;

/**
 * Names the slots of the readouts buffer `circuits_view_readouts` fills. Pure.
 * @param {ArrayLike<number>} r at least `READOUT_COUNT` numbers
 */
export function readoutsFromArray(r) {
  if (r.length < READOUT_COUNT) {
    throw new RangeError(`readouts need ${READOUT_COUNT} numbers, got ${r.length}`);
  }
  return {
    closed: r[0] === 1,
    batteryVolts: r[1],
    current: r[2],
    bulbVolts: r[3],
    bulbPower: r[4],
    brightness: r[5],
    glow: r[6],
    particleSpeed: r[7],
    blown: r[8] === 1,
    solved: r[9] === 1,
    camera: { yaw: r[10], pitch: r[11], distance: r[12] },
    time: r[13],
  };
}

/**
 * The `Circuit3D` class over already-instantiated exports `w`
 * (engines/circuits-view.js uses this after checking the bridge's version).
 * @param {WebAssembly.Exports} w
 */
export function viewClasses(w) {
  const utf8 = new TextDecoder();
  // Each bridge names its last-error exports after its own engine.
  const engine = typeof w.circuits_view_last_error_ptr === "function" ? "circuits_view" : "render";

  // Views of memory.buffer go stale when memory grows: build them fresh.
  function check(status) {
    if (status < 0) {
      const msg = utf8.decode(new Uint8Array(w.memory.buffer, w[`${engine}_last_error_ptr`](), w[`${engine}_last_error_len`]()));
      throw new SimbiguityError(status, msg);
    }
    return status;
  }

  /** The 3D hello circuit living inside WASM. */
  class Circuit3D {
    constructor({ volts = 12, closed = false, handle = null } = {}) {
      this.handle = handle !== null ? handle : w.circuits_view_new(volts, closed ? 1 : 0);
    }

    /** Every mesh, copied out of linear memory, for upload. */
    meshes() {
      const h = this.handle;
      const out = [];
      const count = check(w.circuits_view_mesh_count(h));
      for (let i = 0; i < count; i++) {
        const vlen = check(w.circuits_view_mesh_vertices_len(h, i));
        const ilen = check(w.circuits_view_mesh_indices_len(h, i));
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.circuits_view_mesh_vertices_ptr(h, i), vlen).slice(),
          indices: new Uint32Array(w.memory.buffer, w.circuits_view_mesh_indices_ptr(h, i), ilen).slice(),
        });
      }
      return out;
    }

    toggle() { return check(w.circuits_view_toggle(this.handle)) === 1; }
    setVolts(v) { check(w.circuits_view_set_volts(this.handle, v)); }
    replaceBulb() { check(w.circuits_view_replace_bulb(this.handle)); }
    /** Advances by wall-clock seconds (fixed internal steps). */
    advance(dt) { check(w.circuits_view_advance(this.handle, dt)); }
    /** Restarts the animation and runs it to exactly `t` seconds. */
    seek(t) { check(w.circuits_view_seek(this.handle, t)); }
    setCamera(yawDeg, pitchDeg, distance) { check(w.circuits_view_set_camera(this.handle, yawDeg, pitchDeg, distance)); }
    orbit(dYawDeg, dPitchDeg) { check(w.circuits_view_orbit(this.handle, dYawDeg, dPitchDeg)); }
    zoom(factor) { check(w.circuits_view_zoom(this.handle, factor)); }

    addProbe(isCurrent, targetId, capacity) {
      const probeId = check(w.circuits_view_add_probe(this.handle, isCurrent ? 1 : 0, targetId, capacity));
      return {
        read: () => {
          const ptr = w.circuits_view_probe_samples_ptr(this.handle, probeId);
          const len = w.circuits_view_probe_samples_len();
          return new Float64Array(w.memory.buffer, ptr, len);
        }
      };
    }

    /** One frame's draw commands (a copy, safe to keep). */
    frame(width, height) {
      const len = check(w.circuits_view_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.circuits_view_commands_ptr(this.handle), len).slice();
    }

    /** What is under canvas pixel (x, y): one of `Pick`. */
    pick(x, y, width, height) { return check(w.circuits_view_pick(this.handle, x, y, width, height)); }

    /** The engine's numbers and the animation/camera state. */
    readouts() {
      const len = check(w.circuits_view_readouts(this.handle));
      return readoutsFromArray(new Float64Array(w.memory.buffer, w.circuits_view_readouts_ptr(this.handle), len));
    }

    free() { check(w.circuits_view_free(this.handle)); }
  }

  return {
    Circuit3D,
    exports: w,
  };
}
