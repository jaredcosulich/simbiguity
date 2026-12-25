// gpu-smoke3d-passes.js — Buffer allocation, bind-group wiring, multigrid
// V-cycle recording, step-batch dispatch, volume packing, and tree-reduction
// stats readback for `GpuSmoke3dSim`.

import { align4, gpuBufferUsage } from "./gpu-sim-buffers.js";
import { MAX_STEP_BATCH, UNIFORM_ALIGN, wg3 } from "./gpu-smoke3d-pipelines.js";

/** Allocates uniform, MAC-velocity, scalar, pressure, and 3D storage-volume buffers on `sim`. */
export function initSmoke3dBuffers(sim) {
  const U = gpuBufferUsage();
  const { nx, ny, nz, host, device } = sim;
  sim.simUniformBuf = host.createUniformBuffer(48 * 4, "s3d-sim-u");
  device.queue.writeBuffer(sim.simUniformBuf, 0, sim.params);

  sim.stepUniformBuf = device.createBuffer({
    label: "s3d-step-u",
    size: MAX_STEP_BATCH * UNIFORM_ALIGN,
    usage: U.UNIFORM | U.COPY_DST,
  });
  sim.stepCpu = new Float32Array((MAX_STEP_BATCH * UNIFORM_ALIGN) / 4);

  sim.u0 = host.createPingPongBuffer((nx + 1) * ny * nz * 4, "s3d-u0");
  sim.u1 = host.createPingPongBuffer(nx * (ny + 1) * nz * 4, "s3d-u1");
  sim.u2 = host.createPingPongBuffer(nx * ny * (nz + 1) * 4, "s3d-u2");
  sim.smoke = host.createPingPongBuffer(sim.cellCount * 4, "s3d-smoke");
  sim.temp = host.createPingPongBuffer(sim.cellCount * 4, "s3d-temp");
  sim.phi = host.createStorageBuffer(sim.cellCount * 4, "s3d-phi");
  sim.dummyKinds = host.createStorageBuffer(4, "s3d-dummy-k");

  sim.volumeTex = host.createRenderStorageVolume(nx, ny, nz, "s3d-vol", "rgba16float");
  sim.g0Bg = device.createBindGroup({
    layout: sim.layouts.g0,
    entries: [
      { binding: 0, resource: { buffer: sim.simUniformBuf } },
      { binding: 1, resource: { buffer: sim.stepUniformBuf, size: 16 } },
    ],
  });
}

