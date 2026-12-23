// gpu-smoke3d-sim.js — 3D incompressible Boussinesq smoke compute driver
// (`smoke3d.wgsl`) mirroring `crates/simbiguity-fluids/src/{stable,multigrid}.rs`.
//
// Zero physics constants live here: all parameters come from the flat f32 block
// packed by Rust (`RoomView::gpu_params` / `fluids_room_gpu_params`).

import { GPU_SIM_SHADERS } from "./gpu-sim-buffers.js";
import {
  MAX_STEP_BATCH,
  Pcg32,
  buildSmoke3dMultigrid,
  createSmoke3dPipelines,
} from "./gpu-smoke3d-pipelines.js";
import {
  createSmoke3dPhaseBindGroups,
  createSmoke3dStaticBindGroups,
  initSmoke3dBuffers,
  readSmoke3dStats,
  recordSmoke3dPackPasses,
  runSmoke3dStepBatch,
} from "./gpu-smoke3d-passes.js";

/** 3D GPU smoke compute driver mirroring `simbiguity_fluids::Fluid`. */
export class GpuSmoke3dSim {
  static async create(host, { params }) {
    if (!params || params.length < 48) {
      throw new Error(`GpuSmoke3dSim requires a 48-float Rust params block, got ${params?.length ?? 0}`);
    }
    const mod = await host.loadModule(GPU_SIM_SHADERS.smoke3d);
    const { layouts, pipes } = createSmoke3dPipelines(host.device, mod);
    return new GpuSmoke3dSim(host, new Float32Array(params), layouts, pipes);
  }

  constructor(host, params, layouts, pipes) {
    this.host = host;
    this.device = host.device;
    this.params = params;
    this.layouts = layouts;
    this.pipes = pipes;

    this.nx = Math.round(params[0]);
    this.ny = Math.round(params[1]);
    this.nz = Math.round(params[2]);
    this.cellSize = params[3];
    this.dt = params[4];
    this.ambientTemp = params[7];
    this.vorticity = params[11];
    this.emitterJitter = params[26];
    this.emitterDefaultActive = params[27] >= 0.5;
    this.seed = Math.round(params[31]);
    this.vCycles = Math.max(1, Math.round(params[40]));
    this.omega0 = params[41];
    this.omega1 = params[42];
    this.coarseOmega = params[43];

    this.cellCount = this.nx * this.ny * this.nz;
    this.totalSteps = 0;
    this.simTime = 0;
    this.lastStepDivisor = 1;
    this._statsInFlight = false;
    this._lastStats = null;
    this.rng = new Pcg32(this.seed);

    initSmoke3dBuffers(this);
    Object.assign(this, buildSmoke3dMultigrid(this));
    this.phaseBgs = createSmoke3dPhaseBindGroups(this);
    createSmoke3dStaticBindGroups(this);
    this.resetFields();
  }

  /** Resets all fields to still room air at `ambientTemp` and resets the seeded RNG. */
  resetFields() {
    const { device, nx, ny, nz } = this;
    const u0Init = new Float32Array((nx + 1) * ny * nz);
    const bcXLo = Math.round(this.params[12]);
    const inflowXLo = this.params[18];
    if (bcXLo === 2 && inflowXLo !== 0) {
      for (let k = 0; k < nz; k++) {
        for (let j = 0; j < ny; j++) u0Init[(nx + 1) * (j + ny * k)] = inflowXLo;
      }
    }
    const u1Init = new Float32Array(nx * (ny + 1) * nz);
    const u2Init = new Float32Array(nx * ny * (nz + 1));
    const smokeInit = new Float32Array(this.cellCount);
    const tempInit = new Float32Array(this.cellCount).fill(this.ambientTemp);

    for (const i of [0, 1]) {
      device.queue.writeBuffer(this.u0.buffers[i], 0, u0Init);
      device.queue.writeBuffer(this.u1.buffers[i], 0, u1Init);
      device.queue.writeBuffer(this.u2.buffers[i], 0, u2Init);
      device.queue.writeBuffer(this.smoke.buffers[i], 0, smokeInit);
      device.queue.writeBuffer(this.temp.buffers[i], 0, tempInit);
    }
    device.queue.writeBuffer(this.phi, 0, smokeInit);
    this.u0.index = 0;
    this.u1.index = 0;
    this.u2.index = 0;
    this.smoke.index = 0;
    this.temp.index = 0;
    this.totalSteps = 0;
    this.simTime = 0;
    this.rng = new Pcg32(this.seed);
    this._lastStats = null;
  }

  /** Records `steps` full fixed-dt smoke steps in batched encoders, timed with host timestamp queries. */
  step(steps = 1, { emitterActive = null, packVolume = true, timed = true } = {}) {
    let remaining = Math.max(0, steps | 0);
    while (remaining > 0) {
      const chunk = Math.min(remaining, MAX_STEP_BATCH);
      const isLast = remaining === chunk;
      runSmoke3dStepBatch(this, chunk, {
        emitterActive,
        packVolume: packVolume && isLast,
        timed: timed && isLast,
      });
      remaining -= chunk;
    }
  }

  /** Packs the current smoke/temperature fields and light transmittance into the 3D volume texture. */
  packVolume() {
    const enc = this.device.createCommandEncoder();
    const pass = enc.beginComputePass();
    recordSmoke3dPackPasses(this, pass);
    pass.end();
    this.device.queue.submit([enc.finish()]);
  }

  /** Hands off the GPU `rgba16float` 3D volume directly to `WebGPUExecutor` volume slot `volId`. */
  bindToRenderer(exec, volId = 0) {
    return this.host.handOffVolume(exec, volId, this.volumeTex);
  }

  /** Latest measured GPU timestamp per step (ms), or `null` if unavailable. */
  lastGpuStepMs() {
    if (!Number.isFinite(this.host.lastGpuStepMs)) return null;
    return this.host.lastGpuStepMs / Math.max(1, this.lastStepDivisor);
  }

  /** Async fixed-shape tree reduction for readouts (total smoke, max |u|, max |∇·u|, centroid y). */
  async readStats() {
    if (this._statsInFlight && this._lastStats) return this._lastStats;
    this._statsInFlight = true;
    try {
      const stats = await readSmoke3dStats(this);
      this._lastStats = stats;
      return stats;
    } finally {
      this._statsInFlight = false;
    }
  }

  /** Diagnostic smoke field readback (`Float32Array`, length `nx*ny*nz`), used only by parity tests. */
  async readSmoke() {
    return this.host.readFloat32Buffer(this.smoke.current, this.cellCount);
  }

  destroy() {
    for (const r of [
      this.simUniformBuf, this.stepUniformBuf, this.mgUniformBuf,
      this.u0, this.u1, this.u2, this.smoke, this.temp,
      this.phi, this.dummyKinds, this.statsBufA, this.statsBufB,
    ]) {
      r?.destroy?.();
    }
    this.volumeTex?.texture?.destroy?.();
    for (const lv of this.mgLevels ?? []) {
      if (lv.isL0) continue;
      for (const b of [lv.kindsBuf, lv.xBuf, lv.bBuf, lv.tmpBuf, lv.resBuf]) b?.destroy?.();
    }
  }
}
