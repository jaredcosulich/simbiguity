// gpu-smoke-compare.js — Side-by-side `#compare=1` CPU 24×40×24 WebGL2
// reference pane controller for the Fluids GPU smoke session.

import { pickExecutor } from "../../js/engines/bridge.js";
import { loadFluids } from "../../js/engines/fluids.js";

/** Creates the optional `#compare=1` CPU reference room pane controller. */
export function createComparePaneController({ compareCanvas, fluids }) {
  let compareFluidsPromise = null;
  let compareExecPromise = null;
  let compareRoom = null;
  let compareExec = null;
  let enabled = false;

  async function ensureResources() {
    if (!compareCanvas) return null;
    if (!compareExecPromise) {
      compareExecPromise = pickExecutor(compareCanvas, {
        search: "?webgpu=0",
        expose: false,
        webglAttributes: { antialias: true, preserveDrawingBuffer: true },
      }).catch(() => null);
    }
    if (!compareFluidsPromise) {
      compareFluidsPromise = fluids
        ? Promise.resolve(fluids)
        : loadFluids(new URL("../../pkg/simbiguity_fluids_wasm.wasm", import.meta.url), { worker: false })
            .then((r) => r.fluids)
            .catch(() => null);
    }
    const [cExec, cFluids] = await Promise.all([compareExecPromise, compareFluidsPromise]);
    return cExec && cFluids ? { cExec, cFluids } : null;
  }

  function disposeRoom() {
    enabled = false;
    if (compareRoom) {
      try { compareRoom.free(); } catch { /* ignore */ }
      compareRoom = null;
    }
  }

  return {
    async start(view, isCurrentGen) {
      disposeRoom();
      const cmp = await ensureResources();
      if (!isCurrentGen() || !cmp) return false;
      compareExec = cmp.cExec;
      compareRoom = cmp.cFluids.room(view, { nx: 24, preconditioner: "multigrid" });
      for (const m of compareRoom.meshes()) compareExec.uploadMesh(m.id, m.vertices, m.indices);
      enabled = true;
      return true;
    },
    advance(steps) {
      if (enabled && compareRoom) compareRoom.advance(steps);
    },
    orbit(dYawDeg, dPitchDeg) {
      if (enabled && compareRoom) compareRoom.orbit(dYawDeg, dPitchDeg);
    },
    zoom(factor) {
      if (enabled && compareRoom) compareRoom.zoom(factor);
    },
    draw() {
      if (!enabled || !compareRoom || !compareExec || !compareCanvas) return;
      const dpr = typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1;
      const cw = Math.max(200, Math.round((compareCanvas.clientWidth || 320) * dpr));
      const ch = Math.max(150, Math.round((compareCanvas.clientHeight || 240) * dpr));
      if (compareCanvas.width !== cw || compareCanvas.height !== ch) {
        compareCanvas.width = cw;
        compareCanvas.height = ch;
      }
      const [nx, ny, nz] = compareRoom.volumeDims();
      compareExec.uploadVolume(0, nx, ny, nz, compareRoom.volume());
      compareExec.execute(compareRoom.frame(cw, ch));
    },
    disposeRoom,
    destroyAll() {
      disposeRoom();
      compareExec?.destroy?.();
      compareExec = null;
    },
  };
}
