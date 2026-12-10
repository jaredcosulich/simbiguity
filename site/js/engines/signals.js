import { bridgeFromExports, loadBridge } from "./bridge.js";

export const ENGINE = "signals";
export const EXPORT_PREFIX = "signals_";
export const ABI_VERSION = 1;

export const EXPORTS = Object.freeze([
  "signals_abi_version",
  "signals_alias_eval",
  "signals_epochs_eval",
  "signals_filter_eval",
  "signals_last_error_len",
  "signals_last_error_ptr",
  "signals_out_len",
  "signals_out_ptr",
  "signals_sync_eval",
]);

export function decodeFilterOutput(buf) {
  const nTrace = buf[0] | 0;
  const nBins = buf[1] | 0;
  const summary = {
    nTrace,
    nBins,
    rateHz: buf[2],
    rawPeakHz: buf[3],
    filteredPeakHz: buf[4],
    rawAlphaPower: buf[5],
    filteredAlphaPower: buf[6],
    rawHumPower: buf[7],
    filteredHumPower: buf[8],
    corrRaw: buf[9],
    corrFiltered: buf[10],
    rawTotalPower: buf[11],
    filteredTotalPower: buf[12],
    notch50Gain: buf[13],
  };
  let off = 14;
  const clean = buf.slice(off, off + nTrace);
  off += nTrace;
  const raw = buf.slice(off, off + nTrace);
  off += nTrace;
  const filtered = buf.slice(off, off + nTrace);
  off += nTrace;
  const psdFreqs = buf.slice(off, off + nBins);
  off += nBins;
  const rawPsd = buf.slice(off, off + nBins);
  off += nBins;
  const filteredPsd = buf.slice(off, off + nBins);
  return { summary, clean, raw, filtered, psdFreqs, rawPsd, filteredPsd };
}

export function decodeAliasOutput(buf) {
  const nDense = buf[0] | 0;
  const nDots = buf[1] | 0;
  const nBins = buf[2] | 0;
  const summary = {
    nDense,
    nDots,
    nBins,
    toneHz: buf[3],
    rateHz: buf[4],
    nyquistHz: buf[5],
    aliasHz: buf[6],
    psdPeakHz: buf[7],
  };
  let off = 8;
  const denseTrue = buf.slice(off, off + nDense);
  off += nDense;
  const denseGhost = buf.slice(off, off + nDense);
  off += nDense;
  const dots = [];
  for (let i = 0; i < nDots; i++) {
    dots.push({ t: buf[off], y: buf[off + 1] });
    off += 2;
  }
  const psdFreqs = buf.slice(off, off + nBins);
  off += nBins;
  const psdPower = buf.slice(off, off + nBins);
  return { summary, denseTrue, denseGhost, dots, psdFreqs, psdPower };
}

export function decodeEpochsOutput(buf) {
  const epochLen = buf[0] | 0;
  const baselineLen = buf[1] | 0;
  const summary = {
    epochLen,
    baselineLen,
    numTrials: buf[2] | 0,
    noiseAmp: buf[3],
    singleRms: buf[4],
    tenRms: buf[5],
    avgRms: buf[6],
    theoreticalRms: buf[7],
    singleSnr: buf[8],
    avgSnr: buf[9],
  };
  let off = 10;
  const trueErp = buf.slice(off, off + epochLen);
  off += epochLen;
  const trial1 = buf.slice(off, off + epochLen);
  off += epochLen;
  const avg10 = buf.slice(off, off + epochLen);
  off += epochLen;
  const avgN = buf.slice(off, off + epochLen);
  off += epochLen;
  const curve = [];
  while (off + 2 < buf.length) {
    curve.push({
      k: buf[off] | 0,
      measuredRms: buf[off + 1],
      theoreticalRms: buf[off + 2],
    });
    off += 3;
  }
  return { summary, trueErp, trial1, avg10, avgN, curve };
}

export function decodeSyncOutput(buf) {
  const nTrace = buf[0] | 0;
  const nPhase = buf[1] | 0;
  const nCoh = buf[2] | 0;
  const nXcorr = buf[3] | 0;
  const summary = {
    nTrace,
    nPhase,
    nCoh,
    nXcorr,
    plv: buf[4],
    coherenceAt10Hz: buf[5],
    maxXcorr: buf[6],
    maxXcorrLagMs: buf[7],
    meanDphiDeg: buf[8],
    rateHz: buf[9],
  };
  let off = 10;
  const traceA = buf.slice(off, off + nTrace);
  off += nTrace;
  const traceB = buf.slice(off, off + nTrace);
  off += nTrace;
  const dphis = buf.slice(off, off + nPhase);
  off += nPhase;
  const cohFreqs = buf.slice(off, off + nCoh);
  off += nCoh;
  const cohValues = buf.slice(off, off + nCoh);
  off += nCoh;
  const xcorr = [];
  for (let i = 0; i < nXcorr; i++) {
    xcorr.push({ lagMs: buf[off], r: buf[off + 1] });
    off += 2;
  }
  return { summary, traceA, traceB, dphis, cohFreqs, cohValues, xcorr };
}

function wrapBridge(bridge) {
  const wasm = bridge.exports;
  const readFloatOutput = () =>
    bridge.f64(wasm.signals_out_ptr(), wasm.signals_out_len()).slice();

  return {
    bridge,
    evalFilter({
      rateHz = 200,
      humAmp = 1.6,
      noiseAmp = 1.2,
      notchOn = true,
      notchQ = 30,
      bandpassOn = true,
      bpLowHz = 6,
      bpHighHz = 18,
      zeroPhase = true,
      robustScaleOn = false,
    } = {}) {
      const ok = wasm.signals_filter_eval(
        rateHz,
        humAmp,
        noiseAmp,
        notchOn ? 1 : 0,
        notchQ,
        bandpassOn ? 1 : 0,
        bpLowHz,
        bpHighHz,
        zeroPhase ? 1 : 0,
        robustScaleOn ? 1 : 0,
      );
      if (ok === 0) throw new Error(bridge.lastError());
      return decodeFilterOutput(readFloatOutput());
    },

    evalAlias({ toneHz = 130, rateHz = 200 } = {}) {
      const ok = wasm.signals_alias_eval(toneHz, rateHz);
      if (ok === 0) throw new Error(bridge.lastError());
      return decodeAliasOutput(readFloatOutput());
    },

    evalEpochs({ numTrials = 100, noiseAmp = 2.0, seed = 42 } = {}) {
      const ok = wasm.signals_epochs_eval(numTrials, noiseAmp, seed);
      if (ok === 0) throw new Error(bridge.lastError());
      return decodeEpochsOutput(readFloatOutput());
    },

    evalSync({
      detuneHz = 0.0,
      phaseOffsetDeg = 45.0,
      noiseAmp = 0.0,
      driftStrength = 0.0,
    } = {}) {
      const ok = wasm.signals_sync_eval(detuneHz, phaseOffsetDeg, noiseAmp, driftStrength);
      if (ok === 0) throw new Error(bridge.lastError());
      return decodeSyncOutput(readFloatOutput());
    },
  };
}

export function signalsFromExports(exports) {
  const bridge = bridgeFromExports(exports, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}

export async function loadSignals(
  url = new URL("../../pkg/simbiguity_signals_wasm.wasm", import.meta.url),
) {
  const bridge = await loadBridge(url, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}
