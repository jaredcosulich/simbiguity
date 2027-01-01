// Everything the demo plays: pendulum escapement clock ticks, waves strings
// and organ pipes routed through the house acoustics, and rigid-body book
// drops onto the listener's room floor. The WebAudio context is only made on
// the first click (browsers refuse to start audio before one), and each room's
// reverb is rebuilt from the bridge whenever the rooms change.

import { gainFor, Mixer } from "../../../js/simbiguity-audio-mixer.js";
import { CLOCK_POLL_MS, playDropImpacts, startPendulumClockLoop } from "./sound-schedule.js";

export { CLOCK_POLL_MS };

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
    this.pendulumClock = null;
    this.tickSamples = null;
  }

  /** The mixer, made (with all rooms' reverbs) on first use. */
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

  /** Plays any dry simulation buffer through the house's room acoustics (`heard`). */
  playSpatial(samples, heard, gainScale = 1, when = undefined) {
    const { broadbandDb, direct, pan, cutoffHz, room } = heard;
    this.ensure().play(samples, {
      gain: gainFor(broadbandDb) * gainScale,
      direct,
      pan,
      cutoffHz,
      room,
      when,
    });
  }

  /** One tick of the escapement clock, as heard: level, pan, muffling and reverb from `heard`. */
  tick(heard) {
    let samples;
    if (typeof this.audio.contactTick === "function") {
      this.tickSamples ??= this.audio.contactTick();
      samples = this.tickSamples;
    } else {
      samples = this.audio.impact(0, 0.02, 0.02);
    }
    this.playSpatial(samples, heard, 4);
  }

  /** Plays a book drop in the listener's room (rigid-body impacts or 1 kg / 1 m fallback). */
  drop(heard, dropResult = null) {
    return playDropImpacts(this.ensure(), this.audio, heard, dropResult);
  }

  /** A contact sound played close up and dry, panned to `pan` (−1 left … 1 right). */
  dry(samples, pan) {
    this.ensure().play(samples, { gain: 1, direct: 1, pan, cutoffHz: 20000, room: 0 });
  }

  /** Stops the running clock (interval or physics pendulum escapement) if active. */
  stopClock() {
    if (this.ticking) {
      this.stop(this.ticking);
      this.ticking = null;
    }
    if (this.pendulumClock) {
      this.pendulumClock.free();
      this.pendulumClock = null;
    }
  }

  /** Whether the clock is currently running. */
  isClockRunning() {
    return this.ticking !== null;
  }

  /** Starts the clock (ticking now and every second) or stops it; returns whether it is now ticking. */
  toggleClock(heardNow) {
    if (this.ticking) {
      this.stopClock();
      return false;
    }
    this.tick(heardNow());
    this.ticking = this.every(() => this.tick(heardNow()), 1000);
    return true;
  }

  /**
   * Starts or stops the real `simbiguity-physics` seconds-pendulum escapement
   * clock. Every tick is driven strictly by `clock.step(dt).deltaTicks`.
   */
  async togglePhysicsClock(heardNow, simSources, onUpdate = null) {
    if (this.ticking) {
      this.stopClock();
      return false;
    }
    this.ensure();
    const clock = await simSources.createClock();
    this.pendulumClock = clock;
    this.ticking = startPendulumClockLoop({
      clock,
      every: this.every,
      isActive: () => this.pendulumClock === clock,
      onTick: (st) => {
        this.tick(heardNow());
        onUpdate?.(st);
      },
    });
    return true;
  }
}
