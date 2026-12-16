// state.js — URL hash state parsing, preset metadata, and serialization for
// the interactive 3D Hurricanes showcase.

/** Metadata and default parameters for each hurricane showcase preset. */
export const PRESET_INFO = Object.freeze({
  orbit: {
    title: "Category 4 hurricane from orbit",
    blurb: "A mature Category 4 tropical cyclone over a 29 °C Caribbean sea: logarithmic-spiral rainbands wrap counterclockwise into a sharp Holland eyewall around a clear eye, with HDR sunlit cloud tops casting shadows across the wind-roughened ocean.",
    caption: "Drag to orbit, scroll to zoom. Switch to Inside the Eye to drop into the calm 3 km stadium wall.",
    defaultSst: 29.0,
    defaultOutflow: -55.3,
    defaultLat: 20.0,
    defaultSpeed: 4.5,
    defaultView: "orbit",
    defaultLandfall: false,
    defaultHours: 0,
  },
  eye: {
    title: "Inside the calm eye — the stadium effect",
    blurb: "Standing at 3 km equivalent altitude inside the calm eye (r < 0.5 R_max): winds drop near zero while the towering cumulonimbus eyewall rings the horizon under vivid blue sky overhead.",
    caption: "Drag to look 360° around the sloping eyewall stadium; scroll to adjust altitude.",
    defaultSst: 29.0,
    defaultOutflow: -55.3,
    defaultLat: 20.0,
    defaultSpeed: 4.5,
    defaultView: "eye",
    defaultLandfall: false,
    defaultHours: 0,
  },
  "sst-warm": {
    title: "Sea-surface temperature & Emanuel potential intensity",
    blurb: "Warm 31 °C water raises air–sea enthalpy disequilibrium (computed via simbiguity-weather Clausius–Clapeyron thermodynamics) and pushes Emanuel's potential intensity higher; the storm deepens toward the new speed limit over warm water.",
    caption: "Drag SST (24–33 °C) or Outflow Temperature (−80 to −45 °C) to see potential intensity shift in real time.",
    defaultSst: 31.0,
    defaultOutflow: -65.0,
    defaultLat: 20.0,
    defaultSpeed: 4.0,
    defaultView: "orbit",
    defaultLandfall: false,
    defaultHours: 18,
  },
  landfall: {
    title: "Landfall decay & coastal storm surge",
    blurb: "Steering the storm ashore cuts off the warm ocean enthalpy supply: maximum winds decay along the Kaplan–DeMaria (1995) curve, the eye fills and rainbands fray, while inverse-barometer rise plus onshore shelf wind setup peak at the marked coastal town on the right-front quadrant.",
    caption: "Watch the storm cross the eastern coastline as central pressure rises and coastal surge peaks at the red beacon.",
    defaultSst: 29.0,
    defaultOutflow: -55.3,
    defaultLat: 20.0,
    defaultSpeed: 7.5,
    defaultView: "orbit",
    defaultLandfall: true,
    defaultHours: 6,
  },
  southern: {
    title: "Southern Hemisphere (−20° S) — clockwise spin",
    blurb: "South of the equator the Coriolis parameter f = 2 Ω sin φ reverses sign (f < 0), flipping gradient-wind circulation clockwise and reversing the spiral rainband winding and peak translation-asymmetry quadrant.",
    caption: "Compare the clockwise spiral and negative relative vorticity against the Northern Hemisphere orbit view.",
    defaultSst: 29.0,
    defaultOutflow: -55.3,
    defaultLat: -20.0,
    defaultSpeed: 4.5,
    defaultView: "orbit",
    defaultLandfall: false,
    defaultHours: 0,
  },
  equator: {
    title: "On the equator (0°) — Coriolis vanishes (f = 0)",
    blurb: "At latitude 0° the vertical component of planetary rotation is zero (f = 2 Ω sin 0° = 0). Without Coriolis deflection, surface inflow cannot spin up into gradient-wind balance, leaving only disorganized tropical cloud clusters.",
    caption: "Slide latitude away from 0° to restore Coriolis deflection and allow cyclonic spin-up.",
    defaultSst: 29.0,
    defaultOutflow: -55.3,
    defaultLat: 0.0,
    defaultSpeed: 4.0,
    defaultView: "orbit",
    defaultLandfall: false,
    defaultHours: 12,
  },
});

const VALID_PRESETS = new Set(Object.keys(PRESET_INFO));

function clampNum(raw, min, max, fallback) {
  if (raw === null || raw === undefined || raw === "") return fallback;
  const v = Number(raw);
  if (!Number.isFinite(v)) return fallback;
  return Math.max(min, Math.min(max, v));
}

function parseBool(raw, fallback) {
  if (raw === null || raw === undefined || raw === "") return fallback;
  if (raw === "1" || raw === "true" || raw === "yes") return true;
  if (raw === "0" || raw === "false" || raw === "no") return false;
  return fallback;
}

/** Parses URL hash (e.g. `#preset=landfall&landfall=1&hours=12&still=1`) into demo state. */
export function stateFromHash(hash) {
  const clean = (hash || "").replace(/^#/, "");
  const params = new URLSearchParams(clean);
  const rawPreset = params.get("preset") || "orbit";
  const preset = VALID_PRESETS.has(rawPreset) ? rawPreset : "orbit";
  const info = PRESET_INFO[preset];

  const viewRaw = params.get("view");
  const view = viewRaw === "eye" || viewRaw === "orbit" ? viewRaw : info.defaultView;

  return {
    preset,
    sst: clampNum(params.get("sst"), 22, 34, info.defaultSst),
    outflow: clampNum(params.get("outflow"), -85, -40, info.defaultOutflow),
    lat: clampNum(params.get("lat"), -45, 45, info.defaultLat),
    speed: clampNum(params.get("speed"), 0, 15, info.defaultSpeed),
    view,
    landfall: parseBool(params.get("landfall"), info.defaultLandfall),
    hours: clampNum(params.get("hours"), 0, 96, info.defaultHours),
    still: parseBool(params.get("still"), false),
  };
}

/** Serializes demo state into a compact URL hash string. */
export function hashFromState(state) {
  const info = PRESET_INFO[state.preset] || PRESET_INFO.orbit;
  const p = new URLSearchParams();
  p.set("preset", state.preset);
  if (Math.abs(state.sst - info.defaultSst) > 0.05) p.set("sst", state.sst.toFixed(1));
  if (Math.abs(state.outflow - info.defaultOutflow) > 0.05) p.set("outflow", state.outflow.toFixed(1));
  if (Math.abs(state.lat - info.defaultLat) > 0.05) p.set("lat", state.lat.toFixed(1));
  if (Math.abs(state.speed - info.defaultSpeed) > 0.05) p.set("speed", state.speed.toFixed(1));
  if (state.view !== info.defaultView) p.set("view", state.view);
  if (state.landfall !== info.defaultLandfall) p.set("landfall", state.landfall ? "1" : "0");
  if (state.hours > 0 && state.hours !== info.defaultHours) p.set("hours", String(Math.round(state.hours)));
  if (state.still) p.set("still", "1");
  return `#${p.toString()}`;
}
