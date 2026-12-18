// house-bridge.js — the walkable house demo's side of its own bridge
// (crates/simbiguity-house-wasm/src/house.rs). All culling, walking and
// collision decisions are made in Rust; this only moves numbers.
//
//   import { loadHouse } from "./house-bridge.js";
//   const { House } = await loadHouse("./pkg/simbiguity_house_wasm.wasm");

import { SimbiguityError } from "./simbiguity.js";

/**
 * Fetches and instantiates the house bridge.
 * @param {string | URL} url where simbiguity_house_wasm.wasm is served
 * @returns {Promise<{ House: ReturnType<typeof houseClass>, exports: object }>}
 */
export async function loadHouse(url) {
  const bytes = await (await fetch(url)).arrayBuffer();
  const { instance } = await WebAssembly.instantiate(bytes, {});
  const w = instance.exports;
  const utf8 = new TextDecoder();
  function check(status) {
    if (status < 0) {
      const msg = utf8.decode(new Uint8Array(w.memory.buffer, w.house_last_error_ptr(), w.house_last_error_len()));
      throw new SimbiguityError(status, msg);
    }
    return status;
  }
  return { House: houseClass(w, check), exports: w };
}

/** `f64`s in the house readouts buffer (HOUSE_READOUT_COUNT in house.rs). */
export const HOUSE_READOUT_COUNT = 14;

/**
 * Names the slots of the buffer `house_readouts` fills. Pure.
 * @param {ArrayLike<number>} r at least `HOUSE_READOUT_COUNT` numbers
 */
export function houseReadoutsFromArray(r) {
  if (r.length < HOUSE_READOUT_COUNT) {
    throw new RangeError(`house readouts need ${HOUSE_READOUT_COUNT} numbers, got ${r.length}`);
  }
  return {
    roomsDrawn: r[0],
    rooms: r[1],
    objectsDrawn: r[2],
    objects: r[3],
    portals: r[4],
    lightsInFrame: r[5],
    lights: r[6],
    room: r[7],
    lightsHere: r[8],
    doorsClosed: r[9],
    reducedDetail: r[10],
    lodObjects: r[11],
    ev100: r[12],
    adaptationLuminance: r[13],
  };
}

/**
 * The `House` class over instantiated bridge exports `w`; `check` turns a
 * negative status into a thrown error with the bridge's message.
 * @param {object} w the wasm instance's exports
 * @param {(code: number) => number} check
 */
