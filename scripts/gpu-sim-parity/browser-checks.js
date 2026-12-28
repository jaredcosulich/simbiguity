// scripts/gpu-sim-parity/browser-checks.js — Browser-side WebGPU Dawn parity
// checks for all six compute simulation engines, loaded as an ES module by
// `scripts/gpu-sim-parity/runner.js`.

import {
  benchSmoke3d128 as runBenchSmoke3d128,
  checkSmoke3dParity as runSmoke3dParity,
} from "./smoke3d-check.js";

/** Computes relative RMS, absolute RMS, and max absolute error between arrays. */
export function relRms(actual, expected) {
  let num = 0;
  let den = 0;
  let maxAbs = 0;
  for (let i = 0; i < expected.length; i++) {
    const d = actual[i] - expected[i];
    num += d * d;
    den += expected[i] * expected[i];
    const ad = Math.abs(d);
    if (ad > maxAbs) maxAbs = ad;
  }
  const rmsErr = Math.sqrt(num / Math.max(1, expected.length));
  const rmsRef = Math.sqrt(den / Math.max(1, expected.length));
  return {
    relRms: rmsRef > 1e-12 ? rmsErr / rmsRef : rmsErr,
    rmsErr,
    rmsRef,
    maxAbs,
  };
}

/** Fetches a little-endian `.f32` parity fixture from `/fixtures/<name>`. */
export async function fetchF32Fixture(name) {
  const r = await fetch(`/fixtures/${name}`);
  if (!r.ok) throw new Error(`Missing fixture ${name}: HTTP ${r.status}`);
  return new Float32Array(await r.arrayBuffer());
}

/** Verifies 600-step spectral ocean FFT height parity against Rust `simbiguity-waves`. */
export async function checkOceanParity(mod, host, device, oc) {
  const h0 = await fetchF32Fixture("ocean_h0.f32");
  const meta = await fetchF32Fixture("ocean_meta.f32");
  const cpuH = await fetchF32Fixture("ocean_cpu_heights.f32");
  const sim = await mod.GpuOceanSim.create(host, { resolution: oc.n, cascades: 1 });
  try {
    sim.uploadInitialSpectrum(0, h0, meta, {
      patchSize: oc.patchSize,
      choppiness: oc.choppiness,
      foamThreshold: oc.foamThreshold,
    });
    let simT = 0;
    for (let step = 1; step <= oc.steps; step++) {
      simT = step * oc.dt;
      if (step === oc.steps || step % 100 === 0) {
        sim.stepCascade(0, simT, { packAtlas: step === oc.steps });
      }
    }
    await device.queue.onSubmittedWorkDone();
    const disp = await sim.readSpatialDisplacement();
    const gpuH = new Float32Array(oc.n * oc.n);
    for (let i = 0; i < gpuH.length; i++) gpuH[i] = disp[i * 4 + 1];
    return { n: oc.n, steps: oc.steps, timeS: simT, ...relRms(gpuH, cpuH) };
  } finally {
    sim.destroy();
  }
}

/** Measures advisory single-cascade 1024^2 ocean GPU step timing. */
export async function benchOcean1024(mod, host, device, software) {
  const benchSim = await mod.GpuOceanSim.create(host, { resolution: 1024, cascades: 1 });
  try {
    benchSim.initCascadesOnGpu({ windSpeed: 11.0, depth: 80.0, fetch: 250000.0, seed: 42 });
    benchSim.stepCascade(0, 1.0, { packAtlas: true, timed: false });
    await device.queue.onSubmittedWorkDone();

    const iters = software ? 2 : 8;
    const t0 = performance.now();
    for (let i = 0; i < iters; i++) {
      benchSim.stepCascade(0, 1.0 + (i + 1) * 0.016, { packAtlas: true, timed: true });
    }
    await device.queue.onSubmittedWorkDone();
    return {
      resolution: 1024,
      iterations: iters,
      wallMsPerStep: (performance.now() - t0) / iters,
      gpuTimestampMs: host.lastGpuStepMs,
      software,
    };
  } finally {
    benchSim.destroy();
  }
}