/** Builds per-phase ping-pong bind groups for level-0 advection, forces, MG, and volume packing. */
export function createSmoke3dPhaseBindGroups(sim) {
  const { device, layouts, mgUniformBuf } = sim;
  const mk = (layout, entries) => device.createBindGroup({ layout, entries });
  const b = (binding, buffer, size = undefined) =>
    ({ binding, resource: size !== undefined ? { buffer, size } : { buffer } });

  return [0, 1].map((p) => {
    const q = 1 - p;
    const u0c = sim.u0.buffers[p], u0n = sim.u0.buffers[q];
    const u1c = sim.u1.buffers[p], u1n = sim.u1.buffers[q];
    const u2c = sim.u2.buffers[p], u2n = sim.u2.buffers[q];
    const sc = sim.smoke.buffers[p], sn = sim.smoke.buffers[q];
    const tc = sim.temp.buffers[p], tn = sim.temp.buffers[q];

    const l0Restrict = sim.mgLevels.length > 1
      ? mk(layouts.mgTransfer, [
          b(10, mgUniformBuf, 80), b(11, u2n), b(13, sim.mgLevels[1].kindsBuf), b(14, sim.mgLevels[1].bBuf),
        ])
      : null;

    return {
      advectScalars: mk(layouts.advectScalars, [
        b(0, u0c), b(1, u1c), b(2, u2c), b(3, sc), b(4, tc), b(5, sn), b(6, tn),
      ]),
      advectFaces: mk(layouts.advectFaces, [
        b(0, u0c), b(1, u1c), b(2, u2c), b(7, u0n), b(8, u1n), b(9, u2n),
      ]),
      emitterCells: mk(layouts.emitterCells, [b(5, sc), b(6, tc)]),
      forces: mk(layouts.forces, [b(3, sc), b(4, tc), b(7, u0c), b(8, u1c), b(9, u2c)]),
      vortCurl: mk(layouts.vortCurl, [
        b(0, u0c), b(1, u1c), b(2, u2c), b(5, sn), b(7, u0n), b(8, u1n), b(9, u2n),
      ]),
      vortApply: mk(layouts.vortApply, [
        b(0, u0n), b(1, u1n), b(2, u2n), b(3, sn), b(7, u0c), b(8, u1c), b(9, u2c),
      ]),
      divergence: mk(layouts.divergence, [
        b(0, u0c), b(1, u1c), b(2, u2c), b(5, u0n), b(6, sim.phi),
      ]),
      l0SmoothPhiToTmp: mk(layouts.mgSmooth, [
        b(10, mgUniformBuf, 80), b(11, sim.phi), b(12, u0n), b(13, sim.dummyKinds), b(14, u1n),
      ]),
      l0SmoothTmpToPhi: mk(layouts.mgSmooth, [
        b(10, mgUniformBuf, 80), b(11, u1n), b(12, u0n), b(13, sim.dummyKinds), b(14, sim.phi),
      ]),
      l0Residual: mk(layouts.mgSmooth, [
        b(10, mgUniformBuf, 80), b(11, sim.phi), b(12, u0n), b(13, sim.dummyKinds), b(14, u2n),
      ]),
      l0Restrict,
      subGrad: mk(layouts.subGrad, [b(0, sim.phi), b(7, u0c), b(8, u1c), b(9, u2c)]),
      cool: mk(layouts.cool, [b(5, sc), b(6, tc)]),
      lightTrans: mk(layouts.lightTrans, [b(3, sc), b(5, sn)]),
      packVol: mk(layouts.packVol, [
        b(0, sn), b(3, sc), b(4, tc),
        { binding: 15, resource: sim.volumeTex.view },
      ]),
    };
  });
}

