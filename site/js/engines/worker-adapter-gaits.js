// worker-adapter-gaits.js — Gaits & locomotion worker adapter over
// `simbiguity_locomotion_wasm.wasm`.

import { PaddockScene } from "../gaits-bridge.js";
import { locomotionFromExports } from "./locomotion.js";
import { createAssetPacker, formatFingerprintHex } from "./worker-adapter-shared.js";

/** Packs a 3D paddock snapshot and changed assets into transferable descriptors. */
function packPaddockSnapshot(paddock, assets, { includeFrame = true, stepMs = 0 }, transfer) {
  if (!paddock) return { empty: true };
  const buffers = {};
  const frame = assets.packFrame(paddock, buffers, includeFrame, transfer);
  const readouts = paddock.readouts();
  const fingerprint = paddock.fingerprint();
  return {
    buffers,
    readouts,
    fingerprint,
    fingerprintHex: formatFingerprintHex(fingerprint),
    meshVersion: frame.meshVersion,
    meshes: frame.meshes,
    textures: frame.textures,
    stepMs,
    encodeMs: frame.encodeMs,
    simTime: readouts.time ?? 0,
  };
}

/** Dispatches one gaits/locomotion worker command against `ctx`. */
function dispatchGaitsCmd(ctx, op, args, transfer) {
  const { exports, api, assets, nowMs } = ctx;
  const pack = (opts) => packPaddockSnapshot(ctx.paddock, assets, opts, transfer);
  const inc = args.encode !== false;
  switch (op) {
    case "createPaddock": {
      if (ctx.paddock) ctx.paddock.free();
      assets.reset();
      ctx.paddock = new PaddockScene(exports, {
        species: args.species ?? "horse",
        terrain: args.terrain ?? "flat",
        seed: args.seed ?? 42,
      });
      if (args.speed !== undefined) { ctx.paddock.setSpeed(args.speed); ctx.liveSpeed = args.speed; }
      if (args.gait !== undefined) { ctx.paddock.setGaitOverride(args.gait); ctx.liveGait = args.gait; }
      if (args.follow !== undefined) ctx.paddock.setFollow(args.follow !== false);
      if (args.cam !== undefined) ctx.paddock.setCameraPreset(args.cam ?? "side");
      const t0 = nowMs();
      if (args.warmup > 0) ctx.paddock.advance(args.warmup);
      return pack({ includeFrame: inc, stepMs: nowMs() - t0 });
    }
    case "advancePaddock": {
      if (args.speed !== undefined) { ctx.paddock.setSpeed(args.speed); ctx.liveSpeed = args.speed; }
      if (args.gait !== undefined) { ctx.paddock.setGaitOverride(args.gait); ctx.liveGait = args.gait; }
      const t0 = nowMs();
      ctx.paddock.advance(args.seconds ?? 1 / 60);
      return pack({ includeFrame: inc, stepMs: nowMs() - t0 });
    }
    case "updatePaddock": {
      if (args.speed !== undefined) { ctx.paddock.setSpeed(args.speed); ctx.liveSpeed = args.speed; }
      if (args.gait !== undefined) { ctx.paddock.setGaitOverride(args.gait); ctx.liveGait = args.gait; }
      if (args.terrain !== undefined) ctx.paddock.setTerrain(args.terrain);
      if (args.follow !== undefined) ctx.paddock.setFollow(args.follow !== false);
      if (args.cam !== undefined) ctx.paddock.setCameraPreset(args.cam);
      const t0 = nowMs();
      if (args.advanceSec > 0) ctx.paddock.advance(args.advanceSec);
      return pack({ includeFrame: inc, stepMs: nowMs() - t0 });
    }
    case "orbit":
      ctx.paddock.orbit(args.dYaw, args.dPitch);
      return pack({ includeFrame: inc });
    case "zoom":
      ctx.paddock.zoom(args.factor);
      return pack({ includeFrame: inc });
    case "encode":
      return pack({ includeFrame: true });
    case "fingerprint": {
      const fp = ctx.paddock ? ctx.paddock.fingerprint() : 0n;
      return { fingerprint: fp, fingerprintHex: formatFingerprintHex(fp) };
    }
    case "freePaddock":
      if (ctx.paddock) { ctx.paddock.free(); ctx.paddock = null; }
      assets.reset();
      return { freed: true };
    case "evalDiagrams": return { data: api.evalDiagrams(args) };
    case "evalSwimmer": return { data: api.evalSwimmer(args) };
    case "initSwimLive": return { data: api.initSwimLive(args) };
    case "stepSwimLive": return { data: api.stepSwimLive(args) };
    case "evalFlyer": return { data: api.evalFlyer(args) };
    case "initFlyLive": return { data: api.initFlyLive(args) };
    case "stepFlyLive": return { data: api.stepFlyLive(args) };
    case "groundHeight": return { data: api.groundHeight(args.terrain, args.x) };
    default:
      throw new Error(`gaits worker: unknown cmd "${op}"`);
  }
}

