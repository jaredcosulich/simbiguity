// state.js — preset metadata and URL-hash state codec for the Frozen Lake &
// Polar Sea showcase.

export const PRESET_INFO = Object.freeze({
  turnover: {
    title: "Autumn turnover — why lakes freeze from the top while the bed stays at 4 °C",
    blurb:
      "Fresh water reaches its maximum density at 3.98 °C (Tanaka 2001). As autumn air cools the surface down toward 4 °C, denser surface water sinks and mixes the whole column uniformly. Below 3.98 °C, colder water becomes lighter and floats — locking in inverse stratification with 0 °C water under new ice and 4 °C water resting on the bed.",
    caption:
      "Front cutaway shows the vertical temperature profile from icy 0 °C water beneath the growing slab to warm 3.98 °C water at the bed.",
    chartTitle: "Water-column temperature profile (0–12 m)",
    defaultTemp: -8.0,
    defaultWind: 4.0,
    defaultSnow: 0.0,
    defaultSalinity: 0.0,
    defaultLoad: "person",
    defaultThickness: null,
  },
  "black-ice": {
    title: "First black ice — clear congelation ice, trapped bubbles & Stefan growth",
    blurb:
      "Calm, snow-free cold grows clear black congelation ice (IOR = 1.31) straight down into 0 °C water via Stefan's square-root law (k = 2.2 W/m·K). Trapped gas bubbles freeze into stacked strings and thermal stress etches bright cracks, while walker, snowmobile, and car markers track Gold's bearing limits.",
    caption:
      "Glassy black ice shows the dark water and rising methane bubble strings below; green/red markers track Gold's P = A·h² thresholds.",
    chartTitle: "Temperature profile & Stefan / Anderson growth",
    defaultTemp: -12.0,
    defaultWind: 2.0,
    defaultSnow: 0.0,
    defaultSalinity: 0.0,
    defaultLoad: "person",
    defaultThickness: null,
  },
  "snow-flood": {
    title: "Snow on the ice — thermal blanket and slush flooding into white snow-ice",
    blurb:
      "Snow conducts heat ~11× more slowly than clear ice (10 cm of snow insulates like 1.10 m of ice), slowing basal freeze. When snow depth exceeds the buoyancy threshold h_i·(ρ_w − ρ_i)/ρ_s, the ice sinks below the waterline, lake water floods the snow base, and slush refreezes as opaque white snow-ice (half bearing strength).",
    caption:
      "Wind-drifted snow slows freezing and depresses freeboard below zero; flooded slush refreezes into white snow-ice patches.",
    chartTitle: "Water-column profile under insulating snow",
    defaultTemp: -10.0,
    defaultWind: 5.0,
    defaultSnow: 4.0,
    defaultSalinity: 0.0,
    defaultLoad: "snowmobile",
    defaultThickness: null,
  },
  "safe-load": {
    title: "Is it safe? — Gold's bearing-capacity rule (P = A·h²)",
    blurb:
      "Drag the ice-thickness slider to watch Gold's (1971) recommended bearing limit (A = 3.5 kg/cm², with white snow-ice counted at half thickness) cross each threshold: walker (~10 cm), snowmobile (~13.1 cm), and passenger car (20 cm, 1400 kg). Educational physics model — not real-world ice safety advice.",
    caption:
      "Walker, snowmobile, and car turn green or red as effective ice thickness crosses Gold's conservative A = 3.5 kg/cm² thresholds.",
    chartTitle: "Vertical temperature & inverse stratification",
    defaultTemp: -12.0,
    defaultWind: 2.5,
    defaultSnow: 0.0,
    defaultSalinity: 0.0,
    defaultLoad: "car",
    defaultThickness: 15.0,
  },
  "polar-sea": {
    title: "Polar sea — −1.92 °C freezing, sinking brine, pressure ridges & steaming leads",
    blurb:
      "At 35 psu (above the 24.7 psu crossover), seawater freezes at −1.92 °C (UNESCO 1983) with no 4 °C bottom layer. Freezing rejects salt that sinks in dense haline plumes while brine volume crosses Golden's 5% permeability 'rule of fives'. Onshore wind (+m/s) piles floes into ridges; offshore wind (−m/s) tears open steaming leads.",
    caption:
      "Jagged pressure ridges pile along the polar cape while open leads vent Arctic sea-smoke fog; cutaway shows brine streamers below.",
    chartTitle: "Polar column temperature & salinity profile",
    defaultTemp: -18.0,
    defaultWind: 12.0,
    defaultSnow: 0.5,
    defaultSalinity: 35.0,
    defaultLoad: "all",
    defaultThickness: null,
  },
});

const VALID_LOADS = new Set(["all", "person", "snowmobile", "car", "truck"]);

/** Parses URL hash parameters into a normalized frozen-lake showcase state. */
export function stateFromHash(hash) {
  const params = new URLSearchParams((hash || "").replace(/^#/, ""));
  const rawPreset = params.get("preset");
  const preset = Object.hasOwn(PRESET_INFO, rawPreset) ? rawPreset : "black-ice";
  const info = PRESET_INFO[preset];

  const num = (key, min, max, fallback) => {
    if (!params.has(key)) return fallback;
    const v = Number(params.get(key));
    return Number.isFinite(v) ? Math.max(min, Math.min(max, v)) : fallback;
  };

  const temp = num("temp", -35, 10, info.defaultTemp);
  const wind = num("wind", -20, 20, info.defaultWind);
  const snow = num("snow", 0, 20, info.defaultSnow);
  const salinity = num("salinity", 0, 40, info.defaultSalinity);
  const speed = num("speed", 0.25, 10, 1.0);
  const thickness = params.has("thickness")
    ? num("thickness", 0, 60, info.defaultThickness ?? 15)
    : info.defaultThickness;
  const snowDepth = params.has("snowDepth") ? num("snowDepth", 0, 50, null) : null;
  const days = params.has("days") ? num("days", 0, 60, 0) : 0;

  const rawLoad = params.get("load");
  const load = VALID_LOADS.has(rawLoad) ? rawLoad : info.defaultLoad;
  const still = params.get("still") === "1";

  return {
    preset,
    temp,
    wind,
    snow,
    salinity,
    load,
    speed,
    thickness,
    snowDepth,
    days,
    still,
  };
}

/** Encodes showcase state into a compact URL hash string. */
export function hashFromState(state) {
  const info = PRESET_INFO[state.preset] || PRESET_INFO["black-ice"];
  const params = new URLSearchParams();
  params.set("preset", state.preset);
  if (Math.abs(state.temp - info.defaultTemp) >= 0.4) {
    params.set("temp", state.temp.toFixed(1));
  }
  if (Math.abs(state.wind - info.defaultWind) >= 0.4) {
    params.set("wind", state.wind.toFixed(1));
  }
  if (Math.abs(state.snow - info.defaultSnow) >= 0.1) {
    params.set("snow", state.snow.toFixed(1));
  }
  if (Math.abs(state.salinity - info.defaultSalinity) >= 0.4) {
    params.set("salinity", state.salinity.toFixed(1));
  }
  if (state.load !== info.defaultLoad) {
    params.set("load", state.load);
  }
  if (state.thickness !== null && state.thickness !== info.defaultThickness) {
    params.set("thickness", state.thickness.toFixed(1));
  }
  if (state.snowDepth !== null) {
    params.set("snowDepth", state.snowDepth.toFixed(1));
  }
  if (Math.abs(state.speed - 1.0) >= 0.1) {
    params.set("speed", state.speed.toFixed(2));
  }
  if (state.still) params.set("still", "1");
  return `#${params.toString()}`;
}
