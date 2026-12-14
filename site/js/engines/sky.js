// sky.js — browser API for simbiguity-sky-wasm (equilibrium tides & harmonic prediction).

import { bridgeFromExports, loadBridge } from "./bridge.js";

/** Export prefix of the sky bridge. */
export const ENGINE = "sky";

/** Browser ABI version spoken by this module (`sky_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of `simbiguity_sky_wasm.wasm`, checked at load time. */
export const EXPORTS = Object.freeze([
  "sky_abi_version",
  "sky_last_error_len",
  "sky_last_error_ptr",
  "sky_night_sky",
  "sky_out_len",
  "sky_out_ptr",
  "sky_tides_equilibrium",
  "sky_tides_equilibrium_bulge_ring",
  "sky_tides_station_constituents",
  "sky_tides_station_predict",
]);

/** Bundled NOAA stations by index accepted by `sky_tides_station_*`. */
export const TIDE_STATIONS = Object.freeze([
  { id: "boston", index: 0, name: "Boston, MA", noaaId: "8443970", regime: "Semidiurnal" },
  { id: "pensacola", index: 1, name: "Pensacola, FL", noaaId: "8729840", regime: "Diurnal" },
  {
    id: "san-francisco",
    index: 2,
    name: "San Francisco, CA",
    noaaId: "9414290",
    regime: "Mixed semidiurnal",
  },
]);

