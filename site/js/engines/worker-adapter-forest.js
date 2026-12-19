// worker-adapter-forest.js — Forest gap-dynamics worker adapter over
// `simbiguity_plants_wasm.wasm`.

import { ForestStand } from "../forest-stand-bridge.js";
import { FOREST_PRESETS } from "../plants-bridge.js";
import { createAssetPacker, formatFingerprintHex } from "./worker-adapter-shared.js";

/** Packs the current `ForestStand` snapshot and changed 3D assets for transfer. */
function packForestSnapshot(stand, assets, pool, { includeFrame = true, includeHistory = true, stepMs = 0 } = {}, transfer) {
  if (!stand) return { empty: true };
  const buffers = {};
  const frame = assets.packFrame(stand, buffers, includeFrame, transfer);
  const readouts = stand.readouts();
  buffers.instances = pool.pack("instances", stand.instances(), transfer);
  if (includeHistory) {
    buffers.history = pool.pack("history", stand.history(), transfer);
  }
  const fingerprint = stand.fingerprint();
  return {
    buffers,
    readouts,
    fingerprint,
    fingerprintHex: formatFingerprintHex(fingerprint),
    meshVersion: frame.meshVersion,
    textureVersion: frame.textureVersion,
    meshes: frame.meshes,
    textures: frame.textures,
    stepMs,
    encodeMs: frame.encodeMs,
    simTime: readouts.year,
  };
}

/** Dispatches one forest worker command against the adapter's `ctx` state. */
function dispatchForestCmd(ctx, op, args, transfer) {
  const { exports, assets, pool, nowMs } = ctx;
  const pack = (opts) => packForestSnapshot(ctx.stand, assets, pool, opts, transfer);
  const inc = args.encode !== false;
  switch (op) {
    case "create": {
      if (ctx.stand) ctx.stand.free();
      assets.reset();
      const code = typeof args.preset === "number"
        ? args.preset
        : (FOREST_PRESETS[args.preset] ?? FOREST_PRESETS.succession);
      ctx.stand = new ForestStand(exports, code, args.seed ?? 42);
      const t0 = nowMs();
      if (args.year > 0) ctx.stand.setYear(args.year);
      if (args.hillside !== undefined) ctx.stand.setHillside(Boolean(args.hillside));
      if (args.sunHour !== undefined) ctx.stand.setSunHour(args.sunHour);
      if (args.doy !== undefined && args.tempC !== undefined) ctx.stand.setSeason(args.doy, args.tempC);
      if (args.camera) {
        const c = args.camera;
        ctx.stand.setCamera(c.yaw, c.pitch, c.distance, c.targetY);
      }
      const snap = pack({ includeFrame: inc, stepMs: nowMs() - t0 });
      snap.textureBindings = ctx.stand.textureBindings();
      return snap;
    }
    case "step": {
      const t0 = nowMs();
      ctx.stand.step(args.years ?? 1);
      return pack({ includeFrame: inc, stepMs: nowMs() - t0 });
    }
    case "setYear": {
      const t0 = nowMs();
      ctx.stand.setYear(args.year ?? 0);
      return pack({ includeFrame: inc, stepMs: nowMs() - t0 });
    }
    case "setSeason":
      ctx.stand.setSeason(args.doy, args.tempC);
      return pack({ includeFrame: inc });
    case "setSunHour":
      ctx.stand.setSunHour(args.sunHour);
      if (args.doy !== undefined && args.tempC !== undefined) ctx.stand.setSeason(args.doy, args.tempC);
      return pack({ includeFrame: inc });
    case "setHillside":
      ctx.stand.setHillside(Boolean(args.enabled));
      return pack({ includeFrame: inc, includeHistory: false });
    case "textureBindings":
      return { bindings: ctx.stand ? ctx.stand.textureBindings() : [] };
    case "setCamera":
      ctx.stand.setCamera(args.yaw, args.pitch, args.distance, args.targetY);
      return pack({ includeFrame: inc, includeHistory: false });
    case "orbit":
      ctx.stand.orbit(args.dYaw, args.dPitch);
      return pack({ includeFrame: inc, includeHistory: false });
    case "zoom":
      ctx.stand.zoom(args.factor);
      return pack({ includeFrame: inc, includeHistory: false });
    case "storm": {
      const t0 = nowMs();
      ctx.stand.storm(args.cx, args.cz, args.radius, args.severity ?? 0.95);
      return pack({ includeFrame: inc, stepMs: nowMs() - t0 });
    }
    case "disturbRect": {
      const t0 = nowMs();
      ctx.stand.disturbRect(args.ix0, args.iz0, args.ix1, args.iz1);
      return pack({ includeFrame: inc, stepMs: nowMs() - t0 });
    }
    case "fellAt": {
      const felled = ctx.stand.fellAt(args.x, args.z);
      return { ...pack({ includeFrame: inc && felled > 0 }), felled };
    }
    case "encode":
      return pack({ includeFrame: true, includeHistory: false });
    case "pick":
      return { hit: ctx.stand ? ctx.stand.pick(args.ndcX, args.ndcY) : null };
    case "inspectTree":
      return { info: ctx.stand ? ctx.stand.inspectTree(args.treeId) : null };
    case "fingerprint": {
      const fp = ctx.stand ? ctx.stand.fingerprint() : 0n;
      return { fingerprint: fp, fingerprintHex: formatFingerprintHex(fp) };
    }
    case "free":
      if (ctx.stand) { ctx.stand.free(); ctx.stand = null; }
      assets.reset();
      return { freed: true };
    default:
      throw new Error(`forest worker: unknown cmd "${op}"`);
  }
}

/** Creates the Forest gap-dynamics worker adapter over `simbiguity_plants_wasm.wasm`. */
export function createForestAdapter(exports, pool, nowMs) {
  const assets = createAssetPacker(pool, nowMs, { defaultWidth: 720, defaultHeight: 450, versionedTextures: true });
  const ctx = { exports, assets, pool, nowMs, stand: null };

  return {
    handleCmd(op, args = {}, transfer) {
      assets.updateViewport(args);
      return dispatchForestCmd(ctx, op, args, transfer);
    },
    applyInput(input) {
      if (!ctx.stand || !input) return false;
      assets.updateViewport(input);
      let dirty = false;
      if (input.dYaw || input.dPitch) {
        ctx.stand.orbit(input.dYaw || 0, input.dPitch || 0);
        dirty = true;
      }
      if (input.zoomFactor && input.zoomFactor !== 1) {
        ctx.stand.zoom(input.zoomFactor);
        dirty = true;
      }
      return dirty;
    },
    encodeOnly(transfer) {
      return packForestSnapshot(ctx.stand, assets, pool, { includeFrame: true, includeHistory: false }, transfer);
    },
    loopStep(loopArgs, transfer) {
      if (!ctx.stand) return { done: true };
      assets.updateViewport(loopArgs);
      const maxYear = loopArgs?.maxYear ?? 500;
      const stepYears = Math.max(1, loopArgs?.stepYears ?? 1);
      if (ctx.stand.readouts().year >= maxYear) {
        return { done: true, state: packForestSnapshot(ctx.stand, assets, pool, { includeFrame: true }, transfer) };
      }
      const t0 = nowMs();
      ctx.stand.step(stepYears);
      const state = packForestSnapshot(ctx.stand, assets, pool, { includeFrame: true, stepMs: nowMs() - t0 }, transfer);
      return { state, done: state.readouts.year >= maxYear };
    },
    dispose() {
      if (ctx.stand) { ctx.stand.free(); ctx.stand = null; }
      assets.reset();
    },
  };
}
