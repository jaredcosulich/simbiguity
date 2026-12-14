export const DEFAULT_STATE = Object.freeze({
  panel: "parcel",
  preset: "fair-cumulus",
  // Parcel panel
  surfaceTempC: 25.0,
  surfaceDewPointC: 15.0,
  envLapseKPerKm: 6.8,
  capAltitudeM: 2600.0,
  capStrengthC: 3.5,
  tropopauseM: 11500.0,
  // Night panel
  initialSurfaceC: 14.0,
  initialAirC: 15.0,
  nightDewPointC: 11.5,
  netLongwave: 72.0,
  cloudCover: 0.0,
  windSpeed: 0.5,
  nightHours: 10.0,
  inspectHour: 10.0,
  // Jar panel
  jarWaterTempC: 32.0,
  jarAirTempC: 26.0,
  jarLidTempC: 14.0,
  jarInitialRh: 0.35,
  jarMinutes: 45.0,
});

export const PRESETS = Object.freeze({
  "fair-cumulus": {
    panel: "parcel",
    summary:
      "Fair-weather cumulus afternoon (T = 25 °C, T_d = 15 °C): rising air hits its lifting condensation level near 1,250 m (Espy's 125 m/°C rule), forming flat-based puffs capped low by a subsidence inversion around 2.8 km.",
    values: {
      surfaceTempC: 25.0,
      surfaceDewPointC: 15.0,
      envLapseKPerKm: 6.8,
      capAltitudeM: 2600.0,
      capStrengthC: 3.5,
      tropopauseM: 11500.0,
    },
  },
  thunderhead: {
    panel: "parcel",
    summary:
      "Hot humid afternoon (T = 32 °C, T_d = 23 °C): moist air condenses low (~1,125 m), latent heat keeps the parcel warmer than the 6.8 K/km environment, building large CAPE (> 3,000 J/kg) and a towering cumulonimbus anvil to the tropopause.",
    values: {
      surfaceTempC: 32.0,
      surfaceDewPointC: 23.0,
      envLapseKPerKm: 6.8,
      capAltitudeM: 0.0,
      capStrengthC: 0.0,
      tropopauseM: 11500.0,
    },
  },
  "dry-afternoon": {
    panel: "parcel",
    summary:
      "Dry desert afternoon (T = 36 °C, T_d = 8 °C): the 28 °C dew-point spread pushes the LCL above 3.5 km, leaving high dry cloud bases and little convective energy.",
    values: {
      surfaceTempC: 36.0,
      surfaceDewPointC: 8.0,
      envLapseKPerKm: 7.0,
      capAltitudeM: 0.0,
      capStrengthC: 0.0,
      tropopauseM: 11500.0,
    },
  },
  "stable-isothermal": {
    panel: "parcel",
    summary:
      "Stable isothermal profile (0 K/km): any lifted parcel cools immediately below the surrounding air, producing zero CAPE and clear skies.",
    values: {
      surfaceTempC: 20.0,
      surfaceDewPointC: 10.0,
      envLapseKPerKm: 0.0,
      capAltitudeM: 0.0,
      capStrengthC: 0.0,
      tropopauseM: 11500.0,
    },
  },
  "clear-night": {
    panel: "night",
    summary:
      "Clear calm night (72 W/m² net longwave loss, 0.5 m/s breeze): grass radiates past the 11.5 °C dew point before midnight so dew beads on the blades, then the 2 m air layer saturates into dense radiation fog by dawn.",
    values: {
      initialSurfaceC: 14.0,
      initialAirC: 15.0,
      nightDewPointC: 11.5,
      netLongwave: 72.0,
      cloudCover: 0.0,
      windSpeed: 0.5,
      nightHours: 10.0,
      inspectHour: 10.0,
    },
  },
  "frosty-night": {
    panel: "night",
    summary:
      "Freezing clear night (T_air = 3 °C, T_d = −0.5 °C): radiative cooling drives the grass surface below 0 °C and past the frost point, depositing hoar frost instead of liquid dew.",
    values: {
      initialSurfaceC: 2.0,
      initialAirC: 3.0,
      nightDewPointC: -0.5,
      netLongwave: 72.0,
      cloudCover: 0.0,
      windSpeed: 0.4,
      nightHours: 10.0,
      inspectHour: 10.0,
    },
  },
  "cloudy-blanket": {
    panel: "night",
    summary:
      "Overcast blanket (90% cloud cover): clouds trap longwave radiation so the grass stays warmer than the dew point — zero dew forms and the air remains clear.",
    values: {
      initialSurfaceC: 14.0,
      initialAirC: 15.0,
      nightDewPointC: 11.5,
      netLongwave: 72.0,
      cloudCover: 0.9,
      windSpeed: 0.8,
      nightHours: 10.0,
      inspectHour: 10.0,
    },
  },
  "breezy-night": {
    panel: "night",
    summary:
      "Breezy clear night (4.0 m/s wind): turbulent mixing brings warmer air down from aloft, preventing the surface air layer from saturating into radiation fog.",
    values: {
      initialSurfaceC: 14.0,
      initialAirC: 15.0,
      nightDewPointC: 11.5,
      netLongwave: 72.0,
      cloudCover: 0.0,
      windSpeed: 4.0,
      nightHours: 10.0,
      inspectHour: 10.0,
    },
  },
  "warm-cool-lid": {
    panel: "jar",
    summary:
      "Warm water (32 °C) under a cold lid (14 °C): evaporation drives headspace vapour pressure above e_s(14 °C) = 16 hPa, misting the cold lid and cycling droplets back into the pool.",
    values: {
      jarWaterTempC: 32.0,
      jarAirTempC: 26.0,
      jarLidTempC: 14.0,
      jarInitialRh: 0.35,
      jarMinutes: 45.0,
    },
  },
  "isothermal-eq": {
    panel: "jar",
    summary:
      "Isothermal sealed jar (22 °C throughout, starting at 30% RH): liquid water evaporates by the Magnus law until vapour pressure equals e_s(22 °C) and relative humidity settles at 100.0%.",
    values: {
      jarWaterTempC: 22.0,
      jarAirTempC: 22.0,
      jarLidTempC: 22.0,
      jarInitialRh: 0.3,
      jarMinutes: 45.0,
    },
  },
  "warm-lid-clear": {
    panel: "jar",
    summary:
      "Warm lid (30 °C) above 24 °C water: the lid stays above the headspace dew point, so e never exceeds e_s(T_lid) and the glass stays clear.",
    values: {
      jarWaterTempC: 24.0,
      jarAirTempC: 26.0,
      jarLidTempC: 30.0,
      jarInitialRh: 0.25,
      jarMinutes: 45.0,
    },
  },
});