/** Builds phase-independent bind groups for coarse multigrid levels `1..L-1` and stats reduction. */
export function createSmoke3dStaticBindGroups(sim) {
  const { host, device, layouts, mgUniformBuf, mgLevels } = sim;
  const mk = (layout, entries) => device.createBindGroup({ layout, entries });
  const b = (binding, buffer, size = undefined) =>
    ({ binding, resource: size !== undefined ? { buffer, size } : { buffer } });

  sim.l0ProlongBg = mgLevels.length > 1
    ? mk(layouts.mgTransfer, [
        b(10, mgUniformBuf, 80), b(11, mgLevels[1].xBuf), b(13, sim.dummyKinds), b(14, sim.phi),
      ])
    : null;

  sim.coarseBgs = mgLevels.map((lv, l) => {
    if (l === 0) return null;
    const isLast = l === mgLevels.length - 1;
    const next = isLast ? null : mgLevels[l + 1];
    return {
      smoothXToTmp: mk(layouts.mgSmooth, [
        b(10, mgUniformBuf, 80), b(11, lv.xBuf), b(12, lv.bBuf), b(13, lv.kindsBuf), b(14, lv.tmpBuf),
      ]),
      smoothTmpToX: mk(layouts.mgSmooth, [
        b(10, mgUniformBuf, 80), b(11, lv.tmpBuf), b(12, lv.bBuf), b(13, lv.kindsBuf), b(14, lv.xBuf),
      ]),
      residual: mk(layouts.mgSmooth, [
        b(10, mgUniformBuf, 80), b(11, lv.xBuf), b(12, lv.bBuf), b(13, lv.kindsBuf), b(14, lv.resBuf),
      ]),
      restrict: next
        ? mk(layouts.mgTransfer, [
            b(10, mgUniformBuf, 80), b(11, lv.resBuf), b(13, next.kindsBuf), b(14, next.bBuf),
          ])
        : null,
      prolong: next
        ? mk(layouts.mgTransfer, [
            b(10, mgUniformBuf, 80), b(11, next.xBuf), b(13, lv.kindsBuf), b(14, lv.xBuf),
          ])
        : null,
      coarse: isLast
        ? mk(layouts.mgTransfer, [
            b(10, mgUniformBuf, 80), b(11, lv.bBuf), b(13, lv.kindsBuf), b(14, lv.xBuf),
          ])
        : null,
    };
  });

  sim.reduceGroups0 = Math.max(1, Math.ceil(sim.cellCount / 64));
  sim.statsBufA = host.createStorageBuffer(align4(sim.reduceGroups0 * 16), "s3d-stats-a");
  sim.statsBufB = host.createStorageBuffer(
    Math.max(16, align4(Math.ceil(sim.reduceGroups0 / 64) * 16)),
    "s3d-stats-b",
  );
  sim.reduce0Bgs = [0, 1].map((p) =>
    mk(layouts.reduce0, [
      b(0, sim.u0.buffers[p]),
      b(1, sim.u1.buffers[p]),
      b(2, sim.u2.buffers[p]),
      b(3, sim.smoke.buffers[p]),
      b(16, sim.statsBufA),
    ]),
  );
  sim.reduceAtoB = mk(layouts.reduceN, [
    b(10, mgUniformBuf, 80), b(16, sim.statsBufB), b(17, sim.statsBufA),
  ]);
  sim.reduceBtoA = mk(layouts.reduceN, [
    b(10, mgUniformBuf, 80), b(16, sim.statsBufA), b(17, sim.statsBufB),
  ]);
}

/** Records one fixed multigrid V-cycle onto compute `pass` for active bind-group `bg`. */
export function recordSmoke3dVCycle(sim, pass, bg) {
  const { pipes, mgLevels, coarseBgs } = sim;
  const last = mgLevels.length - 1;
  const [g0x, g0y, g0z] = wg3(sim.nx, sim.ny, sim.nz);

  if (last === 0) {
    const lv0 = mgLevels[0];
    pass.setPipeline(pipes.mgSmooth);
    for (let k = 0; k < 6; k++) {
      pass.setBindGroup(1, bg.l0SmoothPhiToTmp, [lv0.offPre0]);
      pass.dispatchWorkgroups(g0x, g0y, g0z);
      pass.setBindGroup(1, bg.l0SmoothTmpToPhi, [lv0.offPre1]);
      pass.dispatchWorkgroups(g0x, g0y, g0z);
    }
    return;
  }

  for (let l = 0; l < last; l++) {
    const lv = mgLevels[l];
    const [gx, gy, gz] = wg3(lv.dims[0], lv.dims[1], lv.dims[2]);
    const next = mgLevels[l + 1];
    const [cgx, cgy, cgz] = wg3(next.dims[0], next.dims[1], next.dims[2]);
    pass.setPipeline(pipes.mgSmooth);
    const s0 = l === 0 ? bg.l0SmoothPhiToTmp : coarseBgs[l].smoothXToTmp;
    const s1 = l === 0 ? bg.l0SmoothTmpToPhi : coarseBgs[l].smoothTmpToX;
    const res = l === 0 ? bg.l0Residual : coarseBgs[l].residual;
    const rst = l === 0 ? bg.l0Restrict : coarseBgs[l].restrict;
    pass.setBindGroup(1, s0, [lv.offPre0]);
    pass.dispatchWorkgroups(gx, gy, gz);
    pass.setBindGroup(1, s1, [lv.offPre1]);
    pass.dispatchWorkgroups(gx, gy, gz);
    pass.setBindGroup(1, res, [lv.offRes]);
    pass.dispatchWorkgroups(gx, gy, gz);
    pass.setPipeline(pipes.mgRestrict);
    pass.setBindGroup(1, rst, [lv.offRestrict]);
    pass.dispatchWorkgroups(cgx, cgy, cgz);
  }

  const lvLast = mgLevels[last];
  pass.setPipeline(pipes.mgCoarse);
  pass.setBindGroup(1, coarseBgs[last].coarse, [lvLast.offCoarse]);
  pass.dispatchWorkgroups(1, 1, 1);

  for (let l = last - 1; l >= 0; l--) {
    const lv = mgLevels[l];
    const [gx, gy, gz] = wg3(lv.dims[0], lv.dims[1], lv.dims[2]);
    pass.setPipeline(pipes.mgProlong);
    pass.setBindGroup(1, l === 0 ? sim.l0ProlongBg : coarseBgs[l].prolong, [lv.offProlong]);
    pass.dispatchWorkgroups(gx, gy, gz);
    pass.setPipeline(pipes.mgSmooth);
    const s0 = l === 0 ? bg.l0SmoothPhiToTmp : coarseBgs[l].smoothXToTmp;
    const s1 = l === 0 ? bg.l0SmoothTmpToPhi : coarseBgs[l].smoothTmpToX;
    pass.setBindGroup(1, s0, [lv.offPost1]);
    pass.dispatchWorkgroups(gx, gy, gz);
    pass.setBindGroup(1, s1, [lv.offPost0]);
    pass.dispatchWorkgroups(gx, gy, gz);
  }
}

