// locomotion-decoders.js — Swimmer and flapping-bird WASM output decoders.

/** Swimmer preset codes matching `simbiguity-locomotion-wasm`. */
export const SWIMMER_PRESETS = Object.freeze({
  trout: 0,
  eel: 1,
  tuna: 2,
});

/** Swimming mode names indexed by numeric code emitted by WASM. */
export const SWIM_MODE_NAMES = Object.freeze(["anguilliform", "carangiform", "thunniform"]);

/** Flyer preset codes matching `simbiguity-locomotion-wasm`. */
export const FLYER_PRESETS = Object.freeze({
  pigeon: 0,
  gull: 1,
  hummingbird: 2,
});

/** Flight evaluation modes accepted by `locomotion_fly_eval`. */
export const FLY_MODES = Object.freeze({
  normal: 0,
  takeoff: 1,
  sequence: 2,
});

/** Flight regime names indexed by numeric code emitted by WASM. */
export const FLIGHT_REGIME_NAMES = Object.freeze(["takeoff", "cruise", "hover", "stall"]);

/** Decodes raw `f64` output from `locomotion_swim_eval` or `locomotion_swim_live_*`. */
export function decodeSwimmerOutput(raw) {
  if (!raw || raw.length < 16) {
    return {
      time: 0,
      position: { x: 0, z: 0 },
      speed: 0,
      tailFreqHz: 0,
      tailAmpM: 0,
      strouhal: 0,
      thrustN: 0,
      dragN: 0,
      powerW: 0,
      efficiency: 0,
      lengthM: 0.3,
      wavelengthM: 0.285,
      mode: "carangiform",
      midline: [],
      envelope: [],
      history: [],
    };
  }
  const time = raw[0];
  const position = { x: raw[1], z: raw[2] };
  const speed = raw[3];
  const tailFreqHz = raw[4];
  const tailAmpM = raw[5];
  const strouhal = raw[6];
  const thrustN = raw[7];
  const dragN = raw[8];
  const powerW = raw[9];
  const efficiency = raw[10];
  const lengthM = raw[11];
  const wavelengthM = raw[12];
  const mode = SWIM_MODE_NAMES[Math.round(raw[13])] ?? "carangiform";
  const nPts = Math.round(raw[14]);

  let idx = 15;
  const midline = new Array(nPts);
  for (let i = 0; i < nPts; i++) {
    midline[i] = { x: raw[idx++], y: raw[idx++] };
  }
  const envelope = new Array(nPts);
  for (let i = 0; i < nPts; i++) {
    envelope[i] = raw[idx++];
  }
  const histLen = Math.round(raw[idx++] ?? 0);
  const history = new Array(histLen);
  for (let i = 0; i < histLen; i++) {
    history[i] = {
      t: raw[idx++],
      speed: raw[idx++],
      strouhal: raw[idx++],
      thrustN: raw[idx++],
    };
  }
  return {
    time,
    position,
    speed,
    tailFreqHz,
    tailAmpM,
    strouhal,
    thrustN,
    dragN,
    powerW,
    efficiency,
    lengthM,
    wavelengthM,
    mode,
    midline,
    envelope,
    history,
  };
}

/** Decodes raw `f64` output from `locomotion_fly_eval` or `locomotion_fly_live_*`. */
export function decodeFlyerOutput(raw) {
  if (!raw || raw.length < 26) {
    return {
      time: 0,
      position: { x: 0, y: 0 },
      velocity: { x: 0, y: 0 },
      airspeed: 0,
      targetSpeed: 0,
      minSpeed: 0,
      pennycuickHz: 0,
      activeHz: 0,
      wingLoading: 0,
      wingspanM: 0.67,
      massKg: 0.4,
      bodyPitchRad: 0,
      liftN: 0,
      dragN: 0,
      thrustN: 0,
      powerW: 0,
      regime: "cruise",
      stalled: false,
      wingAngles: { flapRad: 0, pitchRad: 0, sweepRad: 0, fold: 1, phase: 0 },
      history: [],
    };
  }
  const time = raw[0];
  const position = { x: raw[1], y: raw[2] };
  const velocity = { x: raw[3], y: raw[4] };
  const airspeed = raw[5];
  const targetSpeed = raw[6];
  const minSpeed = raw[7];
  const pennycuickHz = raw[8];
  const activeHz = raw[9];
  const wingLoading = raw[10];
  const wingspanM = raw[11];
  const massKg = raw[12];
  const bodyPitchRad = raw[13];
  const liftN = raw[14];
  const dragN = raw[15];
  const thrustN = raw[16];
  const powerW = raw[17];
  const regime = FLIGHT_REGIME_NAMES[Math.round(raw[18])] ?? "cruise";
  const stalled = raw[19] >= 0.5;
  const wingAngles = {
    flapRad: raw[20],
    pitchRad: raw[21],
    sweepRad: raw[22],
    fold: raw[23],
    phase: raw[24],
  };

  let idx = 25;
  const histLen = Math.round(raw[idx++] ?? 0);
  const history = new Array(histLen);
  for (let i = 0; i < histLen; i++) {
    history[i] = {
      t: raw[idx++],
      x: raw[idx++],
      y: raw[idx++],
      airspeed: raw[idx++],
      liftN: raw[idx++],
      regime: FLIGHT_REGIME_NAMES[Math.round(raw[idx++])] ?? "cruise",
    };
  }
  return {
    time,
    position,
    velocity,
    airspeed,
    targetSpeed,
    minSpeed,
    pennycuickHz,
    activeHz,
    wingLoading,
    wingspanM,
    massKg,
    bodyPitchRad,
    liftN,
    dragN,
    thrustN,
    powerW,
    regime,
    stalled,
    wingAngles,
    history,
  };
}