/** Creates the Gaits & locomotion worker adapter over `simbiguity_locomotion_wasm.wasm`. */
export function createGaitsAdapter(exports, pool, nowMs) {
  const api = locomotionFromExports(exports);
  const assets = createAssetPacker(pool, nowMs, { defaultWidth: 960, defaultHeight: 410, versionedTextures: false });
  const ctx = { exports, api, assets, nowMs, paddock: null, liveSpeed: null, liveGait: null, liveSlowmo: false };

  return {
    handleCmd(op, args = {}, transfer) {
      assets.updateViewport(args);
      return dispatchGaitsCmd(ctx, op, args, transfer);
    },
    applyInput(input) {
      if (!ctx.paddock || !input) return false;
      assets.updateViewport(input);
      let dirty = false;
      if (input.speed !== undefined) { ctx.paddock.setSpeed(input.speed); ctx.liveSpeed = input.speed; dirty = true; }
      if (input.gait !== undefined) { ctx.paddock.setGaitOverride(input.gait); ctx.liveGait = input.gait; dirty = true; }
      if (input.slowmo !== undefined) ctx.liveSlowmo = Boolean(input.slowmo);
      if (input.terrain !== undefined) { ctx.paddock.setTerrain(input.terrain); dirty = true; }
      if (input.follow !== undefined) { ctx.paddock.setFollow(input.follow !== false); dirty = true; }
      if (input.cam !== undefined) { ctx.paddock.setCameraPreset(input.cam); dirty = true; }
      if (input.dYaw || input.dPitch) { ctx.paddock.orbit(input.dYaw || 0, input.dPitch || 0); dirty = true; }
      if (input.zoomFactor && input.zoomFactor !== 1) { ctx.paddock.zoom(input.zoomFactor); dirty = true; }
      return dirty;
    },
    encodeOnly(transfer) { return packPaddockSnapshot(ctx.paddock, assets, { includeFrame: true }, transfer); },
    loopStep(loopArgs, transfer) {
      if (!ctx.paddock) return { done: true };
      assets.updateViewport(loopArgs);
      if (ctx.liveSpeed !== null) ctx.paddock.setSpeed(ctx.liveSpeed);
      if (ctx.liveGait !== null) ctx.paddock.setGaitOverride(ctx.liveGait);
      const dt = (loopArgs?.dt ?? 1 / 60) * (ctx.liveSlowmo ? 0.25 : 1.0);
      const t0 = nowMs();
      ctx.paddock.advance(dt);
      return { state: packPaddockSnapshot(ctx.paddock, assets, { includeFrame: true, stepMs: nowMs() - t0 }, transfer), done: false };
    },
    dispose() {
      if (ctx.paddock) { ctx.paddock.free(); ctx.paddock = null; }
      assets.reset();
    },
  };
}