export function houseClass(w, check) {
  return class House {
    constructor() { this.handle = w.house_new(); }

    /** Every mesh, copied out of linear memory for upload. */
    meshes() {
      const h = this.handle;
      const out = [];
      const count = check(w.house_mesh_count(h));
      for (let i = 0; i < count; i++) {
        const vlen = check(w.house_mesh_vertices_len(h, i));
        const ilen = check(w.house_mesh_indices_len(h, i));
        const slen = typeof w.house_mesh_surface_len === "function"
          ? check(w.house_mesh_surface_len(h, i))
          : 0;
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.house_mesh_vertices_ptr(h, i), vlen).slice(),
          indices: new Uint32Array(w.memory.buffer, w.house_mesh_indices_ptr(h, i), ilen).slice(),
          surface: slen > 0
            ? new Float32Array(w.memory.buffer, w.house_mesh_surface_ptr(h, i), slen).slice()
            : null,
        });
      }
      return out;
    }

    /** Every procedural texture registered on the house scene, copied out for upload. */
    textures() {
      const h = this.handle;
      if (typeof w.house_texture_count !== "function") return [];
      const out = [];
      const count = check(w.house_texture_count(h));
      for (let i = 0; i < count; i++) {
        const width = check(w.house_texture_width(h, i));
        const height = check(w.house_texture_height(h, i));
        const srgb = check(w.house_texture_srgb(h, i)) !== 0;
        const plen = check(w.house_texture_pixels_len(h, i));
        out.push({
          id: i,
          width,
          height,
          srgb,
          pixels: new Uint8Array(w.memory.buffer, w.house_texture_pixels_ptr(h, i), plen).slice(),
        });
      }
      return out;
    }

    /** Progressive scanned CC0 and 1024px procedural texture upgrade descriptors. */
    textureBindings() {
      const h = this.handle;
      if (
        typeof w.house_texture_bindings_len !== "function" ||
        typeof w.house_texture_bindings_ptr !== "function"
      ) {
        return [];
      }
      const len = check(w.house_texture_bindings_len(h));
      if (len <= 0) return [];
      const ptr = w.house_texture_bindings_ptr(h);
      const text = new TextDecoder().decode(new Uint8Array(w.memory.buffer, ptr, len));
      return JSON.parse(text);
    }

    /** Toggles detail maps, stochastic anti-tiling and macro variation across the house scene. */
    setSurfaceDetail(enabled) {
      if (typeof w.house_set_surface_detail === "function") {
        check(w.house_set_surface_detail(this.handle, enabled ? 1 : 0));
      }
    }

    /** Culls and encodes one frame; returns its command words. */
    frame(width, height) {
      const len = check(w.house_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.house_commands_ptr(this.handle), len).slice();
    }

    /** Turns the player: positive yaw turns left, positive pitch looks up. */
    look(dYawDeg, dPitchDeg) { check(w.house_look(this.handle, dYawDeg, dPitchDeg)); }

    /** Walks; `true` if the player moved (walls and closed doors stop them). */
    walk(forward, strafe) { return check(w.house_walk(this.handle, forward, strafe)) === 1; }

    /** Advances eye auto-exposure by `dt` seconds. */
    stepExposure(dt) {
      if (typeof w.house_step_exposure === "function") {
        check(w.house_step_exposure(this.handle, dt));
      }
    }

    setPose(x, z, yawDeg, pitchDeg) { check(w.house_set_pose(this.handle, x, z, yawDeg, pitchDeg)); }

    /** `{ x, z, yaw, pitch }`, degrees. */
    pose() {
      check(w.house_pose(this.handle));
      const r = new Float64Array(w.memory.buffer, w.house_readouts_ptr(this.handle), 4);
      return { x: r[0], z: r[1], yaw: r[2], pitch: r[3] };
    }

    setDoor(i, open) { check(w.house_set_door(this.handle, i, open ? 1 : 0)); }
    doorCount() { return check(w.house_door_count(this.handle)); }
    /** `"walk"` or `"map"`. */
    setView(mode) { check(w.house_set_view(this.handle, mode === "map" ? 1 : 0)); }
    setHeadBob(metres) { check(w.house_set_head_bob(this.handle, metres)); }
    setAutofocus(enabled, fNumber = 8) {
      if (w.house_set_autofocus) check(w.house_set_autofocus(this.handle, enabled ? 1 : 0, fNumber));
    }
    focusM() { return w.house_focus_m ? w.house_focus_m(this.handle) : NaN; }

    readouts() {
      const len = check(w.house_readouts(this.handle));
      return houseReadoutsFromArray(new Float64Array(w.memory.buffer, w.house_readouts_ptr(this.handle), len));
    }

    /** Packs the house's triangle BVH and lights into a deterministic `WGPT` `Uint8Array`. */
    packTraceScene() {
      if (typeof w.house_trace_scene_pack !== "function") return null;
      const len = check(w.house_trace_scene_pack(this.handle));
      return new Uint8Array(w.memory.buffer, w.house_trace_scene_pack_ptr(this.handle), len).slice();
    }

    /** Refits the house's GPU BVH and lights in-place into a compact `WGRF` packet. */
    refitTraceScene() {
      if (typeof w.house_trace_scene_refit !== "function") return this.packTraceScene();
      const len = check(w.house_trace_scene_refit(this.handle));
      return new Uint8Array(w.memory.buffer, w.house_trace_scene_pack_ptr(this.handle), len).slice();
    }

    free() { check(w.house_free(this.handle)); }
  };
}
