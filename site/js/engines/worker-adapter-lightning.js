// worker-adapter-lightning.js — Lightning 3D dielectric-breakdown worker
// adapter over `simbiguity_lightning_wasm.wasm`. Runs warm-started incremental
// leader growth (`step_growth(n)`), full strikes, batch stats, and 3D frame
// encoding off the main thread.

import { lightningFromExports } from "./lightning.js";
import {
  formatFingerprintHex,
  packDirtyTextures,
  packMeshes,
} from "./worker-adapter-shared.js";

function collectLightningMeshes(api) {
  const count = api.meshCount();
  const out = [];
  for (let i = 0; i < count; i++) {
    const surface = api.meshSurface(i);
    out.push({
      id: i,
      vertices: api.meshVertices(i),
      indices: api.meshIndices(i),
      surface: surface && surface.length > 0 ? surface : null,
    });
  }
  return out;
}

function collectLightningTextures(api) {
  const count = api.textureCount();
  const out = [];
  for (let i = 0; i < count; i++) {
    out.push({
      id: i,
      width: api.textureWidth(i),
      height: api.textureHeight(i),
      srgb: api.textureSrgb(i),
      pixels: api.texturePixels(i),
    });
  }
  return out;
}

function packLightningSnapshot(ctx, { includeFrame = true, stepMs = 0, growthSteps = 0 }, transfer) {
  const { api, pool, nowMs, viewport } = ctx;
  if (!ctx.initialized) return { empty: true };
  const buffers = {};
  let encodeMs = 0;
  let meshes = null;
  let textures = null;
  let cloudVolume = null;
  let meshVersion = ctx.lastMeshVer;
  let textureVersion = ctx.lastTexVer;

  if (includeFrame && viewport.width > 0 && viewport.height > 0) {
    const t0 = nowMs();
    const cmds = api.renderFrame(viewport.width, viewport.height);
    encodeMs = nowMs() - t0;
    buffers.commands = pool.pack("commands", cmds, transfer);

    if (!ctx.cloudSent) {
      const vol = api.cloudVolume();
      if (vol && vol.size > 0 && vol.data && vol.data.length > 0) {
        buffers.cloudVolume = pool.pack("cloudVolume", vol.data, transfer);
        cloudVolume = { size: vol.size };
        ctx.cloudSent = true;
      }
    }

    meshVersion = api.meshVersion();
    if (meshVersion !== ctx.lastMeshVer) {
      meshes = packMeshes(collectLightningMeshes(api), pool, transfer);
      ctx.lastMeshVer = meshVersion;
    }

    textureVersion = api.textureVersion();
    if (textureVersion !== ctx.lastTexVer) {
      const firstUpload = ctx.lastTexVer === -1;
      textures = packDirtyTextures(
        collectLightningTextures(api),
        ctx.texHashes,
        pool,
        transfer,
        firstUpload,
      );
      ctx.lastTexVer = textureVersion;
    }
  }

  const snap = api.snapshot();
  const fp = api.fingerprint();
  const growthDone = api.growthDone();
  return {
    buffers,
    meshes,
    textures,
    cloudVolume,
    meshVersion,
    textureVersion,
    readouts: snap.readouts,
    segmentCount: snap.segmentCount,
    growthDone,
    growthSteps,
    fingerprint: fp,
    fingerprintHex: formatFingerprintHex(fp),
    stepMs,
    encodeMs,
  };
}

function updateViewport(ctx, args) {
  if (args?.width > 0 && args?.height > 0) {
    ctx.viewport = { width: args.width | 0, height: args.height | 0 };
  }
}

