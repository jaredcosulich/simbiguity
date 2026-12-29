// sound.js — Lazy, gesture-gated sound controller for the Hands demo.
//
// Everything audible comes from `simbiguity_audio_wasm.wasm`: the steel
// marble rolling in the tilted wooden box (`contactRoll`) and the steel
// pin clicking home into the brass keyhole (`contactLatch`). This module
// fetches no audio WASM until the user clicks Sound, watches the physics
// readouts each frame, and plays each sound dry and panned via `Mixer`.

import { loadAudio as defaultLoadAudio } from "../../js/engines/audio.js";
import { Mixer } from "../../js/simbiguity-audio-mixer.js";

/** Marble speed threshold (cm/s) above which a roll triggers from rest. */
export const ROLL_SPEED_CM_S = 1.0;
/** How long the marble must stay still (s) before a new roll can trigger. */
export const ROLL_REARM_SECONDS = 0.5;
/** Maximum puzzle-box tilt (degrees) accepted by `contactRoll`. */
export const MAX_TILT_DEG = 45;
/** Half-travel of the marble inside the puzzle box (cm), mapping to ±1 pan. */
export const BOX_HALF_TRAVEL_CM = 13.6;
/** Surface grain seed passed to `contactRoll`, matching the Acoustics demo. */
export const GRAIN_SEED = 11;

// preload:lazy — fetched only when the user clicks Sound
const DEFAULT_AUDIO_WASM_URL = new URL("../../pkg/simbiguity_audio_wasm.wasm", import.meta.url);

function clamp(x, lo, hi) {
  return Math.max(lo, Math.min(hi, x));
}

/** Clamps puzzle-box tilt to the `contactRoll` domain (−45° … +45°). */
export function clampTiltDeg(tiltDeg) {
  const value = Number(tiltDeg);
  return Number.isFinite(value) ? clamp(value, -MAX_TILT_DEG, MAX_TILT_DEG) : 0;
}

/** Maps the marble's position along the box (`marble` readout, cm) to stereo pan (−1 … +1). */
export function panFromMarble(marbleCm) {
  const value = Number(marbleCm);
  return Number.isFinite(value) ? clamp(value / BOX_HALF_TRAVEL_CM, -1, 1) : 0;
}

/**
 * Creates the lazy, gesture-gated sound controller for the Hands demo.
 *
 * @param {object} options
 * @param {() => { time?: number, marble?: number, pin?: number, boxTilt?: number, marbleSpeed?: number }} options.getReadouts
 * @param {(url: string | URL) => Promise<{ acoustics: object } | object>} [options.loadAudio]
 * @param {() => AudioContext} [options.makeContext]
 * @param {string | URL} [options.audioWasmUrl]
 * @param {number} [options.seed]
 */
export function createHandsSoundController({
  getReadouts,
  loadAudio = defaultLoadAudio,
  makeContext = () => new (globalThis.AudioContext || globalThis.webkitAudioContext)(),
  audioWasmUrl = DEFAULT_AUDIO_WASM_URL,
  seed = GRAIN_SEED,
}) {
  let enabled = false;
  let desiredEnabled = false;
  let initPromise = null;
  let ctx = null;
  let acoustics = null;
  let mixer = null;

  let rollArmed = true;
  let stillSeconds = 0;
  let pinSeated = false;
  let lastTime = null;

  function playDry(samples, pan) {
    mixer.play(samples, { gain: 1, direct: 1, pan, cutoffHz: 20000, room: 0 });
  }

  async function ensureLoaded() {
    if (!ctx) ctx = makeContext();
    void ctx.resume?.();
    if (!acoustics) {
      if (!initPromise) {
        initPromise = Promise.resolve(loadAudio(audioWasmUrl))
          .then((loaded) => {
            acoustics = loaded?.acoustics ?? loaded;
            mixer = new Mixer(ctx, acoustics.sampleRate());
          })
          .catch((err) => {
            initPromise = null;
            throw err;
          });
      }
      await initPromise;
    }
  }

  /** Turns sound on (loading the audio bridge on first click) or off. */
  async function toggle() {
    if (desiredEnabled) {
      desiredEnabled = false;
      enabled = false;
      return false;
    }
    desiredEnabled = true;
    await ensureLoaded();
    if (!desiredEnabled) return false;
    enabled = true;
    return true;
  }

  /**
   * Checks the latest readouts and plays a roll or latch click when a
   * motion starts. No-op while Sound is off.
   * @param {number} [dt] optional elapsed seconds (falls back to `readouts.time` delta)
   */
  function frame(dt) {
    if (!enabled || !acoustics || !mixer) return;
    const r = getReadouts();
    if (!r) return;

    const hasTime = typeof r.time === "number" && Number.isFinite(r.time);
    let stepDt = 0;
    if (typeof dt === "number" && Number.isFinite(dt) && dt >= 0) {
      stepDt = dt;
    } else if (hasTime) {
      if (lastTime !== null && r.time >= lastTime) {
        stepDt = r.time - lastTime;
      } else if (lastTime !== null && r.time < lastTime) {
        // A preset restarted the room from an earlier timestamp.
        rollArmed = true;
        stillSeconds = 0;
        pinSeated = false;
      }
    }
    if (hasTime) lastTime = r.time;

    const speed = Number(r.marbleSpeed) || 0;
    if (speed > ROLL_SPEED_CM_S) {
      stillSeconds = 0;
      if (rollArmed) {
        rollArmed = false;
        const { samples } = acoustics.contactRoll(clampTiltDeg(r.boxTilt), seed);
        playDry(samples, panFromMarble(r.marble));
      }
    } else if (!rollArmed) {
      stillSeconds += stepDt;
      if (stillSeconds >= ROLL_REARM_SECONDS) {
        rollArmed = true;
        stillSeconds = 0;
      }
    }

    const seated = (Number(r.pin) || 0) > 0;
    if (seated && !pinSeated) {
      pinSeated = true;
      playDry(acoustics.contactLatch(), 0);
    } else if (!seated) {
      pinSeated = false;
    }
  }

  return {
    toggle,
    frame,
    isEnabled: () => enabled,
  };
}
