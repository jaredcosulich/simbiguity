// state.js — preset metadata and URL-hash state codec for the Caves & Groundwater showcase.

export const PRESET_INFO = Object.freeze({
  hillside: {
    title: "Rain on the hill — water table & hill-foot springs",
    blurb:
      "Steady rainfall infiltrates through CO₂-rich soil into an unconfined limestone aquifer solved with Dupuit finite-volume Darcy flow. Under the ridge the water table mounds upward until it intersects the lower slope, feeding seepage-face springs at the hill foot.",
    caption:
      "Limestone hillside cutaway: saturated blue phreatic zone below the translucent water table, dry bedded rock above, and active springs at the valley foot.",
    chartTitle: "Hillside cross-section: ground surface & water table",
    stepLabel: "+500 yr flow",
    stepYears: 500,
    defaultRain: 650,
    defaultWell: 0,
    defaultSoilPco2: 0.02,
    defaultCavePco2: 0.0005,
  },
  well: {
    title: "Pump a well — Thiem cone of depression (plan view)",
    blurb:
      "A central pumping well withdraws water from a confined limestone aquifer, pulling down a logarithmic Thiem cone of depression (s₁ − s₂ = Q/(2πT)·ln(r₂/r₁)). Increasing pumping deepens the cone and starves the nearby eastern valley spring.",
    caption:
      "Plan-view hydraulic head surface with 0.5 m equipotential rings dipping into the central well casing; eastern spring ribbon shrinks as drawdown grows.",
    chartTitle: "Radial hydraulic head profile across the pumping well",
    stepLabel: "Re-solve steady head",
    stepYears: 10,
    defaultRain: 280,
    defaultWell: 10,
    defaultSoilPco2: 0.015,
    defaultCavePco2: 0.0005,
  },
  karst: {
    title: "Ten thousand years — karst dissolution & breakthrough",
    blurb:
      "CO₂-charged soil water enters a seeded network of hairline limestone fractures. Dreybrodt–Palmer fourth-order kinetics keep water undersaturated deep underground until one slightly wider pathway captures flow via the cubic law (Q ∝ a³) and erupts into a cave conduit with >1,000× flow gain.",
    caption:
      "Cutaway fracture network: hairline fissures compete slowly until breakthrough carves a bold cave passage through the limestone.",
    chartTitle: "Maximum karst conduit aperture along the hillside",
    stepLabel: "+2,000 yr dissolution",
    stepYears: 2000,
    defaultRain: 700,
    defaultWell: 0,
    defaultSoilPco2: 0.02,
    defaultCavePco2: 0.0005,
  },
  chamber: {
    title: "Cave chamber — speleothems over millennia",
    blurb:
      "Inside a dark limestone chamber lit by a warm explorer headlamp, drip water equilibrated at high soil P_CO₂ degasses into lower-CO₂ cave air and deposits wet calcite stalactites and stalagmites at ~0.1 mm/yr. Lowering soil P_CO₂ slows growth; matching cave and soil P_CO₂ stops it completely.",
    caption:
      "Headlamp-lit limestone cavern with wet translucent calcite stalactites, rising candle stalagmites, glistening drips, and a rimstone pool.",
    chartTitle: "Chamber speleothem equilibrium & growth profile",
    stepLabel: "+1,000 yr drips",
    stepYears: 1000,
    defaultRain: 500,
    defaultWell: 0,
    defaultSoilPco2: 0.012,
    defaultCavePco2: 0.0004,
  },
});

function clampNum(val, min, max, fallback) {
  return Number.isFinite(val) ? Math.max(min, Math.min(max, val)) : fallback;
}

/** Parses URL hash parameters into a normalized Caves & Groundwater showcase state. */
export function stateFromHash(hash) {
  const params = new URLSearchParams((hash || "").replace(/^#/, ""));
  const rawPreset = params.get("preset") || params.get("scene");
  const preset = Object.hasOwn(PRESET_INFO, rawPreset) ? rawPreset : "hillside";
  const info = PRESET_INFO[preset];

  const rain = params.has("rain")
    ? clampNum(Number(params.get("rain")), 0, 2500, info.defaultRain)
    : info.defaultRain;
  const wellRate = params.has("wellRate")
    ? clampNum(Number(params.get("wellRate")), 0, 40, info.defaultWell)
    : info.defaultWell;
  const soilPco2 = params.has("soilPco2")
    ? clampNum(Number(params.get("soilPco2")), 0.0004, 0.06, info.defaultSoilPco2)
    : info.defaultSoilPco2;
  const cavePco2 = params.has("cavePco2")
    ? clampNum(Number(params.get("cavePco2")), 0.0003, 0.06, info.defaultCavePco2)
    : info.defaultCavePco2;
  const years = params.has("years")
    ? clampNum(Number(params.get("years")), 0, 20000, 0)
    : 0;
  const still = params.get("still") === "1";

  return { preset, rain, wellRate, soilPco2, cavePco2, years, still };
}

/** Encodes showcase state into a compact URL hash string. */
export function hashFromState(state) {
  const info = PRESET_INFO[state.preset] || PRESET_INFO.hillside;
  const params = new URLSearchParams();
  params.set("preset", state.preset);
  if (Math.abs(state.rain - info.defaultRain) >= 5) {
    params.set("rain", String(Math.round(state.rain)));
  }
  if (Math.abs(state.wellRate - info.defaultWell) >= 0.2) {
    params.set("wellRate", state.wellRate.toFixed(1));
  }
  if (Math.abs(state.soilPco2 - info.defaultSoilPco2) >= 0.0005) {
    params.set("soilPco2", state.soilPco2.toFixed(4));
  }
  if (Math.abs(state.cavePco2 - info.defaultCavePco2) >= 0.0002) {
    params.set("cavePco2", state.cavePco2.toFixed(4));
  }
  if (state.years > 0) params.set("years", String(Math.round(state.years)));
  if (state.still) params.set("still", "1");
  return `#${params.toString()}`;
}