/** Verifies closed-basin shallow-water mass conservation and depth parity. */
export async function checkShallowWaterParity(mod, host, device, sw) {
  const initRgba = await fetchF32Fixture("sw_init.f32");
  const cpuDepth = await fetchF32Fixture("sw_cpu_depth.f32");
  let initMass = 0;
  for (let i = 0; i < sw.width * sw.height; i++) initMass += initRgba[i * 4];

  const sim = await mod.GpuShallowWaterSim.create(host, { width: sw.width, height: sw.height });
  try {
    sim.uploadState(initRgba);
    sim.step(sw.steps, {
      dt: sw.dt,
      dx: sw.dx,
      manningN: sw.manningN,
      rainMs: 0.0,
      boundaryMode: 0,
      renderTexture: true,
    });
    await device.queue.onSubmittedWorkDone();
    const endRgba = await sim.readState();
    const gpuDepth = new Float32Array(sw.width * sw.height);
    let endMass = 0;
    for (let i = 0; i < gpuDepth.length; i++) {
      gpuDepth[i] = endRgba[i * 4];
      endMass += gpuDepth[i];
    }
    return {
      width: sw.width,
      height: sw.height,
      steps: sw.steps,
      initialMass: initMass * sw.dx * sw.dx,
      finalMass: endMass * sw.dx * sw.dx,
      relativeMassChange: initMass > 0 ? Math.abs(endMass - initMass) / initMass : 0,
      ...relRms(gpuDepth, cpuDepth),
    };
  } finally {
    sim.destroy();
  }
}

/** Verifies Gray-Scott reaction-diffusion activator `v` parity against Rust `simbiguity-morphogenesis`. */
export async function checkReactionDiffusionParity(mod, host, device, rd) {
  const initRgba = await fetchF32Fixture("rd_init.f32");
  const cpuV = await fetchF32Fixture("rd_cpu_v.f32");
  const sim = await mod.GpuReactionDiffusionSim.create(host, { width: rd.width, height: rd.height });
  try {
    sim.uploadState(initRgba);
    sim.step(rd.steps, {
      modelKind: 0,
      dt: rd.dt,
      invDx2: rd.invDx2,
      invDy2: rd.invDy2,
      dilution: 0.0,
      dU: rd.dU,
      dV: rd.dV,
      param0: rd.feed,
      param1: rd.kill,
      renderCoat: true,
    });
    await device.queue.onSubmittedWorkDone();
    const endRgba = await sim.readState();
    const gpuV = new Float32Array(rd.width * rd.height);
    for (let i = 0; i < gpuV.length; i++) gpuV[i] = endRgba[i * 4 + 1];
    return { width: rd.width, height: rd.height, steps: rd.steps, ...relRms(gpuV, cpuV) };
  } finally {
    sim.destroy();
  }
}

/** Verifies wildfire parallel MTT arrival-time parity against Rust `simbiguity-wildfire`. */
export async function checkWildfireParity(mod, host, device, wf) {
  const spreadEnv = await fetchF32Fixture("wf_spread_env.f32");
  const terrainEnv = await fetchF32Fixture("wf_terrain_env.f32");
  const stateInit = await fetchF32Fixture("wf_state_init.f32");
  const cpuArrival = await fetchF32Fixture("wf_cpu_arrival.f32");
  const sim = await mod.GpuWildfireSim.create(host, { width: wf.width, height: wf.height });
  try {
    sim.uploadEnvironment(spreadEnv, terrainEnv, stateInit);
    sim.step(wf.relaxIters, {
      cellSizeM: wf.cellSizeM,
      elapsedS: wf.elapsedS,
      minElevM: 0,
      maxElevM: 10,
      renderTextures: true,
    });
    await device.queue.onSubmittedWorkDone();
    const endRgba = await sim.readState();
    const gpuReached = [];
    const cpuReached = [];
    let gpuBurned = 0;
    let cpuBurned = 0;
    for (let i = 0; i < wf.width * wf.height; i++) {
      const gT = endRgba[i * 4];
      const cT = cpuArrival[i];
      if (gT <= wf.elapsedS) gpuBurned += 1;
      if (cT <= wf.elapsedS) cpuBurned += 1;
      if (cT <= wf.elapsedS && gT < 1e10) {
        gpuReached.push(gT);
        cpuReached.push(cT);
      }
    }
    return {
      width: wf.width,
      height: wf.height,
      elapsedS: wf.elapsedS,
      gpuBurned,
      cpuBurned,
      reachedCompared: cpuReached.length,
      ...relRms(gpuReached, cpuReached),
    };
  } finally {
    sim.destroy();
  }
}