/** Encodes the self-shadow light transmittance and `rgba16float` 3D volume pack passes. */
export function recordSmoke3dPackPasses(sim, pass) {
  const [cx, cy, cz] = wg3(sim.nx, sim.ny, sim.nz);
  const bg = sim.phaseBgs[sim.smoke.index];
  pass.setBindGroup(0, sim.g0Bg, [0]);
  pass.setPipeline(sim.pipes.lightTrans);
  pass.setBindGroup(1, bg.lightTrans);
  pass.dispatchWorkgroups(cx, cy, cz);
  pass.setPipeline(sim.pipes.packVol);
  pass.setBindGroup(1, bg.packVol);
  pass.dispatchWorkgroups(cx, cy, cz);
}

/** Records and submits a batch of `n <= MAX_STEP_BATCH` fixed-dt smoke steps in one encoder. */
export function runSmoke3dStepBatch(sim, n, { emitterActive, packVolume, timed }) {
  const active = emitterActive === null ? sim.emitterDefaultActive : Boolean(emitterActive);
  const activeFlag = emitterActive === null ? -1.0 : (active ? 1.0 : 0.0);
  for (let s = 0; s < n; s++) {
    let wx = 0;
    let wz = 0;
    if (active && sim.emitterJitter > 0) {
      wx = sim.rng.range(-1, 1) * sim.emitterJitter;
      sim.rng.range(-1, 1);
      wz = sim.rng.range(-1, 1) * sim.emitterJitter;
    }
    const base = (s * UNIFORM_ALIGN) / 4;
    sim.stepCpu[base + 0] = wx;
    sim.stepCpu[base + 1] = 0;
    sim.stepCpu[base + 2] = wz;
    sim.stepCpu[base + 3] = activeFlag;
  }
  sim.device.queue.writeBuffer(sim.stepUniformBuf, 0, sim.stepCpu, 0, (n * UNIFORM_ALIGN) / 4);

  const [cx, cy, cz] = wg3(sim.nx, sim.ny, sim.nz);
  const [fx, fy, fz] = wg3(sim.nx + 1, sim.ny + 1, sim.nz + 1);
  const enc = sim.device.createCommandEncoder();
  const { pass, timed: passTimed } = sim.host.beginTimedComputePass(enc, timed);

  for (let s = 0; s < n; s++) {
    const preBg = sim.phaseBgs[sim.smoke.index];
    pass.setBindGroup(0, sim.g0Bg, [s * UNIFORM_ALIGN]);
    pass.setPipeline(sim.pipes.advectFaces);
    pass.setBindGroup(1, preBg.advectFaces);
    pass.dispatchWorkgroups(fx, fy, fz);
    pass.setPipeline(sim.pipes.advectScalars);
    pass.setBindGroup(1, preBg.advectScalars);
    pass.dispatchWorkgroups(cx, cy, cz);

    sim.u0.swap();
    sim.u1.swap();
    sim.u2.swap();
    sim.smoke.swap();
    sim.temp.swap();
    const bg = sim.phaseBgs[sim.smoke.index];

    pass.setPipeline(sim.pipes.emitterCells);
    pass.setBindGroup(1, bg.emitterCells);
    pass.dispatchWorkgroups(cx, cy, cz);
    pass.setPipeline(sim.pipes.forces);
    pass.setBindGroup(1, bg.forces);
    pass.dispatchWorkgroups(fx, fy, fz);

    if (sim.vorticity > 0) {
      pass.setPipeline(sim.pipes.vortCurl);
      pass.setBindGroup(1, bg.vortCurl);
      pass.dispatchWorkgroups(cx, cy, cz);
      pass.setPipeline(sim.pipes.vortApply);
      pass.setBindGroup(1, bg.vortApply);
      pass.dispatchWorkgroups(fx, fy, fz);
    }

    pass.setPipeline(sim.pipes.divergence);
    pass.setBindGroup(1, bg.divergence);
    pass.dispatchWorkgroups(cx, cy, cz);
    for (let vc = 0; vc < sim.vCycles; vc++) {
      recordSmoke3dVCycle(sim, pass, bg);
    }
    pass.setPipeline(sim.pipes.subGrad);
    pass.setBindGroup(1, bg.subGrad);
    pass.dispatchWorkgroups(fx, fy, fz);
    pass.setPipeline(sim.pipes.cool);
    pass.setBindGroup(1, bg.cool);
    pass.dispatchWorkgroups(cx, cy, cz);

    sim.totalSteps += 1;
    sim.simTime += sim.dt;
  }

  if (packVolume) recordSmoke3dPackPasses(sim, pass);
  pass.end();
  if (passTimed) sim.lastStepDivisor = n;
  sim.host.submitEncoder(enc, passTimed);
}

