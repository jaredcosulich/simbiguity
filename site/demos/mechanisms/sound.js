// sound.js — Lazy, gesture-gated clockwork sound controller for the Mechanisms page.
//
// Plays escapement ticks and ratchet pawl clicks strictly from the physics
// engine's counter deltas (`clockTicks`, `ratchetClicks`) rather than an
// independent JS timer, so paused time is silent and changing the pendulum
// length changes the heard cadence automatically.

import { loadAudio as defaultLoadAudio } from "../../js/engines/audio.js";
import { Mixer } from "../../js/simbiguity-audio-mixer.js";

const DEFAULT_TICK_SPACING_S = 0.05;
const DEFAULT_CLICK_SPACING_S = 0.025;
const MAX_BURST = 32;

function defaultMakeContext() {
  const Ctor = globalThis.AudioContext || globalThis.webkitAudioContext;
  return new Ctor();
}

function readCount(value) {
  return Number.isFinite(value) ? Math.max(0, Math.round(value)) : 0;
}

/** Computes the inter-event spacing in seconds when multiple events arrive in one frame. */
export function burstSpacing(count, dt, preferredInterval, fallbackSpacing) {
  if (count <= 1) return 0;
  const hasDt = Number.isFinite(dt) && dt > 0;
  const hasInterval = Number.isFinite(preferredInterval) && preferredInterval > 0;
  if (hasDt && hasInterval) return Math.min(preferredInterval, dt / count);
  if (hasDt) return dt / count;
  if (hasInterval) return preferredInterval;
  return fallbackSpacing;
}

/**
 * Creates a lazy-loaded, gesture-gated sound controller for the Mechanisms page.
 *
 * No audio WASM is fetched and no `AudioContext` is constructed until `toggle()`
 * is called. Once enabled, `frame(dt)` compares the current `clockTicks` and
 * `ratchetClicks` readouts against the previous frame and schedules one
 * escapement tick or ratchet pawl click per counted event.
 *
 * @param {object} options
 * @param {() => object} options.getReadouts returns the current Mechanisms readouts
 * @param {(url: string | URL) => Promise<{ acoustics: object } | object>} [options.loadAudio]
 * @param {string | URL} [options.audioWasmUrl]
 * @param {() => AudioContext} [options.makeContext]
 * @param {() => boolean} [options.isPaused]
 */
export function createMechanismsSoundController({
  getReadouts,
  loadAudio = defaultLoadAudio,
  // preload:lazy — fetched only when the user clicks Sound
  audioWasmUrl = new URL("../../pkg/simbiguity_audio_wasm.wasm", import.meta.url),
  makeContext = defaultMakeContext,
  isPaused = () => false,
} = {}) {
  let enabled = false;
  let initPromise = null;
  let ctx = null;
  let mixer = null;
  let tickSamples = null;
  let latchSamples = null;
  let lastTicks = null;
  let lastClicks = null;
  let ticksPlayed = 0;
  let clicksPlayed = 0;

  function baseline(readouts = getReadouts?.()) {
    lastTicks = readCount(readouts?.clockTicks);
    lastClicks = readCount(readouts?.ratchetClicks);
  }

  async function ensureLoaded() {
    if (!ctx) ctx = makeContext();
    void ctx.resume?.();
    if (mixer) return;
    if (!initPromise) {
      initPromise = Promise.resolve(loadAudio(audioWasmUrl))
        .then((loaded) => {
          const acoustics = loaded?.acoustics ?? loaded;
          tickSamples = acoustics.contactTick();
          latchSamples = acoustics.contactLatch();
          mixer = new Mixer(ctx, acoustics.sampleRate());
        })
        .catch((err) => {
          initPromise = null;
          throw err;
        });
    }
    await initPromise;
  }

  function scheduleBurst(samples, count, step, pan, gain) {
    const clamped = Math.min(count, MAX_BURST);
    const base = Number.isFinite(ctx?.currentTime) ? ctx.currentTime : 0;
    for (let i = 0; i < clamped; i++) {
      const when = step > 0 ? base + i * step : undefined;
      mixer.play(samples, { gain, direct: 1, pan, cutoffHz: 20000, room: 0, when });
    }
    return clamped;
  }

  /** Toggles sound on or off; returns the new enabled state. */
  async function toggle() {
    if (enabled) {
      enabled = false;
      void ctx?.suspend?.();
      return false;
    }
    await ensureLoaded();
    baseline();
    enabled = true;
    return true;
  }

  /** Re-baselines counters after a preset jump so historical counts do not replay. */
  function sync(readouts) {
    baseline(readouts);
  }

  /**
   * Advances audio playback from the current frame's readout counters.
   * Silent when sound is off or the simulation is paused.
   */
  function frame(dt, paused = isPaused(), readouts = getReadouts?.()) {
    const ticks = readCount(readouts?.clockTicks);
    const clicks = readCount(readouts?.ratchetClicks);

    if (!enabled || !mixer || paused) {
      lastTicks = ticks;
      lastClicks = clicks;
      return { ticks: 0, clicks: 0 };
    }

    if (lastTicks === null) lastTicks = ticks;
    if (lastClicks === null) lastClicks = clicks;

    const deltaTicks = ticks >= lastTicks ? ticks - lastTicks : 0;
    const deltaClicks = clicks >= lastClicks ? clicks - lastClicks : 0;
    lastTicks = ticks;
    lastClicks = clicks;

    let playedTicks = 0;
    let playedClicks = 0;
    if (deltaTicks > 0) {
      const step = burstSpacing(deltaTicks, dt, readouts?.clockInterval, DEFAULT_TICK_SPACING_S);
      playedTicks = scheduleBurst(tickSamples, deltaTicks, step, 0.25, 0.9);
      ticksPlayed += playedTicks;
    }
    if (deltaClicks > 0) {
      const step = burstSpacing(deltaClicks, dt, 0, DEFAULT_CLICK_SPACING_S);
      playedClicks = scheduleBurst(latchSamples, deltaClicks, step, -0.15, 0.7);
      clicksPlayed += playedClicks;
    }
    return { ticks: playedTicks, clicks: playedClicks };
  }

  return {
    toggle,
    frame,
    sync,
    isEnabled: () => enabled,
    stats: () => ({ ticksPlayed, clicksPlayed }),
  };
}
