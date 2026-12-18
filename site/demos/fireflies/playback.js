// playback.js — GPU resource sync, paced frame submission, and worker/main-thread
// animation loop management for the 3D Firefly Meadow demo.

import { startFrameLoop } from "../../js/frame-pacer.js";

/**
 * Coordinates GPU mesh/texture sync, paced WebGL2 frame draws, and live
 * playback loops (interpolated worker mode or main-thread rAF) for Fireflies.
 */
export function createFirefliesPlayback({
  pacer,
  getSim,
  getExec,
  getState,
  measureCanvas,
  drawHudFromReadouts,
}) {
  let uploadedMeshVersion = -1;
  let uploadedTextures = false;
  let rafId = 0;
  let frameLoop = null;
  let lastFrameMs = 0;
  let drawInFlight = false;
  let drawQueued = false;
  let lastRenderedSeq = -1;
  let lastHudSeq = -1;
  let lastAlpha = 1;

  function resetUploads() {
    uploadedMeshVersion = -1;
    uploadedTextures = false;
  }

  function syncSceneResources() {
    const sim = getSim();
    const exec = getExec();
    if (!sim || !exec) return;
    if (sim.isWorker) {
      sim.flushGpuAssets(exec);
      return;
    }
    const ver = sim.meshVersion();
    if (ver !== uploadedMeshVersion) {
      for (const m of sim.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
      uploadedMeshVersion = ver;
    }
    if (!uploadedTextures) {
      for (const t of sim.textures()) exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
      uploadedTextures = true;
    }
  }

  async function drawFrame(overrideCmds = null, overrideReadouts = null) {
    const sim = getSim();
    const exec = getExec();
    if (!sim || !exec) return;
    if (drawInFlight) { drawQueued = true; return; }
    drawInFlight = true;
    try {
      do {
        drawQueued = false;
        const activeSim = getSim();
        const activeExec = getExec();
        if (!activeSim || !activeExec) return;
        const [w, h] = measureCanvas();
        syncSceneResources();
        let words = overrideCmds;
        if (!words) {
          if (activeSim.isWorker) {
            words = activeSim.frame();
            if (!words || words.length === 0) {
              await activeSim.encode(w, h);
              syncSceneResources();
              words = activeSim.frame();
            }
          } else {
            words = activeSim.frame(w, h);
          }
        }
        if (words && words.length > 0) await activeExec.executePaced(words);
        if (!getSim()) return;
        drawHudFromReadouts(overrideReadouts ?? activeSim.readouts());
        overrideCmds = null;
        overrideReadouts = null;
      } while (drawQueued && getSim() && getExec());
    } finally {
      drawInFlight = false;
    }
  }

  function stopLoop() {
    if (rafId) { cancelAnimationFrame(rafId); rafId = 0; }
    if (frameLoop) { frameLoop.stop(); frameLoop = null; }
    const sim = getSim();
    if (sim?.isWorker) void sim.stopLoop().catch(() => {});
    lastFrameMs = 0;
  }

  function startLoop() {
    stopLoop();
    const sim = getSim();
    const exec = getExec();
    if (sim?.isWorker) {
      const [width, height] = measureCanvas();
      lastRenderedSeq = -1;
      lastHudSeq = -1;
      lastAlpha = 1;
      frameLoop = startFrameLoop((_dt, _scale, timing) => {
        const curSim = getSim();
        const state = getState();
        if (!state.play || !curSim?.isWorker) return false;
        const sample = curSim.sample(performance.now(), { interpolate: true });
        if (!sample?.commands?.length) return false;
        if (sample.seq === lastRenderedSeq && Math.abs(sample.alpha - lastAlpha) <= 0.01) return false;
        if (sample.curr?.stepMs > 0) timing.stepMs = sample.curr.stepMs;
        if (sample.curr?.encodeMs > 0) timing.encodeMs = sample.curr.encodeMs;
        if (drawInFlight) return false;
        lastRenderedSeq = sample.seq;
        lastAlpha = sample.alpha;
        syncSceneResources();
        drawInFlight = true;
        void exec.executePaced(sample.commands).finally(() => { drawInFlight = false; });
        if (sample.seq !== lastHudSeq && sample.curr?.readouts) {
          lastHudSeq = sample.seq;
          const raw = sample.curr.readouts;
          state.t = raw.time;
          setTimeout(() => drawHudFromReadouts(raw), 0);
        }
        return true;
      }, pacer);
      void sim.startLoop({
        intervalMs: 1000 / 60,
        loopArgs: { dt: 1 / 60, width, height },
        immediate: true,
      });
      return;
    }
    const tick = async (nowMs) => {
      const curSim = getSim();
      const state = getState();
      if (!state.play || !curSim) return;
      const dt = lastFrameMs > 0 ? Math.min(0.05, Math.max(0.008, (nowMs - lastFrameMs) / 1000)) : 1 / 60;
      lastFrameMs = nowMs;
      curSim.advance(dt);
      state.t = curSim.readouts().time;
      await drawFrame();
      if (getState().play && getSim()) rafId = requestAnimationFrame(tick);
    };
    rafId = requestAnimationFrame(tick);
  }

  return { resetUploads, syncSceneResources, drawFrame, startLoop, stopLoop };
}
