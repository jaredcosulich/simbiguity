import { bridgeFromExports, loadBridge } from "./bridge.js";

export const ENGINE = "bioelectric";
export const EXPORT_PREFIX = "bioelectric_";
export const ABI_VERSION = 1;

export const EXPORTS = Object.freeze([
  "bioelectric_abi_version",
  "bioelectric_head_eval",
  "bioelectric_heart_eval",
  "bioelectric_last_error_len",
  "bioelectric_last_error_ptr",
  "bioelectric_out_len",
  "bioelectric_out_ptr",
  "bioelectric_silent_eval",
]);

const MODEL_IDS = Object.freeze({
  infinite: 0,
  sphere: 1,
  shells: 2,
});

const REF_IDS = Object.freeze({
  average: 0,
  ears: 1,
  cz: 2,
});

const SWAP_IDS = Object.freeze({
  none: 0,
  "ra-la": 1,
  "la-ra": 1,
  "ra-ll": 2,
  "la-ll": 3,
});

export const ELECTRODE_NAMES = Object.freeze([
  "Fp1", "Fp2", "F7", "F3", "Fz", "F4", "F8",
  "T3", "C3", "Cz", "C4", "T4",
  "T5", "P3", "Pz", "P4", "T6",
  "O1", "O2",
]);

export function decodeHeadOutput(buf) {
  const res = buf[0] | 0;
  const summary = {
    gridRes: res,
    eegMinUv: buf[1],
    eegMaxUv: buf[2],
    megMaxAbsFt: buf[3],
    radialFraction: buf[4],
    dipoleRadiusMm: buf[5],
  };
  const electrodes = [];
  let offset = 6;
  for (let i = 0; i < ELECTRODE_NAMES.length; i++) {
    electrodes.push({
      name: ELECTRODE_NAMES[i],
      u: buf[offset],
      v: buf[offset + 1],
      uv: buf[offset + 2],
    });
    offset += 3;
  }
  const gridLen = res * res;
  const eegGrid = buf.slice(offset, offset + gridLen);
  offset += gridLen;
  const megGrid = buf.slice(offset, offset + gridLen);
  return { summary, electrodes, eegGrid, megGrid };
}

export function decodeHeartOutput(buf) {
  const peak = {
    leadI: buf[0],
    leadII: buf[1],
    leadIII: buf[2],
    aVR: buf[3],
    aVL: buf[4],
    aVF: buf[5],
    einthovenResidual: buf[6],
    estimatedAxisDeg: buf[7],
  };
  const n = Math.max(0, ((buf.length - 8) / 6) | 0);
  const traces = {
    leadI: new Float64Array(n),
    leadII: new Float64Array(n),
    leadIII: new Float64Array(n),
    aVR: new Float64Array(n),
    aVL: new Float64Array(n),
    aVF: new Float64Array(n),
  };
  for (let i = 0; i < n; i++) {
    const base = 8 + i * 6;
    traces.leadI[i] = buf[base];
    traces.leadII[i] = buf[base + 1];
    traces.leadIII[i] = buf[base + 2];
    traces.aVR[i] = buf[base + 3];
    traces.aVL[i] = buf[base + 4];
    traces.aVF[i] = buf[base + 5];
  }
  return { peak, traces };
}

export function decodeSilentOutput(buf) {
  const nSensors = buf[0] | 0;
  const nSources = buf[1] | 0;
  const summary = {
    sensorCount: nSensors,
    sourceCount: nSources,
    maxSensorDiffUv: buf[2],
    silentNormNam: buf[3],
    trueNormNam: buf[4],
    combinedNormNam: buf[5],
    mneLocErrorMm: buf[6],
    peakIdx: buf[7] | 0,
  };
  let offset = 8;
  const sensors = [];
  for (let i = 0; i < nSensors; i++) {
    sensors.push({
      x: buf[offset],
      y: buf[offset + 1],
      z: buf[offset + 2],
      vTrueUv: buf[offset + 3],
      vCombinedUv: buf[offset + 4],
    });
    offset += 5;
  }
  const sources = [];
  for (let c = 0; c < nSources; c++) {
    sources.push({
      x: buf[offset],
      y: buf[offset + 1],
      z: buf[offset + 2],
      trueMoment: [buf[offset + 3], buf[offset + 4], buf[offset + 5]],
      combinedMoment: [buf[offset + 6], buf[offset + 7], buf[offset + 8]],
      mneMoment: [buf[offset + 9], buf[offset + 10], buf[offset + 11]],
    });
    offset += 12;
  }
  return { summary, sensors, sources };
}

function wrapBridge(bridge) {
  const wasm = bridge.exports;
  const readFloatOutput = () => bridge.f64(wasm.bioelectric_out_ptr(), wasm.bioelectric_out_len()).slice();

  return {
    bridge,
    evalHead({
      posX,
      posY,
      posZ,
      momX,
      momY,
      momZ,
      model = "shells",
      reference = "average",
      gridRes = 41,
    }) {
      const modelId = MODEL_IDS[model] ?? 2;
      const refId = REF_IDS[reference] ?? 0;
      const ok = wasm.bioelectric_head_eval(
        posX,
        posY,
        posZ,
        momX,
        momY,
        momZ,
        modelId,
        refId,
        gridRes,
      );
      if (ok === 0) throw new Error(bridge.lastError());
      return decodeHeadOutput(readFloatOutput());
    },

    evalHeart({
      axisDeg = 60,
      swap = "none",
      mislabelIiIii = false,
      samples = 140,
    }) {
      const swapId = SWAP_IDS[swap] ?? 0;
      const ok = wasm.bioelectric_heart_eval(
        axisDeg,
        swapId,
        mislabelIiIii ? 1 : 0,
        samples,
      );
      if (ok === 0) throw new Error(bridge.lastError());
      return decodeHeartOutput(readFloatOutput());
    },

    evalSilent({ trueIdx = 3, silentAmp = 1.0, lambdaScale = 1e-3 }) {
      const ok = wasm.bioelectric_silent_eval(trueIdx, silentAmp, lambdaScale);
      if (ok === 0) throw new Error(bridge.lastError());
      return decodeSilentOutput(readFloatOutput());
    },
  };
}

export function bioelectricFromExports(exports) {
  const bridge = bridgeFromExports(exports, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}

export async function loadBioelectric(
  url = new URL("../../pkg/simbiguity_bioelectric_wasm.wasm", import.meta.url),
) {
  const bridge = await loadBridge(url, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}
