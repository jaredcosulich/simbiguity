// rhythms-fireflies.js — firefly swarm decoder and WASM bridge methods for simbiguity-rhythms-wasm.

/** Decodes raw output from `rhythms_fireflies_*`. */
export function decodeFirefliesOutput(raw) {
  if (!raw || raw.length < 9) {
    throw new RangeError(`fireflies output needs at least 9 values, got ${raw ? raw.length : 0}`);
  }
  const [time, r, psi, meanFreqHz, torchPhaseRaw, torchFlash, fieldSize, nRaw] = raw;
  const n = Math.round(nRaw);
  const fireflies = new Array(n);
  let idx = 8;
  for (let i = 0; i < n; i++) {
    fireflies[i] = {
      x: raw[idx++],
      y: raw[idx++],
      z: raw[idx++],
      phase: raw[idx++],
      flash: raw[idx++],
      freqHz: raw[idx++],
    };
  }
  const histLen = Math.round(raw[idx++]);
  const history = new Array(histLen);
  for (let i = 0; i < histLen; i++) {
    history[i] = {
      t: raw[idx++],
      r: raw[idx++],
      flashFraction: raw[idx++],
      meanFreqHz: raw[idx++],
    };
  }
  return {
    time,
    r,
    psi,
    meanFreqHz,
    torchPhase: Number.isFinite(torchPhaseRaw) ? torchPhaseRaw : null,
    torchFlash,
    fieldSize,
    fireflies,
    history,
  };
}

/** Builds the firefly swarm API methods attached to `rhythmsApi`. */
export function firefliesMethods(bridge, readOut) {
  const w = bridge.exports;

  return {
    evalFireflies({
      n = 160,
      fieldSize = 60.0,
      epsilon = 0.03,
      visibilityRadius = 100.0,
      adaptationRate = 0.0,
      torchEnabled = false,
      torchPeriod = 1.0,
      occluderEnabled = false,
      duration = 40.0,
      dt = 0.02,
      seed = 42,
    } = {}) {
      bridge.check(
        w.rhythms_fireflies_eval(
          n,
          fieldSize,
          epsilon,
          visibilityRadius,
          adaptationRate,
          torchEnabled ? 1 : 0,
          torchPeriod,
          occluderEnabled ? 1 : 0,
          duration,
          dt,
          BigInt(seed),
        ),
      );
      return decodeFirefliesOutput(readOut());
    },

    initLiveFireflies({
      n = 160,
      fieldSize = 60.0,
      epsilon = 0.03,
      visibilityRadius = 100.0,
      adaptationRate = 0.0,
      torchEnabled = false,
      torchPeriod = 1.0,
      occluderEnabled = false,
      seed = 42,
    } = {}) {
      bridge.check(
        w.rhythms_fireflies_live_init(
          n,
          fieldSize,
          epsilon,
          visibilityRadius,
          adaptationRate,
          torchEnabled ? 1 : 0,
          torchPeriod,
          occluderEnabled ? 1 : 0,
          BigInt(seed),
        ),
      );
      return decodeFirefliesOutput(readOut());
    },

    stepLiveFireflies({
      epsilon = 0.03,
      visibilityRadius = 100.0,
      adaptationRate = 0.0,
      torchEnabled = false,
      torchPeriod = 1.0,
      occluderEnabled = false,
      steps = 1,
      dt = 0.02,
    } = {}) {
      bridge.check(
        w.rhythms_fireflies_live_step(
          epsilon,
          visibilityRadius,
          adaptationRate,
          torchEnabled ? 1 : 0,
          torchPeriod,
          occluderEnabled ? 1 : 0,
          steps,
          dt,
        ),
      );
      return decodeFirefliesOutput(readOut());
    },

    pulseFirefliesTorch({ strength = 0.14, dt = 0.02 } = {}) {
      bridge.check(w.rhythms_fireflies_torch_pulse(strength, dt));
      return decodeFirefliesOutput(readOut());
    },
  };
}
