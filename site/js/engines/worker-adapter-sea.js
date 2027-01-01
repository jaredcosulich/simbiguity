// worker-adapter-sea.js — Spectral ocean worker adapter over
// `simbiguity_waves_wasm.wasm`.

import { wavesFromExports } from "./waves.js";
import { formatFingerprintHex } from "./worker-adapter-shared.js";

/** Reads and packs all static ocean surface/buoy meshes from WASM memory. */
function readOceanMeshes(exports, handle, pool, transfer) {
  const count = exports.waves_ocean_mesh_count(handle);
  const out = [];
  for (let i = 0; i < count; i++) {
    const verts = new Float32Array(
      exports.memory.buffer,
      exports.waves_ocean_mesh_vertices_ptr(handle, i),
      exports.waves_ocean_mesh_vertices_len(handle, i),
    );
    const idx = new Uint32Array(
      exports.memory.buffer,
      exports.waves_ocean_mesh_indices_ptr(handle, i),
      exports.waves_ocean_mesh_indices_len(handle, i),
    );
    out.push({
      id: i,
      vertices: pool.pack(`sea_mv_${i}`, verts, transfer),
      indices: pool.pack(`sea_mi_${i}`, idx, transfer),
      surface: null,
    });
  }
  return out;
}

/** Packs half-float cascade atlas, detail maps, and one-time cellular foam texture. */
function packOceanTextures(ctx, buffers, transfer) {
  const { exports: w, ocean, pool } = ctx;
  const h = ocean.handle;
  const aw = w.waves_ocean_atlas_width(h);
  const ah = w.waves_ocean_atlas_height(h);
  const isFloatAtlas = typeof w.waves_ocean_is_float_atlas === "function"
    && w.waves_ocean_is_float_atlas(h) === 1
    && typeof w.waves_ocean_atlas_f16_ptr === "function";
  if (isFloatAtlas) {
    buffers.atlas = pool.pack("atlas", new Uint16Array(w.memory.buffer, w.waves_ocean_atlas_f16_ptr(h), aw * ah * 4), transfer);
  } else {
    buffers.atlas = pool.pack("atlas", new Uint8Array(w.memory.buffer, w.waves_ocean_atlas_ptr(h), aw * ah * 4), transfer);
  }
  const dn = w.waves_ocean_detail_size(h);
  buffers.normal = pool.pack("normal", new Uint8Array(w.memory.buffer, w.waves_ocean_normal_map_ptr(h), dn * dn * 4), transfer);
  buffers.roughness = pool.pack("roughness", new Uint8Array(w.memory.buffer, w.waves_ocean_roughness_map_ptr(h), dn * dn * 4), transfer);
  const foamTexId = typeof w.waves_ocean_foam_tex_id === "function" ? w.waves_ocean_foam_tex_id(h) : 3;
  const foamSize = typeof w.waves_ocean_foam_tex_size === "function" ? w.waves_ocean_foam_tex_size(h) : 0;
  if (!ctx.foamSent && foamSize > 0 && typeof w.waves_ocean_foam_tex_ptr === "function") {
    buffers.foam = pool.pack("foam", new Uint8Array(w.memory.buffer, w.waves_ocean_foam_tex_ptr(h), foamSize * foamSize * 4), transfer);
    ctx.foamSent = true;
  }
  return {
    atlasTexId: w.waves_ocean_atlas_tex_id(h),
    atlasWidth: aw,
    atlasHeight: ah,
    isFloatAtlas,
    normalTexId: w.waves_ocean_normal_tex_id(h),
    roughnessTexId: w.waves_ocean_roughness_tex_id(h),
    detailSize: dn,
    foamTexId,
    foamSize,
  };
}

/** Packs ocean draw commands, cascade atlas/detail textures, and readouts. */
function packOceanSnapshot(ctx, { includeFrame = true, includeTextures = true, stepMs = 0 }, transfer) {
  const { exports: w, ocean, pool, nowMs, viewport } = ctx;
  if (!ocean) return { empty: true };
  const h = ocean.handle;
  const buffers = {};
  let encodeMs = 0;
  let meshes = null;
  if (!ctx.meshesSent) {
    meshes = readOceanMeshes(w, h, pool, transfer);
    ctx.meshesSent = true;
  }
  if (includeFrame && viewport.width > 0 && viewport.height > 0) {
    const t0 = nowMs();
    const cmds = ocean.encode(viewport.width, viewport.height);
    encodeMs = nowMs() - t0;
    buffers.commands = pool.pack("commands", cmds, transfer);
  }
  const textureMeta = includeTextures ? packOceanTextures(ctx, buffers, transfer) : null;
  const readouts = {
    windSpeed: ocean.windSpeed(),
    significantHeight: ocean.significantHeight(),
    dominantWavelength: ocean.dominantWavelength(),
    phaseSpeed: ocean.phaseSpeed(),
    foamCoverage: ocean.foamCoverage(),
    buoyHeight: ocean.buoyHeight(),
    buoyTiltDeg: ocean.buoyTiltDeg(),
    simTime: ctx.simTime,
  };
  const fp = ocean.fingerprint();
  const threads = ctx.waves.threads();
  return {
    buffers,
    readouts,
    textureMeta,
    meshes,
    threads,
    fingerprint: fp,
    fingerprintHex: formatFingerprintHex(fp),
    stepMs,
    encodeMs,
    simTime: ctx.simTime,
  };
}

