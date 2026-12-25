// simbiguity-soundscape-graph.js — Pure Web Audio node-graph helpers for
// `simbiguity-soundscape.js`. Zero acoustic arithmetic lives here: Rust supplies
// every sample bank, room impulse response, per-ear ITD delay, and Brown-Duda
// IIR coefficient pair.

/** Look-ahead scheduling latency in seconds (100 ms ahead of `ctx.currentTime`). */
export const SCHEDULE_LOOKAHEAD_S = 0.1;

/** Copies a mono `Float32Array` into a Web Audio `AudioBuffer` at `sampleRate`. */
export function createAudioBuffer(ctx, samples, sampleRate) {
  const buf = ctx.createBuffer(1, samples.length, sampleRate);
  buf.copyToChannel(samples, 0);
  return buf;
}

/**
 * Loads `layoutData` into `acoustics`, restores saved portal openings, and
 * allocates Web Audio `AudioBuffer`s for every sample bank and room convolver.
 */
export function buildSoundscapeResources(ctx, acoustics, layoutData, seed, portalState, prevConvolvers) {
  acoustics.worldLoad(layoutData, seed);
  for (const [idx, open] of portalState.entries()) {
    acoustics.worldSetPortal(idx, open);
  }
  const sampleRate = acoustics.sampleRate();
  const bankBuffers = acoustics.worldBanks().map((s) => createAudioBuffer(ctx, s, sampleRate));
  for (const conv of prevConvolvers) {
    conv.disconnect?.();
  }
  const convolvers = acoustics.worldImpulseResponses().map((ir) => {
    const conv = ctx.createConvolver();
    conv.buffer = createAudioBuffer(ctx, ir, sampleRate);
    conv.connect(ctx.destination);
    return conv;
  });
  return { sampleRate, bankBuffers, convolvers };
}

/**
 * Normalises a demo's readout object into plain numeric pose and cloth-speed
 * fields passed straight to `acoustics.worldStep`.
 */
export function normalizeSoundscapeReadouts(readouts) {
  return {
    x: readouts.x ?? readouts.eye?.x ?? 0,
    y: readouts.y ?? readouts.eye?.y ?? 1.6,
    z: readouts.z ?? readouts.eye?.z ?? 0,
    yawDeg: readouts.yawDeg ?? readouts.yaw ?? 0,
    grounded: readouts.grounded !== false,
    curtainSpeed: readouts.curtainSpeed ?? 0,
  };
}

/**
 * Schedules one Rust `SoundEvent` onto Web Audio:
 * `AudioBufferSourceNode -> [optional lowpass] -> outGain` feeding both the
 * per-ear binaural path (`IIRFilterNode -> DelayNode -> ChannelMergerNode`)
 * and the listener room's `ConvolverNode`.
 *
 * Returns `true` if a voice was scheduled, `false` if skipped.
 */
export function scheduleSoundEvent(ctx, ev, bankBuffers, convolvers, sampleRate, onEnded) {
  const buffer = bankBuffers[ev.bank];
  if (!buffer || ev.gain <= 0) return false;

  const startTime = ctx.currentTime + SCHEDULE_LOOKAHEAD_S + ev.offsetSamples / sampleRate;
  const src = ctx.createBufferSource();
  src.buffer = buffer;

  const outGain = ctx.createGain();
  outGain.gain.value = ev.gain;

  const nyquist = (ctx.sampleRate || sampleRate) * 0.5;
  if (ev.cutoffHz < 19999 && typeof ctx.createBiquadFilter === "function") {
    const lp = ctx.createBiquadFilter();
    lp.type = "lowpass";
    lp.frequency.value = Math.min(ev.cutoffHz, nyquist);
    src.connect(lp);
    lp.connect(outGain);
  } else {
    src.connect(outGain);
  }

  const dryGain = ctx.createGain();
  dryGain.gain.value = ev.dry;
  outGain.connect(dryGain);

  const merger = ctx.createChannelMerger(2);
  const lIir = ctx.createIIRFilter(ev.lFeedforward, ev.lFeedback);
  const lDelay = ctx.createDelay(0.05);
  lDelay.delayTime.value = ev.delayL;
  dryGain.connect(lIir);
  lIir.connect(lDelay);
  lDelay.connect(merger, 0, 0);

  const rIir = ctx.createIIRFilter(ev.rFeedforward, ev.rFeedback);
  const rDelay = ctx.createDelay(0.05);
  rDelay.delayTime.value = ev.delayR;
  dryGain.connect(rIir);
  rIir.connect(rDelay);
  rDelay.connect(merger, 0, 1);

  merger.connect(ctx.destination);

  const convolver = convolvers[ev.room];
  if (convolver && ev.wet > 0) {
    const wetGain = ctx.createGain();
    wetGain.gain.value = ev.wet;
    outGain.connect(wetGain);
    wetGain.connect(convolver);
  }

  src.onended = onEnded;
  src.start(startTime);
  return true;
}

/**
 * Binds `visibilitychange` on `doc` to suspend the `AudioContext` while hidden
 * and resume it on return. Returns an unsubscribe function.
 */
export function bindVisibilityPause(doc, getCtx, isEnabled) {
  if (!doc || typeof doc.addEventListener !== "function") return () => {};
  const listener = () => {
    const ctx = getCtx();
    if (!ctx || !isEnabled()) return;
    if (doc.visibilityState === "hidden") void ctx.suspend?.();
    else void ctx.resume?.();
  };
  doc.addEventListener("visibilitychange", listener);
  return () => {
    if (typeof doc.removeEventListener === "function") {
      doc.removeEventListener("visibilitychange", listener);
    }
  };
}
