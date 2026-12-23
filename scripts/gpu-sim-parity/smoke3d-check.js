// scripts/gpu-sim-parity/smoke3d-check.js — Browser-side WebGPU Dawn parity
// and physics-invariant checks for `GpuSmoke3dSim` (`smoke3d.wgsl`).

/** Verifies 3D GPU smoke parity, bit-replay, divergence, conservation, plume rise, and 128-wide timing. */
export async function checkSmoke3dParity(
  mod,
  host,
  device,
  s3,
  { fetchF32Fixture, relRms, includeBench = true, software = false } = {},
) {
  const params24 = await fetchF32Fixture("smoke3d_candle24_params.f32");
  const cpu24Smoke = await fetchF32Fixture("smoke3d_candle24_cpu_smoke.f32");
  const paramsClosed = await fetchF32Fixture("smoke3d_closed_params.f32");
  const params64 = await fetchF32Fixture("smoke3d_candle64_params.f32");
  const params128 = await fetchF32Fixture("smoke3d_candle128_params.f32");

  // 1. Laminar CPU-GPU parity (24x40x24 candle, 15 steps = 0.5 s) + bit-identical replay (300 steps x 2).
  let laminar;
  let replayDiffBytes = 0;
  const sim24 = await mod.GpuSmoke3dSim.create(host, { params: params24 });
  try {
    sim24.step(s3.laminarSteps, { packVolume: false, timed: false });
    await device.queue.onSubmittedWorkDone();
    const gpu24Smoke = await sim24.readSmoke();
    laminar = relRms(gpu24Smoke, cpu24Smoke);

    const rem = Math.max(0, s3.replaySteps - s3.laminarSteps);
    if (rem > 0) sim24.step(rem, { packVolume: false, timed: false });
    await device.queue.onSubmittedWorkDone();
    const runA = new Uint8Array((await sim24.readSmoke()).buffer);

    sim24.resetFields();
    sim24.step(s3.replaySteps, { packVolume: false, timed: false });
    await device.queue.onSubmittedWorkDone();
    const runB = new Uint8Array((await sim24.readSmoke()).buffer);
    for (let i = 0; i < runA.length; i++) {
      if (runA[i] !== runB[i]) replayDiffBytes += 1;
    }
  } finally {
    sim24.destroy();
  }

  // 2. Closed-box conservation: 1 s puff, then emitter off for 300 steps.
  let closedBoxRelDrift = 0;
  let closedInitSmoke = 0;
  let closedFinalSmoke = 0;
  const simClosed = await mod.GpuSmoke3dSim.create(host, { params: paramsClosed });
  try {
    simClosed.step(s3.closedPuffSteps, { emitterActive: true, packVolume: false, timed: false });
    await device.queue.onSubmittedWorkDone();
    const st0 = await simClosed.readStats();
    closedInitSmoke = st0.smoke;

    simClosed.step(s3.closedHoldSteps, { emitterActive: false, packVolume: false, timed: false });
    await device.queue.onSubmittedWorkDone();
    const st1 = await simClosed.readStats();
    closedFinalSmoke = st1.smoke;
    closedBoxRelDrift = closedInitSmoke > 1e-12
      ? Math.abs(closedFinalSmoke - closedInitSmoke) / closedInitSmoke
      : 0;
  } finally {
    simClosed.destroy();
  }

  // 3. Plume centroid rise at t = 2 s vs CPU 64^3.
  let gpu64CentroidY = 0;
  const sim64 = await mod.GpuSmoke3dSim.create(host, { params: params64 });
  try {
    sim64.step(s3.plumeSteps, { packVolume: false, timed: false });
    await device.queue.onSubmittedWorkDone();
    const st64 = await sim64.readStats();
    gpu64CentroidY = st64.centroidY;
  } finally {
    sim64.destroy();
  }
  const plumeRiseRelErr = s3.cpu64CentroidY > 1e-12
    ? Math.abs(gpu64CentroidY - s3.cpu64CentroidY) / s3.cpu64CentroidY
    : 0;

  // 4. 128x213x128 divergence after projection + advisory step timing.
  let maxDivergence = 0;
  let bench128 = null;
  const sim128 = await mod.GpuSmoke3dSim.create(host, { params: params128 });
  try {
    const divSteps = software ? 4 : 300;
    const t0 = performance.now();
    sim128.step(divSteps, { packVolume: true, timed: true });
    await device.queue.onSubmittedWorkDone();
    const wallMsPerStep = (performance.now() - t0) / divSteps;
    const st128 = await sim128.readStats();
    maxDivergence = st128.divergence;
    if (includeBench) {
      bench128 = {
        dims: [sim128.nx, sim128.ny, sim128.nz],
        steps: divSteps,
        wallMsPerStep,
        gpuTimestampMs: sim128.lastGpuStepMs(),
        software,
      };
    }
  } finally {
    sim128.destroy();
  }

  return {
    smoke3d: {
      laminarRelRms: laminar.relRms,
      laminarMaxAbs: laminar.maxAbs,
      replayDiffBytes,
      maxDivergence,
      closedInitSmoke,
      closedFinalSmoke,
      closedBoxRelDrift,
      cpu64CentroidY: s3.cpu64CentroidY,
      gpu64CentroidY,
      plumeRiseRelErr,
    },
    smoke3d128: bench128,
  };
}
