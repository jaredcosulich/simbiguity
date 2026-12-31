// Everything the demo plays: the clock ticking once a second and a book
// dropped where you stand. The WebAudio context is only made on the first
// click (browsers refuse to start audio before one), and each room's reverb
// is rebuilt from the bridge whenever the rooms change.

import { gainFor, Mixer } from "../../../js/simbiguity-audio-mixer.js";

/** Seeds for the two rooms' impulse responses, so the reverb is the same every visit. */
export const REVERB_SEEDS = Object.freeze([7, 8]);

export class SoundPlayer {
  /**
   * @param {object} audio the loaded AcousticsBridge
   * @param {{ makeContext?: () => AudioContext, every?: typeof setInterval, stop?: typeof clearInterval }} [env]
   */
  constructor(audio, env = {}) {
    this.audio = audio;
    this.makeContext = env.makeContext ?? (() => new AudioContext());
    this.every = env.every ?? setInterval;
    this.stop = env.stop ?? clearInterval;
    this.mixer = null;
    this.ticking = null;
  }

  /** The mixer, made (with both rooms' reverbs) on first use. */
  ensure() {
    if (!this.mixer) {
      this.mixer = new Mixer(this.makeContext(), this.audio.sampleRate());
      this.roomsChanged();
    }
    return this.mixer;
  }

  /** Rebuilds the reverbs after a room's size or materials change (if sound has started). */
  roomsChanged() {
    if (!this.mixer) return;
    const count = typeof this.audio.roomCount === "function" ? this.audio.roomCount() : REVERB_SEEDS.length;
    for (let room = 0; room < count; room++) {
      const seed = REVERB_SEEDS[room] ?? (7 + room);
      this.mixer.setReverb(room, this.audio.impulse(room, seed));
    }
  }

  /** One tick of the clock, as heard: level, pan, muffling and reverb from `heard`. */
  tick(heard) {
    const { broadbandDb, direct, pan, cutoffHz, room } = heard;
    this.ensure().play(this.audio.impact(0, 0.02, 0.02), { gain: gainFor(broadbandDb) * 4, direct, pan, cutoffHz, room });
  }

  /** A 1 kg book dropped from 1 m onto the floor of the listener's room. */
  drop(heard) {
    this.ensure().play(this.audio.impact(heard.room, 1.0, 1.0), { gain: 1, direct: 0.6, pan: 0, cutoffHz: 20000, room: heard.room });
  }

  /** A contact sound played close up and dry, panned to `pan` (−1 left … 1 right). */
  dry(samples, pan) {
    this.ensure().play(samples, { gain: 1, direct: 1, pan, cutoffHz: 20000, room: 0 });
  }

  /** Starts the clock (ticking now and every second) or stops it; returns whether it is now ticking. */
  toggleClock(heardNow) {
    if (this.ticking) {
      this.stop(this.ticking);
      this.ticking = null;
      return false;
    }
    this.tick(heardNow());
    this.ticking = this.every(() => this.tick(heardNow()), 1000);
    return true;
  }
}
