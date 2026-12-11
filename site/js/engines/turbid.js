import { bridgeFromExports, loadBridge } from "./bridge.js";

export const ENGINE = "turbid";
export const EXPORT_PREFIX = "turbid_";
export const ABI_VERSION = 1;

export const EXPORTS = Object.freeze([
  "turbid_abi_version",
  "turbid_hand_eval",
  "turbid_head_eval",
  "turbid_last_error_len",
  "turbid_last_error_ptr",
  "turbid_out_len",
  "turbid_out_ptr",
  "turbid_slab_eval",
]);

const OUTCOMES = Object.freeze(["reflected", "transmitted", "absorbed"]);

function decodeTraceList(buf, offset) {
  const count = buf[offset] | 0;
  offset += 1;
  const traces = [];
  for (let i = 0; i < count; i++) {
    const outcome = OUTCOMES[buf[offset] | 0] ?? "absorbed";
    const exitWeight = buf[offset + 1];
    const nPts = buf[offset + 2] | 0;
    offset += 3;
    const points = new Float64Array(nPts * 2);
    for (let p = 0; p < nPts * 2; p++) {
      points[p] = buf[offset + p];
    }
    offset += nPts * 2;
    traces.push({ outcome, exitWeight, points });
  }
  return { traces, offset };
}

export function decodeSlabOutput(buf) {
  const radialBins = buf[8] | 0;
  const bananaNx = buf[9] | 0;
  const bananaNz = buf[10] | 0;
  const summary = {
    muEff: buf[0],
    penetrationDepthMm: buf[1],
    dpf: buf[2],
    meanPathMm: buf[3],
    dipoleReflectanceAtRho: buf[4],
    mcTotalReflectance: buf[5],
    mcTotalAbsorbed: buf[6],
    specularReflectance: buf[7],
    radialBins,
    bananaNx,
    bananaNz,
  };
  let offset = 11;
  const radial = [];
  for (let b = 0; b < radialBins; b++) {
    radial.push({
      rhoMm: buf[offset],
      diffusion: buf[offset + 1],
      monteCarlo: buf[offset + 2],
    });
    offset += 3;
  }
  const bananaLen = bananaNx * bananaNz;
  const banana = buf.slice(offset, offset + bananaLen);
  offset += bananaLen;
  const { traces } = decodeTraceList(buf, offset);
  return { summary, radial, banana, traces };
}

export function decodeHeadOutput(buf) {
  const specCount = buf[17] | 0;
  const summary = {
    isosbesticNm: buf[0],
    diLong760Pct: buf[1],
    diLong850Pct: buf[2],
    diShort760Pct: buf[3],
    diShort850Pct: buf[4],
    rawDeltaHbo2Um: buf[5],
    rawDeltaHbrUm: buf[6],
    cleanDeltaHbo2Um: buf[7],
    cleanDeltaHbrUm: buf[8],
    shortScalpSkullFraction: buf[9],
    longBrainFraction: buf[10],
    shortLScalpMm: buf[11],
    shortLBrainMm: buf[12],
    longLScalpMm: buf[13],
    longLBrainMm: buf[14],
    shortRhoMm: buf[15],
    longRhoMm: buf[16],
    daLong760: buf[19],
  };
  let offset = 20;
  const shortSensitivity = [buf[offset], buf[offset + 1], buf[offset + 2], buf[offset + 3]];
  offset += 4;
  const longSensitivity = [buf[offset], buf[offset + 1], buf[offset + 2], buf[offset + 3]];
  offset += 4;
  const spectra = [];
  for (let i = 0; i < specCount; i++) {
    spectra.push({
      wavelengthNm: buf[offset],
      hbo2: buf[offset + 1],
      hbr: buf[offset + 2],
    });
    offset += 3;
  }
  return { summary, shortSensitivity, longSensitivity, spectra };
}

const MATERIAL_NAMES = Object.freeze(["Milk", "Marble", "Skin", "Candle Wax"]);

export function decodeHandOutput(buf) {
  const matCount = buf[10] | 0;
  const matBins = buf[11] | 0;
  const matDrMm = buf[12];
  const summary = {
    thicknessMm: buf[0],
    transmittanceRgb: [buf[1], buf[2], buf[3]],
    reflectanceRgb: [buf[4], buf[5], buf[6]],
    candleGlowRgb: [buf[7], buf[8], buf[9]],
    matDrMm,
  };
  let offset = 13;
  const materials = [];
  for (let m = 0; m < matCount; m++) {
    const meanFreePathMm = [buf[offset], buf[offset + 1], buf[offset + 2]];
    offset += 3;
    const profile = [];
    for (let b = 0; b < matBins; b++) {
      profile.push({
        rhoMm: (b + 0.5) * matDrMm,
        rgb: [buf[offset], buf[offset + 1], buf[offset + 2]],
      });
      offset += 3;
    }
    materials.push({
      name: MATERIAL_NAMES[m] ?? `Material ${m}`,
      meanFreePathMm,
      profile,
    });
  }
  const channelTraces = [];
  for (let c = 0; c < 3; c++) {
    const decoded = decodeTraceList(buf, offset);
    channelTraces.push(decoded.traces);
    offset = decoded.offset;
  }
  return { summary, materials, channelTraces };
}

function wrapBridge(bridge) {
  const wasm = bridge.exports;
  const readFloatOutput = () => bridge.f64(wasm.turbid_out_ptr(), wasm.turbid_out_len()).slice();

  return {
    bridge,
    evalSlab({
      muA = 0.01,
      muSPrime = 1.0,
      g = 0.85,
      nIn = 1.4,
      rhoMm = 25.0,
      photons = 3000,
      seed = 42,
    } = {}) {
      const ok = wasm.turbid_slab_eval(muA, muSPrime, g, nIn, rhoMm, photons, seed);
      if (ok === 0) throw new Error(bridge.lastError());
      return decodeSlabOutput(readFloatOutput());
    },

    evalHead({
      brainDeltaHbo2 = 6.0,
      brainDeltaHbr = -2.2,
      scalpDeltaHbt = 0.0,
      longRhoMm = 30.0,
      shortRhoMm = 8.0,
      seed = 101,
    } = {}) {
      const ok = wasm.turbid_head_eval(
        brainDeltaHbo2,
        brainDeltaHbr,
        scalpDeltaHbt,
        longRhoMm,
        shortRhoMm,
        seed,
      );
      if (ok === 0) throw new Error(bridge.lastError());
      return decodeHeadOutput(readFloatOutput());
    },

    evalHand({ thicknessMm = 10.0, oxygenation = 0.96, melanin = 0.03, seed = 7 } = {}) {
      const ok = wasm.turbid_hand_eval(thicknessMm, oxygenation, melanin, seed);
      if (ok === 0) throw new Error(bridge.lastError());
      return decodeHandOutput(readFloatOutput());
    },
  };
}

export function turbidFromExports(exports) {
  const bridge = bridgeFromExports(exports, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}

export async function loadTurbid(
  url = new URL("../../pkg/simbiguity_turbid_wasm.wasm", import.meta.url),
) {
  const bridge = await loadBridge(url, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}
