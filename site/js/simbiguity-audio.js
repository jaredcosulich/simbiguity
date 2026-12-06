// simbiguity-audio.js — the JavaScript side of the audio WASM bridge.
//
// No bundler, no npm, no generated glue. The Rust side
// (crates/simbiguity-audio-wasm) does all the acoustics: reverberation
// times, how loud and how muffled the clock is where you stand, the room's
// impulse response, the click of a book on the floor, and the pictures.
// This file only wraps the exports and sets WebAudio node parameters from
// the numbers Rust hands back.

/** Thrown when the bridge refuses a call; `message` is the engine's reason. */
export class AudioBridgeError extends Error {
  constructor(message) {
    super(message);
    this.name = "AudioBridgeError";
  }
}

/** The octave bands every per-band number is given at, Hz. */
export const BANDS_HZ = Object.freeze([125, 250, 500, 1000, 2000, 4000]);

/** Layout of the array `audio_hear` fills (mirrors `heard` in the bridge). */
const HEARD = Object.freeze({ broadband: 0, direct: 1, pan: 2, cutoff: 3, fromX: 4, fromY: 5, levels: 6, rt60: 12, room: 18, len: 19 });

/**
 * Fetches and instantiates the audio bridge.
 * @param {string | URL} url where simbiguity_audio_wasm.wasm is served
 */
export async function loadAudio(url) {
  const bytes = await (await fetch(url)).arrayBuffer();
  const { instance } = await WebAssembly.instantiate(bytes, {});
  return new AcousticsBridge(instance.exports);
}

/** The loaded bridge: one hall (room 0), one library (room 1), a door, a clock and a listener. */
export class AcousticsBridge {
  constructor(w) {
    this.w = w;
    this.utf8 = new TextDecoder();
    this.ids = [];
    for (let i = 0; i < w.audio_material_count(); i++) {
      this.ids.push(this.utf8.decode(new Uint8Array(w.memory.buffer, w.audio_material_id_ptr(i), w.audio_material_id_len(i))));
    }
  }

  lastError() {
    const { w } = this;
    return this.utf8.decode(new Uint8Array(w.memory.buffer, w.audio_last_error_ptr(), w.audio_last_error_len()));
  }

  status(code) {
    if (code < 0) throw new AudioBridgeError(this.lastError());
    return code;
  }

  /** Material ids a surface can be made of. */
  materials() { return this.ids; }

  setRoom(room, { length, width, height, floor, walls, ceiling }) {
    const ix = (id) => this.ids.indexOf(id);
    return this.status(this.w.audio_set_room(room, length, width, height, ix(floor), ix(walls), ix(ceiling)));
  }

  setDoor(open) { return this.status(this.w.audio_set_door(open)); }
  setListener(x, y, facing) { return this.status(this.w.audio_set_listener(x, y, facing)); }
  setSource(x, y, powerDb) { return this.status(this.w.audio_set_source(x, y, powerDb)); }

  /** What the listener hears of the clock, as plain numbers. */
  hear() {
    this.status(this.w.audio_hear());
    const a = new Float64Array(this.w.memory.buffer, this.w.audio_heard_ptr(), HEARD.len);
    return {
      broadbandDb: a[HEARD.broadband],
      direct: a[HEARD.direct],
      pan: a[HEARD.pan],
      cutoffHz: a[HEARD.cutoff],
      from: [a[HEARD.fromX], a[HEARD.fromY]],
      levels: Array.from(a.subarray(HEARD.levels, HEARD.levels + 6)),
      rt60: Array.from(a.subarray(HEARD.rt60, HEARD.rt60 + 6)),
      room: a[HEARD.room],
    };
  }

  rt60(room, band, eyring = false) { return this.w.audio_rt60(room, band, eyring ? 1 : 0); }
  sampleRate() { return this.w.audio_sample_rate(); }

  samples(count) {
    return new Float32Array(this.w.memory.buffer, this.w.audio_samples_ptr(), count).slice();
  }

  /** Room `room`'s impulse response (for a ConvolverNode). */
  impulse(room, seed) { return this.samples(this.status(this.w.audio_impulse(room, seed))); }

  /** The dry click of `mass` kg dropped from `height` m onto room `room`'s floor. */
  impact(room, mass, height) { return this.samples(this.status(this.w.audio_impact(room, mass, height))); }

  blit(canvas) {
    const { w } = this;
    const width = w.audio_image_width();
    const height = w.audio_image_height();
    const bytes = new Uint8ClampedArray(w.memory.buffer, w.audio_image_ptr(), width * height * 4).slice();
    canvas.getContext("2d").putImageData(new ImageData(bytes, width, height), 0, 0);
  }

  renderPlan(canvas) {
    this.status(this.w.audio_render_plan(canvas.width, canvas.height));
    this.blit(canvas);
  }

  /** Draws both rooms' RT60 bars; returns the chart's top in seconds. */
  renderRt60(canvas) {
    const top = this.status(this.w.audio_render_rt60(canvas.width, canvas.height));
    this.blit(canvas);
    return top;
  }
}