function dispatchLightningCmd(ctx, op, args, transfer) {
  const { api, nowMs } = ctx;
  const inc = args.encode !== false;
  switch (op) {
    case "createScene": {
      ctx.lastMeshVer = -1;
      ctx.lastTexVer = -1;
      ctx.texHashes.clear();
      const t0 = nowMs();
      if (args.incremental) {
        api.createSceneIncremental(args);
      } else {
        api.createScene(args);
      }
      ctx.initialized = true;
      if (args.showSphere !== undefined || args.showField !== undefined) {
        api.setViewFlags({
          showSphere: Boolean(args.showSphere),
          showField: Boolean(args.showField),
        });
      }
      if (!args.incremental && args.batch > 0 && (args.scene === "storm" || args.scene === "rod")) {
        api.runBatch(args.batch);
      }
      const stepMs = nowMs() - t0;
      return packLightningSnapshot(ctx, { includeFrame: inc, stepMs }, transfer);
    }
    case "strike": {
      const t0 = nowMs();
      api.strike(args.seed);
      return packLightningSnapshot(ctx, { includeFrame: inc, stepMs: nowMs() - t0 }, transfer);
    }
    case "beginStrike": {
      const t0 = nowMs();
      api.beginStrike(args.seed);
      return packLightningSnapshot(ctx, { includeFrame: inc, stepMs: nowMs() - t0 }, transfer);
    }
    case "stepGrowth": {
      const steps = Math.max(1, (args.steps ?? 24) | 0);
      const t0 = nowMs();
      api.stepGrowth(steps);
      return packLightningSnapshot(
        ctx,
        { includeFrame: inc, stepMs: nowMs() - t0, growthSteps: steps },
        transfer,
      );
    }
    case "runBatch": {
      const count = Math.max(1, (args.count ?? 20) | 0);
      const t0 = nowMs();
      api.runBatch(count);
      const stepMs = (nowMs() - t0) / count;
      return packLightningSnapshot(ctx, { includeFrame: inc, stepMs }, transfer);
    }
    case "setParams": {
      const t0 = nowMs();
      api.setParams(args);
      return packLightningSnapshot(ctx, { includeFrame: inc, stepMs: nowMs() - t0 }, transfer);
    }
    case "setViewFlags": {
      api.setViewFlags(args);
      return packLightningSnapshot(ctx, { includeFrame: inc, stepMs: 0 }, transfer);
    }
    case "setFlashTime": {
      api.setFlashTime(args.timeS ?? 0);
      return packLightningSnapshot(ctx, { includeFrame: inc, stepMs: 0 }, transfer);
    }
    case "tick": {
      const t0 = nowMs();
      api.tick(args.dtS ?? 1 / 60);
      return packLightningSnapshot(ctx, { includeFrame: inc, stepMs: nowMs() - t0 }, transfer);
    }
    case "orbit": {
      api.orbit(args.dYawRad ?? 0, args.dPitchRad ?? 0);
      return packLightningSnapshot(ctx, { includeFrame: inc, stepMs: 0 }, transfer);
    }
    case "zoom": {
      api.zoom(args.factor ?? 1);
      return packLightningSnapshot(ctx, { includeFrame: inc, stepMs: 0 }, transfer);
    }
    case "encode": {
      return packLightningSnapshot(ctx, { includeFrame: true, stepMs: 0 }, transfer);
    }
    case "fingerprint": {
      const fp = ctx.initialized ? api.fingerprint() : 0n;
      return { fingerprint: fp, fingerprintHex: formatFingerprintHex(fp) };
    }
    default:
      throw new Error(`lightning worker: unknown cmd "${op}"`);
  }
}

/** Creates the Lightning 3D worker adapter over `simbiguity_lightning_wasm.wasm`. */
export function createLightningAdapter(exports, pool, nowMs) {
  const api = lightningFromExports(exports);
  const ctx = {
    exports,
    api,
    pool,
    nowMs,
    initialized: false,
    viewport: { width: 640, height: 480 },
    lastMeshVer: -1,
    lastTexVer: -1,
    cloudSent: false,
    texHashes: new Map(),
  };

  return {
    handleCmd(op, args = {}, transfer) {
      updateViewport(ctx, args);
      return dispatchLightningCmd(ctx, op, args, transfer);
    },
    applyInput(input) {
      if (!ctx.initialized || !input) return false;
      updateViewport(ctx, input);
      let dirty = false;
      if (input.dYawRad || input.dPitchRad) {
        api.orbit(input.dYawRad || 0, input.dPitchRad || 0);
        dirty = true;
      }
      if (input.zoomFactor && input.zoomFactor !== 1) {
        api.zoom(input.zoomFactor);
        dirty = true;
      }
      if (input.flashTimeS !== undefined) {
        api.setFlashTime(input.flashTimeS);
        dirty = true;
      }
      return dirty;
    },
    encodeOnly(transfer) {
      return packLightningSnapshot(ctx, { includeFrame: true, stepMs: 0 }, transfer);
    },
    loopStep(loopArgs, transfer) {
      if (!ctx.initialized) return { done: true };
      updateViewport(ctx, loopArgs);
      const mode = loopArgs?.mode ?? "grow";
      if (mode === "grow") {
        const steps = Math.max(1, (loopArgs?.stepsPerFrame ?? 24) | 0);
        const t0 = nowMs();
        const done = api.stepGrowth(steps);
        const stepMs = nowMs() - t0;
        const state = packLightningSnapshot(
          ctx,
          { includeFrame: true, stepMs, growthSteps: steps },
          transfer,
        );
        return { state, done };
      }
      const dtS = loopArgs?.dtS ?? 1 / 60;
      const t0 = nowMs();
      api.tick(dtS);
      const stepMs = nowMs() - t0;
      return {
        state: packLightningSnapshot(ctx, { includeFrame: true, stepMs }, transfer),
        done: false,
      };
    },
    dispose() {
      ctx.initialized = false;
      ctx.texHashes.clear();
    },
  };
}
