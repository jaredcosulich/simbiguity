// scripts/gpu-sim-parity/smoke3d-check.js — Browser-side WebGPU Dawn parity
// and physics-invariant checks for `GpuSmoke3dSim` (`smoke3d.wgsl`).

/** Measures hardware 128x213x128 GPU smoke step timing and post-projection divergence. */
export async function benchSmoke3d128(
  mod,
  host,
  device,
  { fetchF32Fixture, software = false } = {},
) {
  const params128 = await fetchF32Fixture("smoke3d_candle128_params.f32");
  const sim128 = await mod.GpuSmoke3dSim.create(host, { params: params128 });
  try {
    const divSteps = software ? 4 : 300;
    const t0 = performance.now();
    sim128.step(divSteps, { packVolume: true, timed: true });
    await device.queue.onSubmittedWorkDone();
    const wallMsPerStep = (performance.now() - t0) / divSteps;
    const st128 = await sim128.readStats();
    return {
      maxDivergence: st128.divergence,
      smoke3d128: {
        dims: [sim128.nx, sim128.ny, sim128.nz],
        steps: divSteps,
        wallMsPerStep,
        gpuTimestampMs: sim128.lastGpuStepMs(),
        software,
      },
    };
  } finally {
    sim128.destroy();
  }
}

/** Runs 24x40x24 laminar CPU-GPU parity, post-projection divergence, and 300-step bit-identical replay. */
export async function checkSmoke3dLaminarAndReplay(
  mod,
  host,
  device,
  s3,
  { fetchF32Fixture, relRms } = {},
) {
  const params24 = await fetchF32Fixture("smoke3d_candle24_params.f32");
  const cpu24Smoke = await fetchF32Fixture("smoke3d_candle24_cpu_smoke.f32");
  const sim24 = await mod.GpuSmoke3dSim.create(host, { params: params24 });
  try {
    sim24.step(s3.laminarSteps, { packVolume: false, timed: false });
    await device.queue.onSubmittedWorkDone();
    const gpu24Smoke = await sim24.readSmoke();
    const laminar = relRms(gpu24Smoke, cpu24Smoke);
    const st24 = await sim24.readStats();

    const rem = Math.max(0, s3.replaySteps - s3.laminarSteps);
    if (rem > 0) sim24.step(rem, { packVolume: false, timed: false });
    await device.queue.onSubmittedWorkDone();
    const runA = new Uint8Array((await sim24.readSmoke()).buffer);

    sim24.resetFields();
    sim24.step(s3.replaySteps, { packVolume: false, timed: false });
    await device.queue.onSubmittedWorkDone();
    const runB = new Uint8Array((await sim24.readSmoke()).buffer);
    let replayDiffBytes = 0;
    for (let i = 0; i < runA.length; i++) {
      if (runA[i] !== runB[i]) replayDiffBytes += 1;
    }
    return { laminar, candle24Divergence: st24.divergence, replayDiffBytes };
  } finally {
    sim24.destroy();
  }
}

/** Verifies closed-box smoke conservation over `closedHoldSteps` after the emitter stops. */
export async function checkSmoke3dClosedBox(mod, host, device, s3, { fetchF32Fixture } = {}) {
  const paramsClosed = await fetchF32Fixture("smoke3d_closed_params.f32");
  const simClosed = await mod.GpuSmoke3dSim.create(host, { params: paramsClosed });
  try {
    simClosed.step(s3.closedPuffSteps, { emitterActive: true, packVolume: false, timed: false });
    await device.queue.onSubmittedWorkDone();
    const closedInitSmoke = (await simClosed.readStats()).smoke;

    simClosed.step(s3.closedHoldSteps, { emitterActive: false, packVolume: false, timed: false });
    await device.queue.onSubmittedWorkDone();
    const closedFinalSmoke = (await simClosed.readStats()).smoke;
    const closedBoxRelDrift = closedInitSmoke > 1e-12
      ? Math.abs(closedFinalSmoke - closedInitSmoke) / closedInitSmoke
      : 0;
    return { closedInitSmoke, closedFinalSmoke, closedBoxRelDrift };
  } finally {
    simClosed.destroy();
  }
}

/** Verifies 64^3 plume centroid rise against the CPU reference height. */
export async function checkSmoke3dPlumeRise(mod, host, device, s3, { fetchF32Fixture } = {}) {
  const params64 = await fetchF32Fixture("smoke3d_candle64_params.f32");
  const sim64 = await mod.GpuSmoke3dSim.create(host, { params: params64 });
  try {
    sim64.step(s3.plumeSteps, { packVolume: false, timed: false });
    await device.queue.onSubmittedWorkDone();
    const gpu64CentroidY = (await sim64.readStats()).centroidY;
    const plumeRiseRelErr = s3.cpu64CentroidY > 1e-12
      ? Math.abs(gpu64CentroidY - s3.cpu64CentroidY) / s3.cpu64CentroidY
      : 0;
    return { gpu64CentroidY, plumeRiseRelErr };
  } finally {
    sim64.destroy();
  }
}

/** Verifies 3D GPU smoke parity, bit-replay, divergence, conservation, plume rise, and optional 128-wide timing. */
export async function checkSmoke3dParity(
  mod,
  host,
  device,
  s3,
  { fetchF32Fixture, relRms, includeBench = true, software = false } = {},
) {
  const subTimingsMs = {};

  let tStage = performance.now();
  const { laminar, candle24Divergence, replayDiffBytes } = await checkSmoke3dLaminarAndReplay(
    mod,
    host,
    device,
    s3,
    { fetchF32Fixture, relRms },
  );
  subTimingsMs.laminarReplay = Math.round(performance.now() - tStage);

  tStage = performance.now();
  const { closedInitSmoke, closedFinalSmoke, closedBoxRelDrift } = await checkSmoke3dClosedBox(
    mod,
    host,
    device,
    s3,
    { fetchF32Fixture },
  );
  subTimingsMs.closedBox = Math.round(performance.now() - tStage);

  tStage = performance.now();
  const { gpu64CentroidY, plumeRiseRelErr } = await checkSmoke3dPlumeRise(
    mod,
    host,
    device,
    s3,
    { fetchF32Fixture },
  );
  subTimingsMs.plume64 = Math.round(performance.now() - tStage);

  // On software adapters (`includeBench: false`), the 128x213x128 volume was
  // measured as the single largest cost (~91 s alone), so software runs reuse
  // the 24x40x24 candle post-projection divergence already computed above and
  // skip allocating/stepping the 128-wide volume entirely.
  tStage = performance.now();
  let maxDivergence = candle24Divergence;
  let bench128 = null;
  if (includeBench) {
    const benchRes = await benchSmoke3d128(mod, host, device, { fetchF32Fixture, software });
    maxDivergence = benchRes.maxDivergence;
    bench128 = benchRes.smoke3d128;
  }
  subTimingsMs.div128 = Math.round(performance.now() - tStage);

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
      subTimingsMs,
    },
    smoke3d128: bench128,
  };
}
