// paddock-worker.js — worker-mode paddock rebuild, soft-change dispatch,
// single-step helper, and display-rate interpolated frame loop for the 3D
// Gaits paddock viewport.

import { startFrameLoop } from "../../js/frame-pacer.js";
import { canvasSize } from "../circuit-3d/pointer.js";

/** Measures the backing-store pixel dimensions of a paddock canvas entry. */
export function paddockEntrySize(entry) {
  return entry
    ? canvasSize(entry.canvas.clientWidth || 960, entry.canvas.clientHeight || 410, entry.backingScale)
    : [960, 410];
}

/** Builds and initializes a worker-backed 3D paddock scene for `panel`. */
export async function rebuildWorkerPaddock({ api, entry, panel, state, warmup, onPassiveState }) {
  const [width, height] = paddockEntrySize(entry);
  const sim = api.paddock({ species: panel, terrain: state.terrain, seed: state.seed });
  const snap = await sim.init({
    speed: state.speed,
    gait: state.gait,
    follow: state.follow !== false,
    cam: state.cam ?? "side",
    warmup,
    width,
    height,
  });
  const unsub = sim.onState((item) => onPassiveState(item));
  return { sim, snap, unsub };
}

/** Routes a soft parameter/camera change to a worker-backed paddock scene. */
export function applyWorkerPaddockSoftChange({ active, entry, state, opts, playing, drawActive }) {
  const [width, height] = paddockEntrySize(entry);
  const patch = {
    speed: state.speed,
    gait: state.gait,
    terrain: opts.terrainChanged ? state.terrain : undefined,
    follow: opts.followChanged ? state.follow !== false : undefined,
    cam: opts.camChanged ? (state.cam ?? "side") : undefined,
    width,
    height,
  };
  if (playing) {
    active.sendInput({ ...patch, slowmo: Boolean(state.slowmo) }, { encode: false });
    return;
  }
  void active.update({
    ...patch,
    advanceSec: (!opts.camChanged && !opts.followChanged) ? 0.9 : 0,
  }).then((snap) => drawActive(snap.commands, snap.readouts));
}

/** Advances a worker-backed paddock scene by one explicit step. */
export async function stepWorkerPaddock({ active, entry, state, elapsedSec, drawActive }) {
  const scale = state.slowmo ? 0.25 : 1.0;
  const [width, height] = paddockEntrySize(entry);
  const snap = await active.advance(elapsedSec * scale, {
    speed: state.speed,
    gait: state.gait,
    width,
    height,
  });
  await drawActive(snap.commands, snap.readouts);
}

/**
 * Starts the display-rate interpolated frame loop paired with the worker's
 * autonomous fixed-step paddock loop.
 */
export function startWorkerPaddockLoop({
  active,
  activePanel,
  entry,
  state,
  pacer,
  syncResources,
  syncReadouts,
  isPlaying,
  isDrawInFlight,
  setDrawInFlight,
}) {
  const [width, height] = paddockEntrySize(entry);
  let lastRenderedSeq = -1;
  let lastHudSeq = -1;
  let lastAlpha = 1;

  active.sendInput(
    { speed: state.speed, gait: state.gait, slowmo: Boolean(state.slowmo), width, height },
    { encode: false },
  );
  const loop = startFrameLoop((_dt, _scale, timing) => {
    if (!isPlaying() || !active?.isWorker) return false;
    const sample = active.sample(performance.now(), { interpolate: true });
    if (!sample?.commands?.length) return false;
    if (sample.seq === lastRenderedSeq && Math.abs(sample.alpha - lastAlpha) <= 0.01) return false;
    if (sample.curr?.stepMs > 0) timing.stepMs = sample.curr.stepMs;
    if (sample.curr?.encodeMs > 0) timing.encodeMs = sample.curr.encodeMs;
    if (isDrawInFlight()) return false;
    lastRenderedSeq = sample.seq;
    lastAlpha = sample.alpha;
    syncResources(entry, active);
    setDrawInFlight(true);
    void entry.exec.executePaced(sample.commands).finally(() => setDrawInFlight(false));
    if (sample.seq !== lastHudSeq && sample.curr?.readouts) {
      lastHudSeq = sample.seq;
      const snap = sample.curr.readouts;
      setTimeout(() => syncReadouts(activePanel, snap), 0);
    }
    return true;
  }, pacer);

  void active.startLoop({
    intervalMs: 1000 / 60,
    loopArgs: { dt: 1 / 60, width, height },
    immediate: true,
  });
  return loop;
}
