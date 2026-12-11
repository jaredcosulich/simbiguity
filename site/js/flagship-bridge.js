// flagship-bridge.js — JavaScript wrapper for the flagship period room scene in
// crates/simbiguity-render-wasm/src/flagship.rs (render_flagship_*).

/** `f64`s in the readouts buffer (FLAGSHIP_READOUT_COUNT in flagship.rs). */
export const FLAGSHIP_READOUT_COUNT = 13;

export const FLAGSHIP_PRESETS = Object.freeze({
  noon: 0,
  golden: 1,
  lamplight: 2,
  moonlight: 3,
});

export const FLAGSHIP_MODES = Object.freeze({
  room: 0,
  seeds: 1,
  open: 2,
  studio: 3,
});

const PRESET_NAMES = ["noon", "golden", "lamplight", "moonlight"];
const MODE_NAMES = ["room", "seeds", "open", "studio"];

/** Names the slots of `render_flagship_readouts`. Pure. */
export function flagshipReadoutsFromArray(r) {
  if (r.length < FLAGSHIP_READOUT_COUNT) {
    throw new RangeError(
      `flagship readouts need ${FLAGSHIP_READOUT_COUNT} numbers, got ${r.length}`,
    );
  }
  return {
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
}

/** Builds the `Flagship` class over instantiated render-wasm exports `w`. */
export function flagshipClass(w, check) {
  return class Flagship {
    constructor({ preset = "noon", mode = "room", seed = 101 } = {}) {
      const presetCode = FLAGSHIP_PRESETS[preset] ?? 0;
      const modeCode = FLAGSHIP_MODES[mode] ?? 0;
      const seedInt = Math.max(1, Math.round(seed) | 0);
      this.handle = w.render_flagship_new(presetCode, modeCode, seedInt);
    }

    /** Every mesh in the scene, copied out of linear memory for upload. */
    meshes() {
      const h = this.handle;
      const count = check(w.render_flagship_mesh_count(h));
      const out = [];
      for (let i = 0; i < count; i++) {
        const vlen = check(w.render_flagship_mesh_vertices_len(h, i));
        const ilen = check(w.render_flagship_mesh_indices_len(h, i));
        const slen = check(w.render_flagship_mesh_surface_len(h, i));
        out.push({
          id: i,
          vertices: new Float32Array(
            w.memory.buffer,
            w.render_flagship_mesh_vertices_ptr(h, i),
            vlen,
          ).slice(),
          indices: new Uint32Array(
            w.memory.buffer,
            w.render_flagship_mesh_indices_ptr(h, i),
            ilen,
          ).slice(),
          surface:
            slen > 0
              ? new Float32Array(
                  w.memory.buffer,
                  w.render_flagship_mesh_surface_ptr(h, i),
                  slen,
                ).slice()
              : null,
        });
      }
      return out;
    }

    /** Every procedural RGBA8 texture in the scene. */
    textures() {
      const h = this.handle;
      const count = check(w.render_flagship_texture_count(h));
      const out = [];
      for (let i = 0; i < count; i++) {
        const width = check(w.render_flagship_texture_width(h, i));
        const height = check(w.render_flagship_texture_height(h, i));
        const srgb = check(w.render_flagship_texture_srgb(h, i)) !== 0;
        const len = check(w.render_flagship_texture_pixels_len(h, i));
        out.push({
          id: i,
          width,
          height,
          srgb,
          pixels: new Uint8Array(
            w.memory.buffer,
            w.render_flagship_texture_pixels_ptr(h, i),
            len,
          ).slice(),
        });
      }
      return out;
    }

    setPreset(preset) {
      check(w.render_flagship_set_preset(this.handle, FLAGSHIP_PRESETS[preset] ?? 0));
    }

    setMode(mode) {
      check(w.render_flagship_set_mode(this.handle, FLAGSHIP_MODES[mode] ?? 0));
    }

    setSeed(seed) {
      check(w.render_flagship_set_seed(this.handle, Math.max(1, Math.round(seed) | 0)));
    }

    look(dYawRad, dPitchRad) {
      check(w.render_flagship_look(this.handle, dYawRad, dPitchRad));
    }

    step(forward, strafe, dt) {
      check(w.render_flagship_step(this.handle, forward, strafe, dt));
    }

    stepExposure(dt) {
      if (w.render_flagship_step_exposure) {
        check(w.render_flagship_step_exposure(this.handle, dt));
      }
    }

    reportFrameMs(ms) {
      check(w.render_flagship_report_frame_ms(this.handle, ms));
    }

    reset() {
      check(w.render_flagship_reset(this.handle));
    }

    frame(width, height) {
      const len = check(w.render_flagship_encode(this.handle, width, height));
      return new Uint32Array(
        w.memory.buffer,
        w.render_flagship_commands_ptr(this.handle),
        len,
      ).slice();
    }

    readouts() {
      const len = check(w.render_flagship_readouts(this.handle));
      return flagshipReadoutsFromArray(
        new Float64Array(w.memory.buffer, w.render_flagship_readouts_ptr(this.handle), len),
      );
    }

    free() {
      check(w.render_flagship_free(this.handle));
    }
  };
}
