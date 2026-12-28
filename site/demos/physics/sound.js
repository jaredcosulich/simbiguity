// sound.js — Lazy, gesture-gated impact sound controller for the Physics page.
//
// Steel balls on an oak floor: every impact comes from `world.impacts()`,
// capped to the 8 strongest per frame, synthesized by `acoustics.contactStrike`
// from the ball's size, mass, material and measured closing speed, and panned
// across the view by x. Loudness follows impulse inside the strike itself.

import { loadAudio as defaultLoadAudio } from "../../js/engines/audio.js";
import { Mixer } from "../../js/simbiguity-audio-mixer.js";

/** Maximum number of strike voices started in one animation frame. */
export const MAX_VOICES_PER_FRAME = 8;

/** Impact kind codes mirrored from `simbiguity_physics::ImpactKind`. */
export const IMPACT_KIND = Object.freeze({
  BALL_BALL: 0,
  BALL_FLOOR: 1,
});

const BALL_MASS_KG = 1.0;
const BALL_RADIUS_M = 0.1;
const STAGGER_S = 0.004;

function defaultMakeContext() {
  const Ctor = globalThis.AudioContext || globalThis.webkitAudioContext;
  return new Ctor();
}

/** Maps a world x-coordinate to stereo pan in `[-1, 1]` for the active preset. */
export function panForImpact(x, preset) {
  if (!Number.isFinite(x)) return 0;
  let center = 0;
  let halfSpan = 5.0;
  if (preset === "cradle") {
    center = 0.4;
    halfSpan = 0.5;
  } else if (preset === "ball_pit") {
    center = 0;
    halfSpan = 9.0;
  }
  const normalized = (x - center) / halfSpan;
  return Math.max(-1, Math.min(1, normalized));
}

/**
 * Picks up to `maxVoices` strongest impacts from `impacts` (loudest impulse
 * first, ignoring invalid or non-positive speeds/impulses).
 */
export function selectLoudestImpacts(impacts, maxVoices = MAX_VOICES_PER_FRAME) {
  if (!Array.isArray(impacts) || impacts.length === 0 || maxVoices <= 0) return [];
  const valid = impacts.filter(
    (imp) =>
      imp &&
      Number.isFinite(imp.impulse) &&
      imp.impulse > 0 &&
      Number.isFinite(imp.speed) &&
      imp.speed > 0,
  );
  valid.sort((a, b) => b.impulse - a.impulse);
  return valid.slice(0, maxVoices);
}

/**
 * Creates a lazy-loaded, gesture-gated sound controller for the Physics page.
 *
 * No audio WASM is fetched and no `AudioContext` is created until `toggle()`
 * is called. While off, `onImpacts()` does nothing.
 *
 * @param {object} [options]
 * @param {(url: string | URL) => Promise<{ acoustics: object } | object>} [options.loadAudio]
 * @param {string | URL} [options.audioWasmUrl]
 * @param {() => AudioContext} [options.makeContext]
 * @param {(ctx: AudioContext, sampleRate: number) => { play: Function }} [options.makeMixer]
 * @param {number} [options.maxVoices]
 */
export function createPhysicsSoundController({
  loadAudio = defaultLoadAudio,
  // preload:lazy — fetched only when the user clicks Sound
  audioWasmUrl = new URL("../../pkg/simbiguity_audio_wasm.wasm", import.meta.url),
  makeContext = defaultMakeContext,
  makeMixer = (ctx, sr) => new Mixer(ctx, sr),
  maxVoices = MAX_VOICES_PER_FRAME,
} = {}) {
  let enabled = false;
  let initPromise = null;
  let ctx = null;
  let acoustics = null;
  let mixer = null;
  let voicesPlayed = 0;

  async function ensureLoaded() {
    if (!ctx) ctx = makeContext();
    void ctx.resume?.();
    if (mixer && acoustics) return;
    if (!initPromise) {
      initPromise = Promise.resolve(loadAudio(audioWasmUrl))
        .then((loaded) => {
          acoustics = loaded?.acoustics ?? loaded;
          mixer = makeMixer(ctx, acoustics.sampleRate());
        })
        .catch((err) => {
          initPromise = null;
          throw err;
        });
    }
    await initPromise;
  }

  /** Toggles sound on or off; returns the new enabled state. */
  async function toggle() {
    if (enabled) {
      enabled = false;
      void ctx?.suspend?.();
      return false;
    }
    await ensureLoaded();
    enabled = true;
    return true;
  }

  /**
   * Plays up to `maxVoices` strongest impacts for the current animation frame,
   * panned by x across the view. Silent when sound is off.
   */
  function onImpacts(impacts, preset = "") {
    if (!enabled || !mixer || !acoustics) return 0;
    const picked = selectLoudestImpacts(impacts, maxVoices);
    if (picked.length === 0) return 0;

    const base = Number.isFinite(ctx?.currentTime) ? ctx.currentTime : null;
    let played = 0;
    for (let i = 0; i < picked.length; i++) {
      const imp = picked[i];
      const isFloor = imp.kind === IMPACT_KIND.BALL_FLOOR;
      const struck = isFloor ? "oak" : "steel";
      const effectiveMass = isFloor ? BALL_MASS_KG : BALL_MASS_KG * 0.5;
      const samples = acoustics.contactStrike(
        "steel",
        struck,
        effectiveMass,
        BALL_RADIUS_M,
        imp.speed,
      );
      const pan = panForImpact(imp.x, preset);
      const when = base !== null && picked.length > 1 ? base + i * STAGGER_S : undefined;
      mixer.play(samples, { gain: 1, direct: 1, pan, cutoffHz: 20000, room: 0, when });
      played++;
    }
    voicesPlayed += played;
    return played;
  }

  return {
    toggle,
    onImpacts,
    isEnabled: () => enabled,
    stats: () => ({ voicesPlayed }),
  };
}