/** Dispatches one sea worker command against `ctx`. */
function dispatchSeaCmd(ctx, op, args, transfer) {
  const { waves, nowMs } = ctx;
  const pack = (opts) => packOceanSnapshot(ctx, opts, transfer);
  const inc = args.encode !== false;
  switch (op) {
    case "create": {
      if (ctx.ocean) ctx.ocean.free();
      ctx.meshesSent = false;
      ctx.foamSent = false;
      ctx.simTime = 0;
      ctx.ocean = waves.ocean({
        windSpeed: args.windSpeed ?? 9,
        depth: args.depth ?? 80,
        fetch: args.fetch ?? 250000,
        hour: args.hour ?? 17.65,
        seed: args.seed ?? 42,
      });
      if (args.shoreSlope !== undefined) ctx.ocean.setShore(args.shoreSlope, args.shoreZ ?? -12.0);
      if (args.weatherWind !== undefined) ctx.ocean.setWeatherWind(args.weatherWind);
      if (args.camera) ctx.ocean.setCamera(args.camera);
      let lastStepMs = 0;
      if (args.settleSeconds > 0) {
        const steps = Math.max(1, Math.ceil(args.settleSeconds / 0.25));
        const dt = args.settleSeconds / steps;
        for (let i = 0; i < steps; i++) {
          const t0 = nowMs();
          ctx.ocean.step(dt);
          lastStepMs = Math.max(0.01, nowMs() - t0);
        }
        ctx.simTime += args.settleSeconds;
      }
      return pack({ includeFrame: inc, stepMs: lastStepMs });
    }
    case "step": {
      const dt = args.dt ?? 1 / 60;
      const t0 = nowMs();
      ctx.ocean.step(dt);
      const stepMs = Math.max(0.01, nowMs() - t0);
      ctx.simTime += dt;
      return pack({ includeFrame: inc, stepMs });
    }
    case "setParams":
      ctx.ocean.setParams({ windSpeed: args.windSpeed, depth: args.depth, fetch: args.fetch, hour: args.hour });
      if (args.shoreSlope !== undefined) ctx.ocean.setShore(args.shoreSlope, args.shoreZ ?? -12.0);
      if (args.weatherWind !== undefined) ctx.ocean.setWeatherWind(args.weatherWind);
      if (args.camera) ctx.ocean.setCamera(args.camera);
      return pack({ includeFrame: inc });
    case "setShore":
      ctx.ocean.setShore(args.slope ?? 0, args.shoreZ ?? -12.0);
      return pack({ includeFrame: inc });
    case "setCamera":
      ctx.ocean.setCamera(args);
      return pack({ includeFrame: inc, includeTextures: false });
    case "encode":
      return pack({ includeFrame: true, includeTextures: args.includeTextures !== false });
    case "heightAt":
      return { value: ctx.ocean ? ctx.ocean.heightAt(args.x, args.z) : 0 };
    case "velocityYAt":
      return { value: ctx.ocean ? ctx.ocean.velocityYAt(args.x, args.z) : 0 };
    case "setThreads":
      return { threads: ctx.waves.setThreads(args.threads ?? 1) };
    case "fingerprint": {
      const fp = ctx.ocean ? ctx.ocean.fingerprint() : 0n;
      return {
        fingerprint: fp,
        fingerprintHex: formatFingerprintHex(fp),
        threads: ctx.waves.threads(),
      };
    }
    case "free":
      if (ctx.ocean) { ctx.ocean.free(); ctx.ocean = null; }
      ctx.meshesSent = false;
      ctx.foamSent = false;
      ctx.simTime = 0;
      return { freed: true };
    default:
      throw new Error(`sea worker: unknown cmd "${op}"`);
  }
}

/** Creates the Spectral ocean worker adapter over `simbiguity_waves_wasm.wasm`. */
export function createSeaAdapter(exports, pool, nowMs) {
  const { waves } = wavesFromExports(exports);
  const ctx = {
    exports,
    waves,
    pool,
    nowMs,
    ocean: null,
    meshesSent: false,
    foamSent: false,
    simTime: 0,
    viewport: { width: 720, height: 450 },
  };
  const updateViewport = (args) => {
    if (args?.width > 0 && args?.height > 0) {
      ctx.viewport = { width: args.width | 0, height: args.height | 0 };
    }
  };

  return {
    handleCmd(op, args = {}, transfer) {
      updateViewport(args);
      return dispatchSeaCmd(ctx, op, args, transfer);
    },
    applyInput(input) {
      if (!ctx.ocean || !input) return false;
      updateViewport(input);
      if (input.camera) {
        ctx.ocean.setCamera(input.camera);
        return true;
      }
      return false;
    },
    encodeOnly(transfer) {
      return packOceanSnapshot(ctx, { includeFrame: true, includeTextures: false }, transfer);
    },
    loopStep(loopArgs, transfer) {
      if (!ctx.ocean) return { done: true };
      updateViewport(loopArgs);
      const dt = loopArgs?.dt ?? 1 / 60;
      const t0 = nowMs();
      ctx.ocean.step(dt);
      const stepMs = Math.max(0.01, nowMs() - t0);
      ctx.simTime += dt;
      return { state: packOceanSnapshot(ctx, { includeFrame: true, stepMs }, transfer), done: false };
    },
    dispose() {
      if (ctx.ocean) { ctx.ocean.free(); ctx.ocean = null; }
      ctx.meshesSent = false;
    },
  };
}
