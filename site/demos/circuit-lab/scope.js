export function findTrigger(samples, level) {
  if (!samples || samples.length === 0) return -1;
  let wasBelow = samples[0] < level;
  for (let i = 1; i < samples.length; i++) {
    const isAbove = samples[i] >= level;
    if (wasBelow && isAbove) return i;
    wasBelow = !isAbove;
  }
  return -1;
}

export function toPixels(samples, settings, w, h) {
  if (!samples || samples.length === 0) return [];
  const { timeDiv, voltsDiv, triggerIndex = 0, sampleTime = 1e-4, yOffset = 0 } = settings;
  const pts = [];
  
  const yCenter = h / 2;
  const pixelsPerVolt = h / (8 * voltsDiv);
  const pixelsPerSec = w / (10 * timeDiv);
  const xPixelsPerSample = sampleTime * pixelsPerSec;
  
  for (let i = triggerIndex; i < samples.length; i++) {
    const x = (i - triggerIndex) * xPixelsPerSample;
    if (x > w) break;
    const y = yCenter - ((samples[i] - yOffset) * pixelsPerVolt);
    pts.push(x, y);
  }
  return pts;
}

/** Reflection coefficient `(r - z0) / (r + z0)`, with open (`Infinity`) returning `+1`. */
export function reflectionCoeff(r, z0) {
  if (!Number.isFinite(r)) return 1;
  return (r - z0) / (r + z0);
}

/**
 * Exact bounce-diagram plateaus for a lossless transmission line of impedance `z0`
 * driven by a step `vS` through `rS` into load `rL`.
 */
export function bouncePlateaus(vS, rS, rL, z0, count = 5) {
  const gammaS = reflectionCoeff(rS, z0);
  const gammaL = reflectionCoeff(rL, z0);
  const v1 = (vS * z0) / (rS + z0);
  const steadyState = !Number.isFinite(rL) ? vS : (vS * rL) / (rS + rL);

  const source = [];
  const load = [];
  const rays = [];
  let vSrc = 0;
  let vLd = 0;
  let forward = v1;

  for (let k = 0; k < count; k++) {
    vSrc += forward;
    source.push(vSrc);
    rays.push({ from: "source", to: "load", tStart: 2 * k, tEnd: 2 * k + 1, wave: forward, endVoltage: vLd + forward * (1 + gammaL) });

    const reflected = forward * gammaL;
    vLd += forward + reflected;
    load.push(vLd);

    vSrc += reflected;
    forward = reflected * gammaS;
    rays.push({ from: "load", to: "source", tStart: 2 * k + 1, tEnd: 2 * k + 2, wave: reflected, endVoltage: vSrc + forward });
  }

  return { gammaS, gammaL, v1, steadyState, source, load, rays };
}
