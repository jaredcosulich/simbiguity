// indirect-bridge.js — the indirect light demo's side of the 3D view bridge
// (crates/simbiguity-render-wasm/src/indirect.rs): the Foyer, lit by a
// chandelier you can switch, its bounce light carried by irradiance probes.
// `loadCircuit3D` builds the class with `indirectClass(exports, check)` and
// returns it as `Indirect`.

import { FLAGSHIP_QUALITY_RUNGS } from "./flagship-bridge.js";
import {
  computeRenderPhotoNoise,
  readRenderPhotoMaxSpp,
  readRenderPhotoNoiseTarget,
} from "./flagship-bridge-io.js";

/** Base `f64`s in the readouts buffer (minimum accepted by `indirectReadoutsFromArray`). */
export const GI_READOUT_COUNT = 10;

/** Full `f64` readout count including quality-ladder telemetry (GI_READOUT_COUNT in indirect.rs). */
export const INDIRECT_QUALITY_READOUT_COUNT = 16;

/** The camera shots, by the number the bridge takes. */
export const SHOTS = Object.freeze(["foyer", "floor", "sofa"]);

/** Effect bits (FLAG_* in indirect.rs). */
export const FLAGS = Object.freeze({ probes: 1, ao: 2, reflections: 4 });

/** The bits for a set of effects. Pure. */
export function flagsOf({ probes = true, ao = true, reflections = true } = {}) {
  return (probes ? FLAGS.probes : 0) | (ao ? FLAGS.ao : 0) | (reflections ? FLAGS.reflections : 0);
}

/**
 * Names the slots of the buffer `render_indirect_readouts` fills. Pure.
 * @param {ArrayLike<number>} r at least `GI_READOUT_COUNT` numbers
 */
export function indirectReadoutsFromArray(r) {
  if (r.length < GI_READOUT_COUNT) {
    throw new RangeError(`indirect readouts need ${GI_READOUT_COUNT} numbers, got ${r.length}`);
  }
  const flags = r[9];
  const base = {
    shot: SHOTS[r[0]] ?? "foyer",
    on: r[1] === 1,
    glow: r[2],
    probes: r[3],
    rays: r[4],
    ceilingLux: r[5],
    ceilingTint: r[6],
    floorLux: r[7],
    seconds: r[8],
    effects: {
      probes: (flags & FLAGS.probes) !== 0,
      ao: (flags & FLAGS.ao) !== 0,
      reflections: (flags & FLAGS.reflections) !== 0,
    },
  };
  if (r.length >= INDIRECT_QUALITY_READOUT_COUNT) {
    const rungCode = Math.max(0, Math.min(FLAGSHIP_QUALITY_RUNGS.length - 1, Math.round(r[11])));
    base.renderScale = r[10];
    base.qualityRungCode = rungCode;
    base.qualityRung = FLAGSHIP_QUALITY_RUNGS[rungCode] ?? "full";
    base.giScale = r[12];
    base.giSamples = r[13];
    base.shadowResolution = Math.round(r[14]);
    base.useProbeGi = r[15] >= 0.5;
  }
  return base;
}

/**
 * The `Indirect` class over instantiated bridge exports `w`; `check` turns a
 * negative status into a thrown error with the bridge's message.
 * @param {object} w the wasm instance's exports
 * @param {(code: number) => number} check
 */
