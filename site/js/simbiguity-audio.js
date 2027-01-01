// simbiguity-audio.js — the `AcousticsBridge` wrapper reused by
// `./engines/audio.js`. Outside callers and demos load the bridge through
// `./engines/audio.js` (`loadAudio`).
//
// No bundler, no npm, no generated glue. The Rust side
// (crates/simbiguity-audio-wasm) does all the acoustics: reverberation
// times, how loud and how muffled the clock is where you stand, the room's
// impulse response, the click of a book on the floor, and the pictures.
// This file only wraps the exports and sets WebAudio node parameters from
// the numbers Rust hands back.

import { buildAcousticsWorldMethods, WORLD_EVENT } from "./simbiguity-audio-world.js";

export { WORLD_EVENT };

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

  /** Copies an encoded `AcousticLayout` `Float64Array` into the interactive plan. */
  loadLayout(layout) {
    const { w } = this;
    const len = layout.length;
    const ptr = w.audio_world_layout_buf(len);
    if (!ptr && len > 0) throw new AudioBridgeError(this.lastError());
    new Float64Array(w.memory.buffer, ptr, len).set(layout);
    return this.status(w.audio_load_layout(len));
  }

  /** Number of rooms in the active floor plan. */
  roomCount() { return this.w.audio_room_count(); }

  /** Number of interior doorway portals in the active floor plan. */
  portalCount() { return this.w.audio_portal_count(); }

  /** Opens or closes interior portal `portal` (`0` shut to `1` wide open). */
  setPortal(portal, open) { return this.status(this.w.audio_set_portal(portal >>> 0, open)); }

  /** Chooses the two room indices compared in the RT60 bar chart. */
  setCompareRooms(a, b) { return this.status(this.w.audio_set_compare_rooms(a >>> 0, b >>> 0)); }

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

  /** The dry click of a `mass` kg rigid body striking room `room`'s floor with normal `impulse` N·s. */
  impactImpulse(room, mass, impulse) { return this.samples(this.status(this.w.audio_impact_impulse(room, mass, impulse))); }

  /** Object `object` (0 key, 1 coin, 2 book, 3 ball) dropped from `height` m onto surface `surface` (0 oak, 1 slate, 2 rug). */
  contactDrop(object, surface, height) { return this.samples(this.status(this.w.audio_contact_drop(object, surface, height))); }

  /** A door latch clicking shut (or a ratchet pawl clicking over a tooth). */
  contactLatch() { return this.samples(this.status(this.w.audio_contact_latch())); }

  /** An anchor escapement ticking: steel pallet striking a brass escape-wheel tooth. */
  contactTick() { return this.samples(this.status(this.w.audio_contact_tick())); }

  /**
   * Hertz-contact strike of `striker` hitting `struck` (material ids from
   * `materials()`, or numeric indices) with effective `mass` kg, contact
   * `radius` m and closing `speed` m/s.
   */
  contactStrike(striker, struck, mass, radius, speed) {
    const resolve = (m) => (typeof m === "number" ? m : this.ids.indexOf(m));
    const a = resolve(striker);
    const b = resolve(struck);
    return this.samples(this.status(this.w.audio_contact_strike(a >>> 0, b >>> 0, mass, radius, speed)));
  }

  /** A book pushed across an oak table at `speed` m/s. */
  contactSlide(speed, seed) { return this.samples(this.status(this.w.audio_contact_slide(speed, seed))); }

  /** A steel ball let go in a walnut box tilted `tiltDeg`; returns its sound and where it ended (0 left … 1 right). */
  contactRoll(tiltDeg, seed) {
    const samples = this.samples(this.status(this.w.audio_contact_roll(tiltDeg, seed)));
    return { samples, end: this.w.audio_contact_roll_end() };
  }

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

Object.assign(AcousticsBridge.prototype, buildAcousticsWorldMethods(AudioBridgeError));