/** Runs the fixed-shape tree reduction for readouts and returns the decoded stats object. */
export async function readSmoke3dStats(sim) {
  const enc = sim.device.createCommandEncoder();
  const pass = enc.beginComputePass();
  pass.setBindGroup(0, sim.g0Bg, [0]);
  pass.setPipeline(sim.pipes.reduce0);
  pass.setBindGroup(1, sim.reduce0Bgs[sim.smoke.index]);
  pass.dispatchWorkgroups(sim.reduceGroups0, 1, 1);

  let curInA = true;
  for (const rp of sim.reducePasses) {
    pass.setPipeline(sim.pipes.reduceN);
    pass.setBindGroup(1, curInA ? sim.reduceAtoB : sim.reduceBtoA, [rp.off]);
    pass.dispatchWorkgroups(rp.outCount, 1, 1);
    curInA = !curInA;
  }
  pass.end();
  sim.device.queue.submit([enc.finish()]);

  const finalBuf = curInA ? sim.statsBufA : sim.statsBufB;
  const raw = await sim.host.readFloat32Buffer(finalBuf, 4);
  const cellVol = sim.cellSize * sim.cellSize * sim.cellSize;
  const smokeSum = raw[0];
  return {
    time: sim.simTime,
    steps: sim.totalSteps,
    vCycles: sim.vCycles,
    rawSmokeSum: smokeSum,
    smoke: smokeSum * cellVol,
    fastest: raw[1],
    divergence: raw[2],
    centroidY: smokeSum > 1e-12 ? raw[3] / smokeSum : 0,
    gpuStepMs: sim.lastGpuStepMs(),
  };
}
