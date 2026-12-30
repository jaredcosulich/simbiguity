// state.js — URL hash parsing and scene metadata for the moisture demo.
// Keeps hash state pure and unit-testable without a browser DOM.

export const SCENE_SLUGS = Object.freeze(["paper", "cloth", "glass", "plaster"]);
export const LIQUID_SLUGS = Object.freeze(["water", "tea", "coffee", "ink"]);

export const SCENE_INFO = Object.freeze({
  paper: {
    title: "Ink drop on paper — capillary wicking along the grain",
    blurb:
      "Machine-made paper has cellulose fibres aligned along the grain, so capillary diffusivity is higher horizontally than vertically. Click anywhere on the sheet to drip ink, tea, coffee or water and watch it wick into an elongated wet patch.",
    defaultLiquid: "ink",
    defaultSpeed: 10,
    caption: "Click the paper to drip · drag to orbit · scroll to zoom.",
  },
  cloth: {
    title: "Tea spill on a cotton napkin — drying to a coffee ring",
    blurb:
      "As water evaporates faster along the dry-bordered perimeter of the spill (Deegan et al., 1997), capillary flow draws liquid outward from the wet centre to replenish the rim, carrying dissolved tannin with it until it precipitates into a dark ring.",
    defaultLiquid: "tea",
    defaultSpeed: 30,
    caption: "Click the napkin to add spills · watch the wet dark patch lighten and leave a ring.",
  },
  glass: {
    title: "Drops on window glass — beading without soaking in",
    blurb:
      "Window glass has zero open porosity (porous: None in the material catalog). Drops sit on top as glossy surface beads while absorbed pore moisture stays strictly 0.000 µL.",
    defaultLiquid: "tea",
    defaultSpeed: 10,
    caption: "Click the glass to drop beads · absorbed pore water stays 0.000 µL.",
  },
  plaster: {
    title: "Damp lime-plaster wall — warm dry room vs cold humid room",
    blurb:
      "Left panel sits in a warm, dry room (28 °C, 25 % RH, VPD 2.84 kPa); right panel sits in a cold, humid room (10 °C, 80 % RH, VPD 0.25 kPa). Both start 85 % saturated — Magnus vapour-pressure deficit makes the warm wall dry over 10× faster.",
    defaultLiquid: "water",
    defaultSpeed: 60,
    caption: "Left: warm & dry (adjustable below) · Right: cold & humid (10 °C, 80 % RH).",
  },
});

export function stateFromHash(hash) {
  const raw = (hash || "").replace(/^#/, "");
  const params = new URLSearchParams(raw);
  const scene = SCENE_SLUGS.includes(params.get("scene")) ? params.get("scene") : "cloth";
  const info = SCENE_INFO[scene];
  const liquid = LIQUID_SLUGS.includes(params.get("liquid"))
    ? params.get("liquid")
    : info.defaultLiquid;
  const tRaw = Number(params.get("t"));
  const t = Number.isFinite(tRaw) && tRaw > 0 ? Math.min(tRaw, 7200) : 0;
  const speedRaw = Number(params.get("speed"));
  const speed = Number.isFinite(speedRaw) && speedRaw > 0 ? speedRaw : info.defaultSpeed;
  const still = params.get("still") === "1" || t > 0;
  return { scene, liquid, t, speed, still };
}

export function hashFromState(state) {
  const params = new URLSearchParams();
  if (state.scene && state.scene !== "cloth") params.set("scene", state.scene);
  else if (state.scene) params.set("scene", state.scene);
  const info = SCENE_INFO[state.scene] || SCENE_INFO.cloth;
  if (state.liquid && state.liquid !== info.defaultLiquid) params.set("liquid", state.liquid);
  if (state.t > 0) params.set("t", String(Math.round(state.t)));
  if (state.still && state.t === 0) params.set("still", "1");
  const str = params.toString();
  return str ? `#${str}` : "";
}

export function formatDuration(seconds) {
  if (!Number.isFinite(seconds) || seconds < 0) return "0 s";
  if (seconds < 120) return `${seconds.toFixed(1)} s`;
  const mins = seconds / 60;
  if (mins < 120) return `${mins.toFixed(1)} min`;
  return `${(mins / 60).toFixed(2)} h`;
}

/** Maximum wall-clock frame delta (seconds) fed into one live simulation advance. */
export const MAX_FRAME_DT_S = 0.1;

/**
 * Computes simulated seconds to advance on a single animation frame while
 * keeping simulated-seconds-per-wall-second equal to `speed`. Pure.
 * @param {number} dtSeconds
 * @param {number} speed
 */
export function frameStepSeconds(dtSeconds, speed) {
  if (!Number.isFinite(dtSeconds) || dtSeconds <= 0) return 0;
  if (!Number.isFinite(speed) || speed <= 0) return 0;
  return Math.min(dtSeconds, MAX_FRAME_DT_S) * speed;
}

/** Advances `sim` by `seconds` in deterministic 120 s chunks for URL-seeded scenes. */
export function warmUpSimulation(sim, seconds) {
  if (!Number.isFinite(seconds) || seconds <= 0) return;
  let remaining = seconds;
  while (remaining > 0) {
    const chunk = Math.min(remaining, 120);
    sim.advance(chunk);
    remaining -= chunk;
  }
}
