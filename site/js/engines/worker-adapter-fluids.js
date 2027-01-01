// worker-adapter-fluids.js — Fluids worker adapter over
// `simbiguity_fluids_wasm.wasm` supporting 3D smoke rooms (`candle`, `draught`,
// `kettle`), the 2D stir tank (`tank`), and 2D free-surface pools (`fill`,
// `drain`, `ripple`) off the main thread.

import { Fluids } from "../simbiguity-fluids.js";
import { formatFingerprintHex, packMeshes } from "./worker-adapter-shared.js";

function packRoomSnapshot(ctx, { includeFrame = true, includeMeshes = false, includeVolume = true, stepMs = 0 }, transfer) {
  const { session, pool, nowMs, viewport } = ctx;
  if (!session) return { empty: true };
  const buffers = {};
  let encodeMs = 0;
  let meshes = null;
  let volumeDims = null;

  if (includeMeshes) {
    meshes = packMeshes(session.meshes(), pool, transfer);
  }
  if (includeFrame && viewport.width > 0 && viewport.height > 0) {
    const t0 = nowMs();
    volumeDims = session.volumeDims();
    if (includeVolume) {
      const vol = session.volume();
      buffers.volume = pool.pack("volume", vol, transfer);
    }
    const cmds = session.frame(viewport.width, viewport.height);
    buffers.commands = pool.pack("commands", cmds, transfer);
    encodeMs = nowMs() - t0;
  }
  const readouts = session.readouts();
  const iterations = session.lastIterations();
  const fp = ctx.exports.fluids_fingerprint(session.handle);
  const threads = ctx.fluids.threads();
  return {
    kind: "room",
    buffers,
    meshes,
    volumeDims,
    readouts,
    iterations,
    threads,
    dt: session.dt(),
    fingerprint: fp,
    fingerprintHex: formatFingerprintHex(fp),
    stepMs,
    encodeMs,
    simTime: readouts.time ?? 0,
  };
}

function packPixelSnapshot(ctx, { includeFrame = true, stepMs = 0 }, transfer) {
  const { session, exports: w, pool, nowMs, kind } = ctx;
  if (!session) return { empty: true };
  const buffers = {};
  let encodeMs = 0;
  let imageWidth = 0;
  let imageHeight = 0;

  if (includeFrame) {
    const t0 = nowMs();
    if (kind === "tank") {
      ctx.fluids.check(w.fluids_tank_render(session.handle));
    } else {
      ctx.fluids.check(w.fluids_pool_render(session.handle));
    }
    imageWidth = ctx.fluids.check(w.fluids_image_width(session.handle));
    imageHeight = ctx.fluids.check(w.fluids_image_height(session.handle));
    const ptr = w.fluids_image_ptr(session.handle);
    const bytes = new Uint8Array(w.memory.buffer, ptr, imageWidth * imageHeight * 4);
    buffers.image = pool.pack("image", bytes, transfer);
    encodeMs = nowMs() - t0;
  }
  const readouts = session.readouts();
  if (kind === "tank" && ctx.preset === "cylinder") {
    readouts.strouhal = session.strouhal();
    readouts.williamsonStrouhal = session.williamsonStrouhal();
    readouts.reynolds = ctx.reynolds;
  }
  const iterations = session.lastIterations();
  const fp = w.fluids_fingerprint(session.handle);
  const threads = ctx.fluids.threads();
  return {
    kind,
    buffers,
    imageWidth,
    imageHeight,
    readouts,
    iterations,
    threads,
    dt: session.dt(),
    fingerprint: fp,
    fingerprintHex: formatFingerprintHex(fp),
    stepMs,
    encodeMs,
    simTime: readouts.time ?? 0,
  };
}

function packSurfaceSnapshot(ctx, { includeFrame = true, includeMeshes = false, stepMs = 0 }, transfer) {
  const { session, pool, nowMs, viewport } = ctx;
  if (!session) return { empty: true };
  const buffers = {};
  let encodeMs = 0;
  let meshes = null;
  const gridDims = session.gridDims();

  if (includeMeshes) {
    meshes = packMeshes(session.meshes(), pool, transfer);
  }
  if (includeFrame && viewport.width > 0 && viewport.height > 0) {
    const t0 = nowMs();
    const cmds = session.frame(viewport.width, viewport.height);
    buffers.commands = pool.pack("commands", cmds, transfer);
    encodeMs = nowMs() - t0;
  }
  const readouts = session.readouts();
  const iterations = session.lastIterations();
  const fp = ctx.exports.fluids_fingerprint(session.handle);
  const threads = ctx.fluids.threads();
  return {
    kind: "surface",
    buffers,
    meshes,
    gridDims,
    readouts,
    iterations,
    threads,
    dt: session.dt(),
    fingerprint: fp,
    fingerprintHex: formatFingerprintHex(fp),
    stepMs,
    encodeMs,
    simTime: readouts.time ?? 0,
  };
}