export function defaultPresetForPanel(panel) {
  if (panel === "night") return "clear-night";
  if (panel === "jar") return "warm-cool-lid";
  return "fair-cumulus";
}

export function applyPreset(state, presetKey) {
  const preset = PRESETS[presetKey];
  if (!preset) return { ...state };
  return {
    ...state,
    panel: preset.panel,
    preset: presetKey,
    ...preset.values,
  };
}

function clamp(v, lo, hi) {
  return Math.min(hi, Math.max(lo, v));
}

export function parseHash(hashStr) {
  let state = { ...DEFAULT_STATE };
  const raw = (hashStr || "").replace(/^#/, "");
  if (!raw) return state;
  const params = new URLSearchParams(raw);

  const preset = params.get("preset");
  if (preset && PRESETS[preset]) {
    state = applyPreset(state, preset);
  }
  const panel = params.get("panel");
  if (panel === "parcel" || panel === "night" || panel === "jar") {
    if (!preset || PRESETS[preset]?.panel !== panel) {
      state = applyPreset(state, defaultPresetForPanel(panel));
    }
  }

  const num = (key, target, lo, hi) => {
    if (!params.has(key)) return;
    const v = Number(params.get(key));
    if (Number.isFinite(v)) state[target] = clamp(v, lo, hi);
  };

  num("t", "surfaceTempC", 0, 40);
  num("td", "surfaceDewPointC", -10, 32);
  num("lapse", "envLapseKPerKm", 0, 9.2);
  num("cap", "capStrengthC", 0, 6);
  num("lw", "netLongwave", 10, 110);
  num("cloud", "cloudCover", 0, 1);
  num("wind", "windSpeed", 0.1, 5.0);
  num("ntd", "nightDewPointC", -5, 14);
  num("hour", "inspectHour", 0, 10);
  num("tw", "jarWaterTempC", 5, 45);
  num("ta", "jarAirTempC", 5, 45);
  num("tl", "jarLidTempC", 2, 40);
  num("rh", "jarInitialRh", 0.1, 0.95);

  if (state.surfaceDewPointC > state.surfaceTempC) {
    state.surfaceDewPointC = state.surfaceTempC;
  }
  if (state.capStrengthC > 0 && state.capAltitudeM <= 0) {
    state.capAltitudeM = 2600.0;
  }
  return state;
}

export function serializeHash(state) {
  const params = new URLSearchParams();
  params.set("panel", state.panel);
  params.set("preset", state.preset);
  if (state.panel === "parcel") {
    params.set("t", state.surfaceTempC.toFixed(1));
    params.set("td", state.surfaceDewPointC.toFixed(1));
    params.set("lapse", state.envLapseKPerKm.toFixed(1));
    if (state.capStrengthC > 0) params.set("cap", state.capStrengthC.toFixed(1));
  } else if (state.panel === "night") {
    params.set("lw", state.netLongwave.toFixed(0));
    params.set("cloud", state.cloudCover.toFixed(2));
    params.set("wind", state.windSpeed.toFixed(1));
    params.set("ntd", state.nightDewPointC.toFixed(1));
    params.set("hour", state.inspectHour.toFixed(1));
  } else {
    params.set("tw", state.jarWaterTempC.toFixed(0));
    params.set("ta", state.jarAirTempC.toFixed(0));
    params.set("tl", state.jarLidTempC.toFixed(0));
    params.set("rh", state.jarInitialRh.toFixed(2));
  }
  return `#${params.toString()}`;
}