/** Constituent codes by index returned from `sky_tides_station_constituents`. */
export const CONSTITUENT_CODES = Object.freeze([
  "M2",
  "S2",
  "N2",
  "K2",
  "K1",
  "O1",
  "P1",
  "Q1",
  "Nu2",
  "L2",
  "2N2",
  "Mu2",
  "T2",
  "J1",
  "OO1",
  "S1",
  "M4",
  "M6",
  "S4",
  "MS4",
  "Mf",
  "Mm",
  "Ssa",
  "Sa",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the sky WASM bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} [source]
 */
export async function loadSky(
  source = new URL("../../pkg/simbiguity_sky_wasm.wasm", import.meta.url),
) {
  return skyApi(await loadBridge(source, SPEC));
}

/** Wraps already-instantiated exports after ABI checks. */
export function skyFromExports(exports) {
  return skyApi(bridgeFromExports(exports, SPEC));
}

/** Resolves a station id string or numeric index to `0..=2`. Pure. */
export function stationIndex(station) {
  if (typeof station === "number" && Number.isInteger(station)) {
    return Math.max(0, Math.min(TIDE_STATIONS.length - 1, station));
  }
  const found = TIDE_STATIONS.find((s) => s.id === station);
  return found ? found.index : 0;
}

/** Decodes raw `f64` buffer from `sky_tides_equilibrium`. Pure. */
export function decodeEquilibriumOutput(raw) {
  if (!raw || raw.length < 9) {
    throw new RangeError(`equilibrium output needs 9 values, got ${raw ? raw.length : 0}`);
  }
  return {
    totalM: raw[0],
    lunarM: raw[1],
    solarM: raw[2],
    lunarZenithDeg: raw[3],
    solarZenithDeg: raw[4],
    elongationDeg: raw[5],
    moonDistanceKm: raw[6],
    meanLunarAmplitudeM: raw[7],
    meanSolarAmplitudeM: raw[8],
  };
}

/** Decodes raw `f64` buffer from `sky_tides_equilibrium_bulge_ring`. Pure. */
export function decodeBulgeRingOutput(raw) {
  if (!raw || raw.length < 9) {
    throw new RangeError(`bulge ring header needs 9 values, got ${raw ? raw.length : 0}`);
  }
  const n = Math.round(raw[8]);
  const points = new Array(n);
  let idx = 9;
  for (let i = 0; i < n; i++) {
    points[i] = {
      lonDeg: raw[idx++],
      lunarM: raw[idx++],
      solarM: raw[idx++],
      totalM: raw[idx++],
      equatorTotalM: raw[idx++],
    };
  }
  return {
    elongationDeg: raw[0],
    moonSubLonDeg: raw[1],
    sunSubLonDeg: raw[2],
    moonDecDeg: raw[3],
    sunDecDeg: raw[4],
    moonDistanceKm: raw[5],
    equatorRangeM: raw[6],
    latitudeRangeM: raw[7],
    points,
  };
}

/** Decodes raw `f64` buffer from `sky_tides_station_predict`. Pure. */
export function decodeStationPredictOutput(raw) {
  if (!raw || raw.length < 15) {
    throw new RangeError(`station predict header needs 15 values, got ${raw ? raw.length : 0}`);
  }
  let idx = 0;
  const currentHeightM = raw[idx++];
  const datumOffsetM = raw[idx++];
  const formNumber = raw[idx++];
  const latitude = raw[idx++];
  const longitude = raw[idx++];
  const elongationDeg = raw[idx++];
  const equilibriumLunarM = raw[idx++];
  const equilibriumSolarM = raw[idx++];
  const nextHighHours = raw[idx++];
  const nextHighHeightM = raw[idx++];
  const nextLowHours = raw[idx++];
  const nextLowHeightM = raw[idx++];

  const nSamples = Math.round(raw[idx++]);
  const curve = new Array(nSamples);
  for (let i = 0; i < nSamples; i++) {
    curve[i] = { hours: raw[idx++], heightM: raw[idx++] };
  }

  const nExtrema = Math.round(raw[idx++]);
  const extrema = new Array(nExtrema);
  for (let i = 0; i < nExtrema; i++) {
    const kind = raw[idx++] >= 0.5 ? "high" : "low";
    extrema[i] = { kind, hours: raw[idx++], heightM: raw[idx++] };
  }

  const nDays = Math.round(raw[idx++]);
  const lunarDays = new Array(nDays);
  for (let i = 0; i < nDays; i++) {
    lunarDays[i] = { hours: raw[idx++], elongationDeg: raw[idx++] };
  }

  return {
    currentHeightM,
    datumOffsetM,
    formNumber,
    latitude,
    longitude,
    elongationDeg,
    equilibriumLunarM,
    equilibriumSolarM,
    nextHigh: { hours: nextHighHours, heightM: nextHighHeightM },
    nextLow: { hours: nextLowHours, heightM: nextLowHeightM },
    curve,
    extrema,
    lunarDays,
  };
}

/** Decodes raw `f64` buffer from `sky_tides_station_constituents`. Pure. */
export function decodeConstituentsOutput(raw) {
  if (!raw || raw.length < 1) {
    throw new RangeError("constituents output is empty");
  }
  const n = Math.round(raw[0]);
  const list = new Array(n);
  let idx = 1;
  for (let i = 0; i < n; i++) {
    const codeIdx = Math.round(raw[idx++]);
    list[i] = {
      code: CONSTITUENT_CODES[codeIdx] ?? `C${codeIdx}`,
      periodHours: raw[idx++],
      amplitudeM: raw[idx++],
      phaseDeg: raw[idx++],
    };
  }
  return list;
}

/** Decodes raw `f64` buffer from `sky_night_sky`. Pure. */
export function decodeNightSkyOutput(raw) {
  if (!raw || raw.length < 10) {
    throw new RangeError(`night sky output needs 10 values, got ${raw ? raw.length : 0}`);
  }
  return {
    moonAltDeg: raw[0],
    moonAzDeg: raw[1],
    illuminatedFraction: raw[2],
    phaseAngleDeg: raw[3],
    moonLux: raw[4],
    moonLuxHorizontal: raw[5],
    glowLux: raw[6],
    horizontalLux: raw[7],
    colorTempK: raw[8],
    sunElevationDeg: raw[9],
  };
}

function skyApi(bridge) {
  const { exports: w, check } = bridge;

  function readOut(len) {
    const ptr = w.sky_out_ptr();
    return new Float64Array(w.memory.buffer, ptr, len).slice();
  }

  return {
    evalEquilibrium({ year, month, day, hours, latitude, longitude }) {
      const len = check(w.sky_tides_equilibrium(year, month, day, hours, latitude, longitude));
      return decodeEquilibriumOutput(readOut(len));
    },

    evalBulgeRing({ year, month, day, hours, latitude, samples = 96 }) {
      const len = check(
        w.sky_tides_equilibrium_bulge_ring(year, month, day, hours, latitude, samples),
      );
      return decodeBulgeRingOutput(readOut(len));
    },

    evalStation({
      station = "boston",
      year = 2025,
      month = 7,
      day = 1,
      cursorHours = 0,
      spanHours = 720,
      stepHours = 1,
    }) {
      const len = check(
        w.sky_tides_station_predict(
          stationIndex(station),
          year,
          month,
          day,
          cursorHours,
          spanHours,
          stepHours,
        ),
      );
      return decodeStationPredictOutput(readOut(len));
    },

    stationConstituents(station = "boston") {
      const len = check(w.sky_tides_station_constituents(stationIndex(station)));
      return decodeConstituentsOutput(readOut(len));
    },

    evalNightSky({
      year = 2025,
      month = 6,
      day = 12,
      hours = 3.5,
      latitude = 35.65,
      longitude = -83.53,
    } = {}) {
      const len = check(w.sky_night_sky(year, month, day, hours, latitude, longitude));
      return decodeNightSkyOutput(readOut(len));
    },
  };
}