function packSnapshot(ctx, opts, transfer) {
  if (ctx.kind === "room") return packRoomSnapshot(ctx, opts, transfer);
  if (ctx.kind === "surface") return packSurfaceSnapshot(ctx, opts, transfer);
  return packPixelSnapshot(ctx, opts, transfer);
}

function disposeSession(ctx) {
  if (ctx.session) {
    try { ctx.session.free(); } catch { /* already freed */ }
    ctx.session = null;
  }
}

function updateViewport(ctx, args) {
  if (args?.width > 0 && args?.height > 0) {
    ctx.viewport = { width: args.width | 0, height: args.height | 0 };
  }
}

function dispatchFluidsCmd(ctx, op, args, transfer) {
  const { fluids, nowMs } = ctx;
  const inc = args.encode !== false;
  switch (op) {
    case "create": {
      disposeSession(ctx);
      updateViewport(ctx, args);
      const view = args.view ?? "candle";
      const buildOpts = args.buildOpts ?? null;
      if (view === "tank") {
        ctx.kind = "tank";
        ctx.preset = args.preset === "cylinder" ? "cylinder" : "stir";
        ctx.reynolds = Number.isFinite(args.re) ? args.re : 100;
        if (ctx.preset === "cylinder") {
          ctx.session = fluids.cylinderWake({ ...(buildOpts ?? {}), re: ctx.reynolds });
        } else {
          ctx.session = fluids.tank(buildOpts);
          if (args.swirl) ctx.session.swirl();
        }
      } else if (view === "fill" || view === "drain" || view === "ripple") {
        if (args.surface !== false && !args.debugBand) {
          ctx.kind = "surface";
          ctx.session = fluids.surface(view, buildOpts);
        } else {
          ctx.kind = "pool";
          ctx.session = fluids.pool(view, buildOpts);
          if (args.debugBand) ctx.session.setDebug(true);
        }
      } else {
        ctx.kind = "room";
        ctx.session = fluids.room(view, buildOpts);
      }
      ctx.view = view;
      return packSnapshot(
        ctx,
        { includeFrame: inc, includeMeshes: ctx.kind === "room" || ctx.kind === "surface", stepMs: 0 },
        transfer,
      );
    }
    case "advance": {
      if (!ctx.session) return { empty: true };
      const steps = Math.max(1, Math.min(600, (args.steps ?? 1) | 0));
      const t0 = nowMs();
      ctx.session.advance(steps);
      const stepMs = (nowMs() - t0) / steps;
      return packSnapshot(ctx, { includeFrame: inc, stepMs }, transfer);
    }
    case "swirl": {
      if (ctx.kind === "tank" && ctx.session) ctx.session.swirl(args.speed ?? 0.3);
      return packSnapshot(ctx, { includeFrame: inc, stepMs: 0 }, transfer);
    }
    case "setReynolds": {
      if (ctx.kind === "tank" && ctx.preset === "cylinder" && ctx.session && Number.isFinite(args.re)) {
        ctx.reynolds = args.re;
        ctx.session.setReynolds(args.re);
      }
      return packSnapshot(ctx, { includeFrame: inc, stepMs: 0 }, transfer);
    }
    case "stir": {
      if (ctx.kind === "tank" && ctx.session) {
        ctx.session.stir(args.fx, args.fy, args.vx, args.vy, args.dye ?? 0);
      }
      return { ok: true };
    }
    case "drop": {
      if (ctx.kind === "pool" && ctx.session) ctx.session.drop(args.fx);
      else if (ctx.kind === "surface" && ctx.session) ctx.session.drop(args.fx, args.fz ?? 0.5);
      return { ok: true };
    }
    case "setDebug": {
      if (ctx.kind === "pool" && ctx.session) ctx.session.setDebug(Boolean(args.enabled));
      return packSnapshot(ctx, { includeFrame: inc, stepMs: 0 }, transfer);
    }
    case "orbit": {
      if ((ctx.kind === "room" || ctx.kind === "surface") && ctx.session) {
        ctx.session.orbit(args.dYawDeg, args.dPitchDeg);
      }
      return packSnapshot(ctx, { includeFrame: inc, includeVolume: args.includeVolume !== false, stepMs: 0 }, transfer);
    }
    case "zoom": {
      if ((ctx.kind === "room" || ctx.kind === "surface") && ctx.session) {
        ctx.session.zoom(args.factor);
      }
      return packSnapshot(ctx, { includeFrame: inc, includeVolume: args.includeVolume !== false, stepMs: 0 }, transfer);
    }
    case "encode": {
      return packSnapshot(ctx, { includeFrame: true, includeVolume: args.includeVolume !== false, stepMs: 0 }, transfer);
    }
    case "gpuParams": {
      if (ctx.kind !== "room" || !ctx.session) return { params: null };
      const params = ctx.session.gpuParams(args.nx ?? 128);
      return { params };
    }
    case "setThreads": {
      const threads = ctx.fluids.setThreads(args.threads ?? 1);
      return { threads };
    }
    case "fingerprint": {
      const fp = ctx.session ? ctx.exports.fluids_fingerprint(ctx.session.handle) : 0n;
      return {
        fingerprint: fp,
        fingerprintHex: formatFingerprintHex(fp),
        threads: ctx.fluids.threads(),
      };
    }
    case "free": {
      disposeSession(ctx);
      return { freed: true };
    }
    default:
      throw new Error(`fluids worker: unknown cmd "${op}"`);
  }
}