export function indirectClass(w, check) {
  return class Indirect {
    /** `shot` one of SHOTS; `effects` which of probes / ao / reflections are on. */
    constructor({ shot = "foyer", effects = {} } = {}) {
      this.handle = check(w.render_indirect_new(Math.max(0, SHOTS.indexOf(shot)), flagsOf(effects)));
    }

    /** Every mesh's vertex floats and indices, copied out for upload. */
    meshes() {
      const h = this.handle;
      const out = [];
      const count = check(w.render_indirect_mesh_count(h));
      for (let i = 0; i < count; i++) {
        const vlen = check(w.render_indirect_mesh_vertices_len(h, i));
        const ilen = check(w.render_indirect_mesh_indices_len(h, i));
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.render_indirect_mesh_vertices_ptr(h, i), vlen).slice(),
          indices: new Uint32Array(w.memory.buffer, w.render_indirect_mesh_indices_ptr(h, i), ilen).slice(),
        });
      }
      return out;
    }

    /** Switches the chandelier on or off. */
    setLight(on) { check(w.render_indirect_set_light(this.handle, on ? 1 : 0)); }
    /** Moves the movable lamp along the X axis (metres, clamped in Rust). */
    setLampX(offset) {
      if (typeof w.render_indirect_set_lamp_x === "function") {
        check(w.render_indirect_set_lamp_x(this.handle, offset));
      }
    }
    /** Turns effects on and off: `{ probes, ao, reflections }`. */
    setEffects(effects) { check(w.render_indirect_set_flags(this.handle, flagsOf(effects))); }
    /** Lets wall-clock seconds pass (fixed 1/60 s steps inside). */
    advance(seconds) { check(w.render_indirect_advance(this.handle, seconds)); }
    orbit(dYawDeg, dPitchDeg) { check(w.render_indirect_orbit(this.handle, dYawDeg, dPitchDeg)); }
    zoom(factor) { check(w.render_indirect_zoom(this.handle, factor)); }

    /** One frame's command words, copied out of linear memory. */
    frame(width, height) {
      const len = check(w.render_indirect_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.render_indirect_commands_ptr(this.handle), len).slice();
    }

    /** See `indirectReadoutsFromArray`. */
    readouts() {
      const len = check(w.render_indirect_readouts(this.handle));
      return indirectReadoutsFromArray(
        new Float64Array(w.memory.buffer, w.render_indirect_readouts_ptr(this.handle), len),
      );
    }

    /** Feeds a measured frame cost (ms) and optional motion boolean into the shared `QualityLadder`. */
    reportFrameMs(ms, moving = null) {
      if (typeof w.render_indirect_report_frame_ms === "function") {
        const flag = moving === null || moving === undefined ? -1 : (moving ? 1 : 0);
        check(w.render_indirect_report_frame_ms(this.handle, ms, flag));
      }
    }
    /** Overrides the internal dynamic render scale (`0.5..=1.0`). */
    setRenderScale(scale) {
      if (typeof w.render_indirect_set_render_scale === "function") {
        check(w.render_indirect_set_render_scale(this.handle, scale));
      }
    }
    /** Tells the WASM view whether GPU ReSTIR GI is actively rendering indirect light. */
    setRtGiActive(active) {
      if (typeof w.render_indirect_set_rt_gi_active === "function") {
        check(w.render_indirect_set_rt_gi_active(this.handle, active ? 1 : 0));
      }
    }
    /** Packs the room's triangle BVH and lights into a deterministic `WGPT` `Uint8Array`. */
    packTraceScene() {
      if (typeof w.render_indirect_trace_scene_pack !== "function") return null;
      const len = check(w.render_indirect_trace_scene_pack(this.handle));
      return new Uint8Array(w.memory.buffer, w.render_indirect_trace_scene_pack_ptr(this.handle), len).slice();
    }
    /** Returns a zero-copy linear-memory view of the packed `WGPT` `TraceScene`. */
    packTraceSceneView() {
      if (typeof w.render_indirect_trace_scene_pack !== "function") return null;
      const len = check(w.render_indirect_trace_scene_pack(this.handle));
      return new Uint8Array(w.memory.buffer, w.render_indirect_trace_scene_pack_ptr(this.handle), len);
    }

    /** Refits the room's GPU BVH and lights in-place into a compact `WGRF` packet. */
    refitTraceScene() {
      if (typeof w.render_indirect_trace_scene_refit !== "function") return this.packTraceScene();
      const len = check(w.render_indirect_trace_scene_refit(this.handle));
      return new Uint8Array(w.memory.buffer, w.render_indirect_trace_scene_pack_ptr(this.handle), len).slice();
    }
    /** Returns a zero-copy linear-memory view of a `WGRF` refit packet. */
    refitTraceSceneView() {
      if (typeof w.render_indirect_trace_scene_refit !== "function") return this.packTraceSceneView();
      const len = check(w.render_indirect_trace_scene_refit(this.handle));
      return new Uint8Array(w.memory.buffer, w.render_indirect_trace_scene_pack_ptr(this.handle), len);
    }

    /** Packs the 28-float camera & environment block for WebGPU Photo Mode. */
    traceCamera(width, height) {
      const len = check(w.render_indirect_trace_camera(this.handle, width, height));
      return new Float32Array(
        w.memory.buffer,
        w.render_indirect_trace_camera_ptr(this.handle),
        len,
      ).slice();
    }

    /** Evaluates one frame of Rust's stillness gate (`0` moving, `1` settling, `2` ready). */
    photoStill() {
      if (typeof w.render_indirect_photo_still !== "function") return 0;
      return check(w.render_indirect_photo_still(this.handle));
    }

    /** Computes Rust's sample-doubling relative luminance RMS noise estimate. */
    photoNoise(halfF32, fullF32, width, height) {
      return computeRenderPhotoNoise(w, halfF32, fullF32, width, height);
    }

    /** Target relative luminance RMS noise constant from Rust. */
    photoNoiseTarget() {
      return readRenderPhotoNoiseTarget(w);
    }

    /** Maximum automatic photo-mode sample count constant from Rust. */
    photoMaxSpp() {
      return readRenderPhotoMaxSpp(w);
    }

    free() { check(w.render_indirect_free(this.handle)); }
  };
}