/** Verifies caustics Snell-refraction parity and energy conservation against Rust `simbiguity-optics`. */
export async function checkCausticsParity(mod, host, device, ca) {
  const heights = await fetchF32Fixture("caustics_heights.f32");
  const cpuIrrad = await fetchF32Fixture("caustics_cpu_irrad.f32");
  const sim = await mod.GpuCausticsSim.create(host, { width: ca.width, height: ca.height });
  try {
    sim.uploadHeights(heights);
    sim.stepAndEval(0, {
      basin: "pool",
      cellSize: ca.cellSize,
      depth: ca.depth,
      sunDir: ca.sunDir,
      dispersion: 0.0,
      nWater: ca.nWater,
    });
    await device.queue.onSubmittedWorkDone();
    const gpuOut = await sim.readIrradiance();
    const gpuIrrad = new Float32Array(ca.width * ca.height);
    let gpuPower = 0;
    let cpuPower = 0;
    for (let i = 0; i < gpuIrrad.length; i++) {
      gpuIrrad[i] = gpuOut[i * 4 + 1];
      gpuPower += gpuIrrad[i];
      cpuPower += cpuIrrad[i];
    }
    return {
      width: ca.width,
      height: ca.height,
      relEnergyErr: cpuPower > 0 ? Math.abs(gpuPower - cpuPower) / cpuPower : 0,
      ...relRms(gpuIrrad, cpuIrrad),
    };
  } finally {
    sim.destroy();
  }
}

/** Measures 128x213x128 GPU smoke step timing and post-projection divergence. */
export function benchSmoke3d128(mod, host, device, opts = {}) {
  return runBenchSmoke3d128(mod, host, device, {
    fetchF32Fixture,
    ...opts,
  });
}

/** Verifies 3D GPU smoke parity, bit-replay, divergence, conservation, plume rise, and optional 128-wide timing. */
export function checkSmoke3dParity(mod, host, device, s3, opts = {}) {
  return runSmoke3dParity(mod, host, device, s3, {
    fetchF32Fixture,
    relRms,
    ...opts,
  });
}

/** Executes all parity suites plus hardware-only 1024^2 ocean and 128-wide smoke benchmarks in Dawn. */
export async function runAllGpuSimChecks(
  mod,
  host,
  device,
  manifest,
  { includeBench1024 = true, software = false, benchOcean = benchOcean1024, checkSmoke3d = checkSmoke3dParity } = {},
) {
  const runBenches = Boolean(includeBench1024) && !software;
  const out = {};
  if (includeBench1024 && software) {
    out.benchSkipped = "software adapter";
  }
  out.ocean = await checkOceanParity(mod, host, device, manifest.ocean);
  if (runBenches) {
    out.ocean1024 = await benchOcean(mod, host, device, software);
  }
  out.shallowWater = await checkShallowWaterParity(mod, host, device, manifest.shallowWater);
  out.reactionDiffusion = await checkReactionDiffusionParity(mod, host, device, manifest.reactionDiffusion);
  out.wildfire = await checkWildfireParity(mod, host, device, manifest.wildfire);
  out.caustics = await checkCausticsParity(mod, host, device, manifest.caustics);
  if (manifest.smoke3d) {
    const s3 = await checkSmoke3d(mod, host, device, manifest.smoke3d, {
      includeBench: runBenches,
      software,
    });
    out.smoke3d = s3.smoke3d;
    out.smoke3d128 = s3.smoke3d128 ?? null;
  }
  return out;
}
