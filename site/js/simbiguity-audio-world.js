// simbiguity-audio-world.js — World-soundscape WASM bridge methods shared onto
// `AcousticsBridge.prototype` (`crates/simbiguity-audio-wasm/src/world.rs`).

/** Layout of each event record `audio_world_step` writes (mirrors `world_event` in world.rs). */
export const WORLD_EVENT = Object.freeze({
  bank: 0,
  offsetSamples: 1,
  gain: 2,
  dry: 3,
  wet: 4,
  room: 5,
  cutoffHz: 6,
  delayL: 7,
  delayR: 8,
  lB0: 9,
  lB1: 10,
  lA1: 11,
  rB0: 12,
  rB1: 13,
  rA1: 14,
  kind: 15,
  stride: 16,
});

/** Unpacks `count` packed `WORLD_EVENT` records from WASM linear memory. */
export function unpackWorldEvents(buf, count) {
  const out = new Array(count);
  for (let i = 0; i < count; i++) {
    const o = i * WORLD_EVENT.stride;
    out[i] = {
      bank: Math.round(buf[o + WORLD_EVENT.bank]),
      offsetSamples: buf[o + WORLD_EVENT.offsetSamples],
      gain: buf[o + WORLD_EVENT.gain],
      dry: buf[o + WORLD_EVENT.dry],
      wet: buf[o + WORLD_EVENT.wet],
      room: Math.round(buf[o + WORLD_EVENT.room]),
      cutoffHz: buf[o + WORLD_EVENT.cutoffHz],
      delayL: buf[o + WORLD_EVENT.delayL],
      delayR: buf[o + WORLD_EVENT.delayR],
      lFeedforward: [buf[o + WORLD_EVENT.lB0], buf[o + WORLD_EVENT.lB1]],
      lFeedback: [1, buf[o + WORLD_EVENT.lA1]],
      rFeedforward: [buf[o + WORLD_EVENT.rB0], buf[o + WORLD_EVENT.rB1]],
      rFeedback: [1, buf[o + WORLD_EVENT.rA1]],
      kind: Math.round(buf[o + WORLD_EVENT.kind]),
    };
  }
  return out;
}

/** Builds the walkable-world soundscape methods mixed onto `AcousticsBridge.prototype`. */
export function buildAcousticsWorldMethods(AudioBridgeError) {
  return {
    /** Copies an encoded `AcousticLayout` `Float64Array` into audio WASM and builds banks & IRs. */
    worldLoad(layout, seed = 1) {
      const { w } = this;
      const len = layout.length;
      const ptr = w.audio_world_layout_buf(len);
      if (!ptr && len > 0) throw new AudioBridgeError(this.lastError());
      new Float64Array(w.memory.buffer, ptr, len).set(layout);
      return this.status(w.audio_world_load(len, seed >>> 0));
    },

    /** Steps the loaded world soundscape by one fixed 1/60 s step and returns its events. */
    worldStep(x, y, z, yawDeg, grounded, curtainSpeed = 0) {
      const { w } = this;
      const count = this.status(w.audio_world_step(x, y, z, yawDeg, grounded ? 1 : 0, curtainSpeed));
      if (count === 0) return [];
      const buf = new Float64Array(w.memory.buffer, w.audio_world_events_ptr(), count * WORLD_EVENT.stride);
      return unpackWorldEvents(buf, count);
    },

    /** Updates layout portal `index`'s opening (`0` shut to `1` wide open). */
    worldSetPortal(index, open) {
      return this.status(this.w.audio_world_set_portal(index >>> 0, open));
    },

    /** Copies every pre-built mono sample bank (`Float32Array[]`) out of audio WASM memory. */
    worldBanks() {
      const { w } = this;
      const count = w.audio_world_bank_count();
      const out = new Array(count);
      for (let i = 0; i < count; i++) {
        const len = this.status(w.audio_world_bank_len(i));
        out[i] = new Float32Array(w.memory.buffer, w.audio_world_bank_ptr(i), len).slice();
      }
      return out;
    },

    /** Copies every room's pre-built impulse response (`Float32Array[]`) out of audio WASM memory. */
    worldImpulseResponses() {
      const { w } = this;
      const count = w.audio_world_ir_count();
      const out = new Array(count);
      for (let i = 0; i < count; i++) {
        const len = this.status(w.audio_world_ir_len(i));
        out[i] = new Float32Array(w.memory.buffer, w.audio_world_ir_ptr(i), len).slice();
      }
      return out;
    },
  };
}
