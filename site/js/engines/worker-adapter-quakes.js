// worker-adapter-quakes.js — Earthquakes & resonance worker adapter over
// `simbiguity_quakes_wasm.wasm`.

import { quakesFromExports } from "./quakes.js";
import { createAssetPacker, formatFingerprintHex } from "./worker-adapter-shared.js";

/** Packs a quakes snapshot and changed 3D assets into transferable descriptors. */
function packQuakeSnapshot(engine, assets, pool, raw, { includeFrame = true, stepMs = 0 }, transfer) {
  const buffers = {
    blocks: pool.pack("blocks", raw.blocks, transfer),
    history: pool.pack("history", raw.history, transfer),
    stress: pool.pack("stress", raw.stress, transfer),
    rupture: pool.pack("rupture", raw.rupture, transfer),
    histogram: pool.pack("histogram", raw.histogram, transfer),
    stations: pool.pack("stations", raw.stations, transfer),
    seismograms: pool.pack("seismograms", raw.seismograms, transfer),
  };
  const frame = assets.packFrame(engine, buffers, includeFrame, transfer);
  return {
    buffers,
    meta: {
      readouts: raw.readouts,
      blocksCount: raw.blocksCount,
      historyLen: raw.historyLen,
      gridWidth: raw.gridWidth,
      gridHeight: raw.gridHeight,
      histBins: raw.histBins,
      stationsCount: raw.stationsCount,
      seismogramSamples: raw.seismogramSamples,
      buildings: raw.buildings,
      fingerprint: raw.fingerprint,
    },
    fingerprint: raw.fingerprint,
    fingerprintHex: formatFingerprintHex(raw.fingerprint),
    meshVersion: frame.meshVersion,
    textureVersion: frame.textureVersion,
    meshes: frame.meshes,
    textures: frame.textures,
    stepMs,
    encodeMs: frame.encodeMs,
    simTime: raw.readouts?.timeS ?? 0,
  };
}

/** Dispatches one quakes worker command against `ctx`. */
function dispatchQuakesCmd(ctx, op, args, transfer) {
  const { engine, assets, pool, nowMs } = ctx;
  const pack = (raw, opts) => packQuakeSnapshot(engine, assets, pool, raw, opts, transfer);
  const inc = args.encode !== false;
  switch (op) {
    case "createScene": {
      assets.reset();
      ctx.activeScene = args.scene ?? "town";
      const t0 = nowMs();
      return pack(engine.createScene(args), { includeFrame: inc, stepMs: nowMs() - t0 });
    }
    case "step": {
      const t0 = nowMs();
      return pack(engine.step(args.steps ?? 1, args.dt ?? 1 / 30), { includeFrame: inc, stepMs: nowMs() - t0 });
    }
    case "setParams": {
      if (args.paramA > 0 && (ctx.activeScene === "town" || ctx.activeScene === "triangulate" || ctx.activeScene === "waves")) {
        ctx.activeMagnitude = args.paramA;
      }
      return pack(engine.setParams(args.paramA, args.paramB ?? -1, args.paramC ?? -1), { includeFrame: inc });
    }
    case "dragDriver":
      return pack(engine.dragDriver(args.value, args.isAbsolute), { includeFrame: inc });
    case "triggerQuake":
      if (args.magnitude > 0) ctx.activeMagnitude = args.magnitude;
      return pack(engine.triggerQuake(args.xKm, args.yKm, args.magnitude ?? -1), { includeFrame: inc });
    case "setStation":
      return pack(engine.setStation(args.index, args.xKm, args.yKm), { includeFrame: inc });
    case "setTimeScale":
      engine.setTimeScale(args.scale);
      return { ok: true };
    case "setVisualGain":
      engine.setVisualGain(args.gain);
      return args.encode ? pack(engine.snapshot(), { includeFrame: true }) : { ok: true };
    case "setCamera":
      engine.setCamera(args.tx, args.ty, args.tz, args.yaw, args.pitch, args.distance);
      return inc ? pack(engine.snapshot(), { includeFrame: true }) : { ok: true };
    case "orbit":
      engine.orbit(args.dYaw, args.dPitch);
      return pack(engine.snapshot(), { includeFrame: true });
    case "zoom":
      engine.zoom(args.factor);
      return pack(engine.snapshot(), { includeFrame: true });
    case "pick":
      return { hit: engine.pick(args.ndcX, args.ndcY) };
    case "snapshot":
    case "encode":
      return pack(engine.snapshot(), { includeFrame: inc });
    default:
      throw new Error(`quakes worker: unknown cmd "${op}"`);
  }
}

/** Creates the Earthquakes & resonance worker adapter over `simbiguity_quakes_wasm.wasm`. */
export function createQuakesAdapter(exports, pool, nowMs) {
  const engine = quakesFromExports(exports);
  const assets = createAssetPacker(pool, nowMs, { defaultWidth: 720, defaultHeight: 450, versionedTextures: true });
  const ctx = { engine, assets, pool, nowMs, activeScene: "town", activeMagnitude: 6.0 };

  return {
    handleCmd(op, args = {}, transfer) {
      assets.updateViewport(args);
      return dispatchQuakesCmd(ctx, op, args, transfer);
    },
    applyInput(input) {
      if (!input) return false;
      assets.updateViewport(input);
      if (input.scene) ctx.activeScene = input.scene;
      if (input.magnitude !== undefined) ctx.activeMagnitude = input.magnitude;
      let dirty = false;
      if (input.dYaw || input.dPitch) {
        engine.orbit(input.dYaw || 0, input.dPitch || 0);
        dirty = true;
      }
      if (input.zoomFactor && input.zoomFactor !== 1) {
        engine.zoom(input.zoomFactor);
        dirty = true;
      }
      return dirty;
    },
    encodeOnly(transfer) {
      return packQuakeSnapshot(engine, assets, pool, engine.snapshot(), { includeFrame: true }, transfer);
    },
    loopStep(loopArgs, transfer) {
      assets.updateViewport(loopArgs);
      const scene = loopArgs?.scene ?? ctx.activeScene;
      const mag = loopArgs?.magnitude ?? ctx.activeMagnitude;
      const prev = engine.snapshot();
      const t0 = nowMs();
      let raw;
      if (scene === "block" || scene === "ofc") {
        raw = engine.step(1, 1 / 30);
      } else if (scene === "triangulate") {
        if (prev.readouts.timeS >= prev.readouts.windowS) {
          engine.triggerQuake(prev.readouts.trueX, prev.readouts.trueY, mag);
        }
        raw = engine.step(1, 0.35);
      } else {
        if (prev.readouts.timeS >= prev.readouts.windowS) {
          engine.triggerQuake(scene === "town" ? -10.0 : 0.0, 0.0, mag);
        }
        raw = engine.step(1, 0.22);
      }
      const stepMs = nowMs() - t0;
      return { state: packQuakeSnapshot(engine, assets, pool, raw, { includeFrame: true, stepMs }, transfer), done: false };
    },
    dispose() { assets.reset(); },
  };
}