/** Creates the Fluids worker adapter over `simbiguity_fluids_wasm.wasm`. */
export function createFluidsAdapter(exports, pool, nowMs) {
  const ctx = {
    exports,
    fluids: new Fluids(exports),
    pool,
    nowMs,
    session: null,
    kind: "room",
    preset: "stir",
    reynolds: 100,
    view: "candle",
    viewport: { width: 720, height: 540 },
    paused: false,
  };

  return {
    handleCmd(op, args = {}, transfer) {
      updateViewport(ctx, args);
      return dispatchFluidsCmd(ctx, op, args, transfer);
    },
    applyInput(input) {
      if (!ctx.session || !input) return false;
      updateViewport(ctx, input);
      let dirty = false;
      if (input.paused !== undefined) ctx.paused = Boolean(input.paused);
      if (input.stir && ctx.kind === "tank") {
        const s = input.stir;
        ctx.session.stir(s.fx, s.fy, s.vx, s.vy, s.dye ?? 0);
        dirty = true;
      }
      if (input.swirl && ctx.kind === "tank") {
        ctx.session.swirl(typeof input.swirl === "number" ? input.swirl : 0.3);
        dirty = true;
      }
      if (input.reynolds !== undefined && ctx.kind === "tank" && ctx.preset === "cylinder") {
        const re = Number(input.reynolds);
        if (Number.isFinite(re)) {
          ctx.reynolds = re;
          ctx.session.setReynolds(re);
          dirty = true;
        }
      }
      if (input.drop !== undefined && (ctx.kind === "pool" || ctx.kind === "surface")) {
        if (ctx.kind === "surface") {
          const fx = typeof input.drop === "object" ? input.drop.fx : input.drop;
          const fz = typeof input.drop === "object" ? (input.drop.fz ?? 0.5) : 0.5;
          ctx.session.drop(fx, fz);
        } else {
          ctx.session.drop(typeof input.drop === "object" ? input.drop.fx : input.drop);
        }
        dirty = true;
      }
      if (input.debugBand !== undefined && ctx.kind === "pool") {
        ctx.session.setDebug(Boolean(input.debugBand));
        dirty = true;
      }
      if ((ctx.kind === "room" || ctx.kind === "surface") && (input.dYawDeg || input.dPitchDeg)) {
        ctx.session.orbit(input.dYawDeg || 0, input.dPitchDeg || 0);
        dirty = true;
      }
      if ((ctx.kind === "room" || ctx.kind === "surface") && input.zoomFactor && input.zoomFactor !== 1) {
        ctx.session.zoom(input.zoomFactor);
        dirty = true;
      }
      return dirty;
    },
    encodeOnly(transfer) {
      return packSnapshot(ctx, { includeFrame: true, stepMs: 0 }, transfer);
    },
    loopStep(loopArgs, transfer) {
      if (!ctx.session) return { done: true };
      updateViewport(ctx, loopArgs);
      if (ctx.paused) return { state: null, done: false };
      const steps = Math.max(1, Math.min(2, (loopArgs?.steps ?? 1) | 0));
      const t0 = nowMs();
      ctx.session.advance(steps);
      const stepMs = (nowMs() - t0) / steps;
      return { state: packSnapshot(ctx, { includeFrame: true, stepMs }, transfer), done: false };
    },
    dispose() {
      disposeSession(ctx);
    },
  };
}
