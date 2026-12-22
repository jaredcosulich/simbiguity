// camera-bridge.js — the camera demo's side of the 3D view bridge
// (crates/simbiguity-render-wasm/src/camera.rs): a dark room with a bulb and
// a window, seen through a camera's three dials. `loadCircuit3D` builds the
// class with `cameraClass(exports, check)` and returns it as `Camera`.

/** `f64`s in the camera readouts buffer (CAM_READOUT_COUNT in camera.rs). */
export const CAM_READOUT_COUNT = 7;

/**
 * Names the slots of the buffer `render_camera_readouts` fills. Pure.
 * @param {ArrayLike<number>} r at least `CAM_READOUT_COUNT` numbers
 * @returns {{ ev100: number, exposure: number, bulbNits: number, bulbValue: number,
 *   windowNits: number, windowValue: number, wallValue: number }}
 */
export function cameraReadoutsFromArray(r) {
  if (r.length < CAM_READOUT_COUNT) {
    throw new RangeError(`camera readouts need ${CAM_READOUT_COUNT} numbers, got ${r.length}`);
  }
  return {
    ev100: r[0], exposure: r[1], bulbNits: r[2], bulbValue: r[3], windowNits: r[4], windowValue: r[5], wallValue: r[6],
  };
}

/**
 * The `Camera` class over instantiated bridge exports `w`; `check` turns a
 * negative status into a thrown error with the bridge's message.
 * @param {object} w the wasm instance's exports
 * @param {(code: number) => number} check
 */
export function cameraClass(w, check) {
  return class Camera {
    /** `aperture` f-number, `shutter` seconds, `iso`; daylight and bloom on or off. */
    constructor({ aperture = 2, shutter = 1 / 30, iso = 800, daylight = false, bloom = true } = {}) {
      this.handle = w.render_camera_new(aperture, shutter, iso, daylight ? 1 : 0, bloom ? 1 : 0);
    }

    /** Every mesh's vertex floats and indices, copied out for upload. */
    meshes() {
      const h = this.handle;
      const out = [];
      const count = check(w.render_camera_mesh_count(h));
      for (let i = 0; i < count; i++) {
        const vlen = check(w.render_camera_mesh_vertices_len(h, i));
        const ilen = check(w.render_camera_mesh_indices_len(h, i));
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.render_camera_mesh_vertices_ptr(h, i), vlen).slice(),
          indices: new Uint32Array(w.memory.buffer, w.render_camera_mesh_indices_ptr(h, i), ilen).slice(),
        });
      }
      return out;
    }

    orbit(dYawDeg, dPitchDeg) { check(w.render_camera_orbit(this.handle, dYawDeg, dPitchDeg)); }
    zoom(factor) { check(w.render_camera_zoom(this.handle, factor)); }

    /** Updates lens dials, focus distance (m), autofocus and grading LUT (0..2). */
    setLens({ aperture, shutter, iso, focus = 3.1, autofocus = false, grading = 0 }) {
      if (w.render_camera_set_lens) {
        check(w.render_camera_set_lens(
          this.handle, aperture, shutter, iso, focus, autofocus ? 1 : 0, grading,
        ));
      }
    }

    /** Advances the spinning fan and grain frame index by `dt` seconds. */
    step(dt) {
      if (w.render_camera_step) check(w.render_camera_step(this.handle, dt));
    }

    /** Current focus plane distance in metres. */
    focusM() {
      return w.render_camera_focus_m ? w.render_camera_focus_m(this.handle) : NaN;
    }

    /** Sets exposure mode (`0` = manual, `1` = aperture priority). */
    setMode(mode) {
      if (w.render_camera_set_mode) check(w.render_camera_set_mode(this.handle, mode));
    }

    /** Sets aperture diaphragm blade count (`0` = glare off, `5..9`). */
    setBlades(blades) {
      if (w.render_camera_set_blades) check(w.render_camera_set_blades(this.handle, blades));
    }

    /** Reads the active `[shutterS, iso]` chosen by the lens meter. */
    metered() {
      if (!w.render_camera_metered || !w.render_mem_alloc || !w.render_mem_free) return null;
      const ptr = w.render_mem_alloc(16);
      if (!ptr) return null;
      try {
        check(w.render_camera_metered(this.handle, ptr));
        const vals = new Float64Array(w.memory.buffer, ptr, 2);
        return { shutterS: vals[0], iso: vals[1] };
      } finally {
        w.render_mem_free(ptr, 16);
      }
    }

    /** One frame's command words, copied out of linear memory. */
    frame(width, height) {
      const len = check(w.render_camera_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.render_camera_commands_ptr(this.handle), len).slice();
    }

    /** See `cameraReadoutsFromArray`. */
    readouts() {
      const len = check(w.render_camera_readouts(this.handle));
      return cameraReadoutsFromArray(new Float64Array(w.memory.buffer, w.render_camera_readouts_ptr(this.handle), len));
    }

    free() { check(w.render_camera_free(this.handle)); }
  };
}
