// worker-adapter-fireflies.js — Fireflies 3D meadow worker adapter over
// `simbiguity_fireflies_wasm.wasm`.

import { FirefliesScene, PRESETS as FIREFLIES_PRESETS } from "../fireflies-bridge.js";
import { createAssetPacker, formatFingerprintHex } from "./worker-adapter-shared.js";

/** Advances a newly built fireflies scene deterministically in 1/120 s-aligned chunks. */
function seekFirefliesScene(sim, seekT, initialAdvance) {
  if (seekT > 0) {
    const totalTicks = Math.round(seekT * 120);
    const samples = Math.max(1, Math.min(120, Math.round(seekT * 2)));
    let done = 0;
    for (let i = 1; i <= samples; i++) {
      const target = Math.round((totalTicks * i) / samples);
      const ticks = target - done;
      if (ticks > 0) {
        sim.advance(ticks / 120);
        done = target;
      }
    }
  } else if (initialAdvance > 0) {
    sim.advance(initialAdvance);
  }
}

/** Packs a fireflies snapshot and changed 3D assets into transferable descriptors. */
function packFirefliesSnapshot(sim, assets, { includeFrame = true, stepMs = 0 }, transfer) {
  if (!sim) return { empty: true };
  const buffers = {};
  const frame = assets.packFrame(sim, buffers, includeFrame, transfer);
  const readouts = sim.readouts();
  const fingerprint = sim.fingerprint();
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

/** Dispatches one fireflies worker command against `ctx`. */
function dispatchFirefliesCmd(ctx, op, args, transfer) {
  const { exports, assets, nowMs } = ctx;
  const pack = (opts) => packFirefliesSnapshot(ctx.sim, assets, opts, transfer);
  const inc = args.encode !== false;
  switch (op) {
    case "create": {
      if (ctx.sim) ctx.sim.free();
      assets.reset();
      const code = typeof args.scene === "number"
        ? args.scene
        : (FIREFLIES_PRESETS[args.scene] ?? FIREFLIES_PRESETS.dusk);
      ctx.sim = new FirefliesScene(exports, code, args.seed ?? 0);
      if (args.controls) ctx.sim.setControls(args.controls);
      if (args.eyeLevel !== undefined) ctx.sim.setEyeLevel(args.eyeLevel);
      if (args.nightJd !== undefined) ctx.sim.setNight(args.nightJd);
      const t0 = nowMs();
      seekFirefliesScene(ctx.sim, args.seekT ?? 0, args.initialAdvance ?? 0);
      return pack({ includeFrame: inc, stepMs: nowMs() - t0 });
    }
    case "advance": {
      const t0 = nowMs();
      ctx.sim.advance(args.seconds ?? 1 / 60);
      return pack({ includeFrame: inc, stepMs: nowMs() - t0 });
    }
    case "setControls":
      if (args.controls) ctx.sim.setControls(args.controls);
      if (args.eyeLevel !== undefined) ctx.sim.setEyeLevel(args.eyeLevel);
      if (args.nightJd !== undefined) ctx.sim.setNight(args.nightJd);
      return pack({ includeFrame: inc });
    case "torchPulse":
      ctx.sim.torchPulse(args.strength ?? 0.14);
      return pack({ includeFrame: inc });
    case "pickTorch":
      return { hit: ctx.sim ? ctx.sim.pickTorch(args.px, args.py, args.width, args.height) : false };
    case "orbit":
      ctx.sim.orbit(args.dYaw, args.dPitch);
      return pack({ includeFrame: inc });
    case "zoom":
      ctx.sim.zoom(args.factor);
      return pack({ includeFrame: inc });
    case "encode":
      return pack({ includeFrame: true });
    case "fingerprint": {
      const fp = ctx.sim ? ctx.sim.fingerprint() : 0n;
      return { fingerprint: fp, fingerprintHex: formatFingerprintHex(fp) };
    }
    case "free":
      if (ctx.sim) { ctx.sim.free(); ctx.sim = null; }
      assets.reset();
      return { freed: true };
    default:
      throw new Error(`fireflies worker: unknown cmd "${op}"`);
  }
}

/** Creates the Fireflies 3D meadow worker adapter over `simbiguity_fireflies_wasm.wasm`. */
export function createFirefliesAdapter(exports, pool, nowMs) {
  const assets = createAssetPacker(pool, nowMs, { defaultWidth: 720, defaultHeight: 450, versionedTextures: false });
  const ctx = { exports, assets, nowMs, sim: null };

  return {
    handleCmd(op, args = {}, transfer) {
      assets.updateViewport(args);
      return dispatchFirefliesCmd(ctx, op, args, transfer);
    },
    applyInput(input) {
      if (!ctx.sim || !input) return false;
      assets.updateViewport(input);
      let dirty = false;
      if (input.dYaw || input.dPitch) { ctx.sim.orbit(input.dYaw || 0, input.dPitch || 0); dirty = true; }
      if (input.zoomFactor && input.zoomFactor !== 1) { ctx.sim.zoom(input.zoomFactor); dirty = true; }
      if (input.controls) { ctx.sim.setControls(input.controls); dirty = true; }
      if (input.eyeLevel !== undefined) { ctx.sim.setEyeLevel(input.eyeLevel); dirty = true; }
      if (input.nightJd !== undefined) { ctx.sim.setNight(input.nightJd); dirty = true; }
      return dirty;
    },
    encodeOnly(transfer) { return packFirefliesSnapshot(ctx.sim, assets, { includeFrame: true }, transfer); },
    loopStep(loopArgs, transfer) {
      if (!ctx.sim) return { done: true };
      assets.updateViewport(loopArgs);
      const t0 = nowMs();
      ctx.sim.advance(loopArgs?.dt ?? 1 / 60);
      return { state: packFirefliesSnapshot(ctx.sim, assets, { includeFrame: true, stepMs: nowMs() - t0 }, transfer), done: false };
    },
    dispose() {
      if (ctx.sim) { ctx.sim.free(); ctx.sim = null; }
      assets.reset();
    },
  };
}
