// simbiguity-soundscape.js — Thin Web Audio executor for the Rust soundscape
// command buffer (`crates/simbiguity-audio-wasm/src/world.rs`).
//
// JavaScript lazily fetches `simbiguity_audio_wasm.wasm` on the first Sound
// button click, wires `AudioBufferSourceNode -> IIRFilterNode/DelayNode ->
// ChannelMergerNode` + room `ConvolverNode` via `simbiguity-soundscape-graph.js`,
// and schedules `currentTime + 0.1 + offset`.

import {
  bindVisibilityPause,
  buildSoundscapeResources,
  normalizeSoundscapeReadouts,
  SCHEDULE_LOOKAHEAD_S,
  scheduleSoundEvent,
} from "./simbiguity-soundscape-graph.js";

export { SCHEDULE_LOOKAHEAD_S };

/** Fixed simulation step duration matching `simbiguity_audio::STEP_DT` (1/60 s). */
export const SOUNDSCAPE_STEP_S = 1 / 60;

/** Hard cap on simultaneously active Web Audio voices (mirrors `MAX_VOICES` in Rust). */
export const MAX_SOUNDSCAPE_VOICES = 16;

const MAX_STEPS_PER_FRAME = 4;

/**
 * Creates a lazy-loaded, gesture-gated soundscape executor for a walkable demo.
 *
 * No audio WASM is fetched and no `AudioContext` is constructed until
 * `enable()` is called from a user click handler.
 *
 * @param {object} options
 * @param {(url: string | URL) => Promise<{ acoustics: object } | object>} options.loadAudio
 * @param {string | URL} [options.audioWasmUrl]
 * @param {Float64Array | null} [options.layout]
 * @param {() => Float64Array | Promise<Float64Array>} [options.getLayout]
 * @param {number} [options.seed]
 * @param {() => AudioContext} [options.makeContext]
 * @param {Document | null} [options.doc]
 * @param {() => number} [options.now]
 */
export function createSoundscape({
  loadAudio,
  // preload:lazy — fetched only when the user clicks the Sound button
  audioWasmUrl = new URL("../pkg/simbiguity_audio_wasm.wasm", import.meta.url),
  layout = null,
  getLayout = null,
  seed = 1,
  makeContext = null,
  doc = typeof document !== "undefined" ? document : null,
  now = () => performance.now(),
}) {
  let enabled = false;
  let initPromise = null;
  let ctx = null;
  let acoustics = null;
  let sampleRate = 44100;
  let bankBuffers = [];
  let convolvers = [];
  let accumS = 0;
  let lastMs = null;
  let activeVoices = 0;
  let unbindVisibility = null;
  const portalState = new Map();
  const telemetry = { eventsPlayed: 0, footsteps: 0, ticks: 0, rustles: 0, lastEvent: null };

  function loadResources(layoutData) {
    const res = buildSoundscapeResources(ctx, acoustics, layoutData, seed, portalState, convolvers);
    sampleRate = res.sampleRate;
    bankBuffers = res.bankBuffers;
    convolvers = res.convolvers;
  }

  function playEvent(ev) {
    if (activeVoices >= MAX_SOUNDSCAPE_VOICES) return false;
    const scheduled = scheduleSoundEvent(ctx, ev, bankBuffers, convolvers, sampleRate, () => {
      activeVoices = Math.max(0, activeVoices - 1);
    });
    if (!scheduled) return false;
    activeVoices += 1;
    telemetry.eventsPlayed += 1;
    if (ev.kind === 0) telemetry.footsteps += 1;
    else if (ev.kind === 1) telemetry.ticks += 1;
    else if (ev.kind === 2) telemetry.rustles += 1;
    telemetry.lastEvent = ev;
    return true;
  }

  async function enable() {
    if (!ctx) {
      const Ctor = makeContext ?? (() => new (globalThis.AudioContext || globalThis.webkitAudioContext)());
      ctx = Ctor();
    }
    void ctx.resume?.();
    if (!unbindVisibility) unbindVisibility = bindVisibilityPause(doc, () => ctx, () => enabled);

    if (!acoustics) {
      if (!initPromise) {
        initPromise = (async () => {
          const [loaded, layoutData] = await Promise.all([
            loadAudio(audioWasmUrl),
            layout ? Promise.resolve(layout) : Promise.resolve(getLayout?.()),
          ]);
          acoustics = loaded.acoustics ?? loaded;
          if (!layoutData || layoutData.length === 0) {
            throw new Error("soundscape requires a non-empty acoustic layout");
          }
          loadResources(layoutData);
        })().catch((err) => {
          initPromise = null;
          throw err;
        });
      }
      await initPromise;
    }

    enabled = true;
    lastMs = now();
    accumS = 0;
    return true;
  }

  function disable() {
    enabled = false;
    lastMs = null;
    accumS = 0;
    void ctx?.suspend?.();
    return false;
  }

  async function toggle() { return enabled ? disable() : enable(); }

  function setPortal(index, open) {
    portalState.set(index, open);
    if (acoustics) acoustics.worldSetPortal(index, open);
  }

  function setLayout(nextLayout) {
    layout = nextLayout;
    if (acoustics && ctx && nextLayout && nextLayout.length > 0) loadResources(nextLayout);
  }

  function frame(readouts, dtS = null) {
    if (!enabled || !acoustics || !ctx || !readouts) return 0;
    let dt = dtS;
    if (dt === null || dt === undefined) {
      const t = now();
      dt = lastMs === null ? SOUNDSCAPE_STEP_S : Math.max(0, (t - lastMs) / 1000);
      lastMs = t;
    }
    accumS += Math.min(0.1, Math.max(0, dt));
    let played = 0;
    let steps = 0;
    const p = normalizeSoundscapeReadouts(readouts);
    while (accumS + 1e-9 >= SOUNDSCAPE_STEP_S && steps < MAX_STEPS_PER_FRAME) {
      accumS = Math.max(0, accumS - SOUNDSCAPE_STEP_S);
      steps += 1;
      for (const ev of acoustics.worldStep(p.x, p.y, p.z, p.yawDeg, p.grounded, p.curtainSpeed)) {
        if (playEvent(ev)) played += 1;
      }
    }
    return played;
  }

  function dispose() {
    enabled = false;
    unbindVisibility?.();
    unbindVisibility = null;
    for (const conv of convolvers) conv.disconnect?.();
    convolvers = [];
    void ctx?.close?.();
    ctx = null;
  }

  return {
    enable,
    disable,
    toggle,
    setPortal,
    setLayout,
    frame,
    dispose,
    isEnabled: () => enabled,
    activeVoices: () => activeVoices,
    stats: () => ({ ...telemetry }),
    context: () => ctx,
  };
}
