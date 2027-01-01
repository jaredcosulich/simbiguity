// terrain-bridge.js — JS class wrapper for simbiguity-terrain-wasm
// (crates/simbiguity-terrain-wasm/src/lib.rs).

import { Bridge } from "./engines/bridge.js";

/** Preset numeric codes matching `preset_from_u32` in simbiguity-terrain-wasm. */
export const TERRAIN_PRESETS = Object.freeze({
  plateau: 0,
  mesa: 1,
  basin: 2,
  storm: 3,
});

/** Camera viewpoint codes matching `TerrainViewMode` in simbiguity-terrain-wasm. */
export const TERRAIN_VIEWS = Object.freeze({
  walk: 0,
  fly: 1,
});

/** Names the 18 slots of `terrain_readouts`. Pure. */
export function decodeTerrainReadouts(arr) {
  return {
    eye: { x: arr[0], y: arr[1], z: arr[2] },
    groundY: arr[3],
    hour: arr[4],
    sunElevationDeg: arr[5],
    turbidity: arr[6],
    transmittance10kmG: arr[7],
    transmittance4km: [arr[8], arr[9], arr[10]],
    clipmapRings: Math.round(arr[11]),
    clipmapVertices: Math.round(arr[12]),
    elapsedYears: arr[13],
    elapsedStormSeconds: arr[14],
    reliefMeters: arr[15],
    channelSteepnessKs: arr[16] ?? 0,
    expectedSteepnessUOverK: arr[17] ?? 0,
  };
}

/** Stateful wrapper over a `simbiguity-terrain-wasm` handle. */
export class TerrainWorld {
  constructor(bridgeOrExports, { preset = "plateau", seed = 42, size = 128 } = {}) {
    const bridge = bridgeOrExports instanceof Bridge
      ? bridgeOrExports
      : new Bridge(bridgeOrExports, "terrain");
    this.bridge = bridge;
    this.w = bridge.exports;
    const code = typeof preset === "number" ? preset : (TERRAIN_PRESETS[preset] ?? 0);
    const h = this.w.terrain_new_preset(code, BigInt(seed), size);
    if (!h) {
      throw new Error(this.bridge.lastError() || "terrain_new_preset failed");
    }
    this.handle = h;
    this.preset = preset;
    this.size = this.w.terrain_size(h);
  }

  _check(rc) {
    return this.bridge.check(rc);
  }

  /** Returns clipmap meshes (`[{ id, vertices, indices, surface }]`) to upload to WebGL2Executor. */
  meshes() {
    const w = this.w;
    const h = this.handle;
    const count = this._check(w.terrain_mesh_count(h));
    const out = [];
    for (let i = 0; i < count; i++) {
      const vlen = this._check(w.terrain_mesh_vertices_len(h, i));
      const ilen = this._check(w.terrain_mesh_indices_len(h, i));
      out.push({
        id: i,
        vertices: new Float32Array(w.memory.buffer, w.terrain_mesh_vertices_ptr(h, i), vlen).slice(),
        indices: new Uint32Array(w.memory.buffer, w.terrain_mesh_indices_ptr(h, i), ilen).slice(),
        surface: null,
      });
    }
    return out;
  }

  /** Steps geological stream-power + hillslope + talus erosion by `years`. */
  stepYears(years) { this._check(this.w.terrain_step(this.handle, years)); }

  /** Steps shallow-water virtual-pipe storm gully erosion by `seconds`. */
  stepStorm(seconds) { this._check(this.w.terrain_storm_step(this.handle, seconds)); }

  /** Sets uniform tectonic uplift rate (`m/yr`). */
  setUplift(uplift) { this._check(this.w.terrain_set_uplift(this.handle, uplift)); }

  /** Sets solar hour (`0..24`) and turbidity (`1.7..=10`). */
  setSky(hour, turbidity) { this._check(this.w.terrain_set_sky(this.handle, hour, turbidity)); }

  /** Switches camera viewpoint (`"walk"` or `"fly"`). */
  setView(view) { this._check(this.w.terrain_set_view(this.handle, TERRAIN_VIEWS[view] ?? 1)); }

  /** Toggles clipmap ring debug colours. */
  setDebugRings(on) { this._check(this.w.terrain_set_debug_rings(this.handle, on ? 1 : 0)); }

  /** Turns camera by `(dYawRad, dPitchRad)`. */
  look(dYawRad, dPitchRad) { this._check(this.w.terrain_look(this.handle, dYawRad, dPitchRad)); }

  /** Moves camera with `(forward, strafe)` over `dt` seconds. */
  move(forward, strafe, dt) { this._check(this.w.terrain_move(this.handle, forward, strafe, dt)); }

  /** Resets the terrain and overlook camera. */
  reset() { this._check(this.w.terrain_reset(this.handle)); }

  /** Cumulative geological years elapsed. */
  years() { return this.w.terrain_years(this.handle); }

  /** Cumulative storm-mode seconds elapsed. */
  stormSeconds() { return this.w.terrain_storm_seconds(this.handle); }

  /** Deterministic 64-bit FNV-1a hash of the exact `f64` heightfield. */
  hash() { return this.w.terrain_hash(this.handle); }

  /** Copies per-cell height, flow, water, sediment, layer, lake and river buffers. */
  fields() {
    const w = this.w;
    const h = this.handle;
    const n = this._check(w.terrain_heights_len(h));
    const buf = w.memory.buffer;
    return {
      size: this.size,
      heights: new Float32Array(buf, w.terrain_heights_ptr(h), n).slice(),
      flow: new Float32Array(buf, w.terrain_flow_ptr(h), n).slice(),
      water: new Float32Array(buf, w.terrain_water_ptr(h), n).slice(),
      sediment: new Float32Array(buf, w.terrain_sediment_ptr(h), n).slice(),
      layers: new Uint8Array(buf, w.terrain_layers_ptr(h), n).slice(),
      lakeMask: new Uint8Array(buf, w.terrain_lake_mask_ptr(h), n).slice(),
      riverMask: new Uint8Array(buf, w.terrain_river_mask_ptr(h), n).slice(),
    };
  }

  /** Encodes one clipmap frame into a `Uint32Array` command buffer. */
  frame(width, height) {
    const len = this._check(this.w.terrain_encode(this.handle, width, height));
    return new Uint32Array(this.w.memory.buffer, this.w.terrain_commands_ptr(this.handle), len).slice();
  }

  /** Reads and decodes the 18 live readout slots. */
  readouts() {
    const len = this._check(this.w.terrain_readouts(this.handle));
    return decodeTerrainReadouts(
      new Float64Array(this.w.memory.buffer, this.w.terrain_readouts_ptr(this.handle), len),
    );
  }

  /** Releases the WASM handle. */
  free() { this._check(this.w.terrain_free(this.handle)); }
}
