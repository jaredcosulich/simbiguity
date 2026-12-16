// state.js — URL-hash state and scenario metadata for the 3D wind field demo.

export const SCENE_INFO = Object.freeze({
  calm: {
    title: "A calm morning — gentle breeze, smooth streamlines, quiet meadow",
    blurb: "In a light 3 m/s westerly breeze, surface friction slows air near the ground along the logarithmic boundary layer u(z) = (u*/κ)·ln(z/z₀). Grass blades barely tilt and streamlines glide smoothly across the valley.",
    caption: "Drag to orbit · Scroll to zoom · Smooth sky-cyan streamlines follow the gentle valley contour.",
    defaultSpeed: 3.0,
    defaultDir: 265,
    defaultRoughness: 0.03,
  },
  gusty: {
    title: "A gusty afternoon — Kaimal gust patches rolling across the meadow",
    blurb: "Seeded Kaimal-spectrum turbulence (σ_u / u* ≈ 2.4) synthesized via 2D FFT advects downwind at the mean wind speed (Taylor's frozen turbulence). Bright gust fronts sweep across the meadow, bending waves of grass in their path.",
    caption: "Watch sunlit gust patches and swaying grass waves travel downwind from left to right at the mean wind speed.",
    defaultSpeed: 10.5,
    defaultDir: 260,
    defaultRoughness: 0.03,
  },
  ridge: {
    title: "Wind over a ridge — fast at the crest, sheltered in the lee",
    blurb: "Sherman's mass-consistent variational projection enforces zero discrete divergence (≤ 10⁻⁶ s⁻¹) over the ridge: compressed flow accelerates over the crest (Taylor–Lee speed-up ΔS ≈ 1.6·H/L, warm gold) and slows in the sheltered lee pocket behind it.",
    caption: "Amber-gold streamlines mark crest speed-up (+30 %+); the downwind hollow behind the ridge stays calm and sheltered.",
    defaultSpeed: 11.0,
    defaultDir: 270,
    defaultRoughness: 0.03,
  },
  forest: {
    title: "Forest edge — wind dropping sharply where surface roughness jumps",
    blurb: "Moving from open meadow grass (z₀ = 0.03 m) into a mature forest canopy (z₀ = 1.0 m, d = 8 m) increases surface drag and lifts the boundary layer. Near-ground wind drops sharply inside the trees while upper air rides over the canopy.",
    caption: "Compare brisk flow bending the open upwind meadow (left) against slowed sheltered air inside the forest stand (right).",
    defaultSpeed: 10.0,
    defaultDir: 270,
    defaultRoughness: 1.0,
  },
});

const VALID_SCENES = new Set(Object.keys(SCENE_INFO));

export function stateFromHash(hash) {
  const params = new URLSearchParams((hash || "").replace(/^#/, ""));
  const rawScene = params.get("scene") || "ridge";
  const scene = VALID_SCENES.has(rawScene) ? rawScene : "ridge";
  const info = SCENE_INFO[scene];
  const rawSpeed = params.get("speed");
  const speed = rawSpeed !== null && Number.isFinite(Number(rawSpeed))
    ? Math.max(0, Math.min(25, Number(rawSpeed)))
    : info.defaultSpeed;
  const rawDir = params.get("dir");
  const dir = rawDir !== null && Number.isFinite(Number(rawDir))
    ? ((Number(rawDir) % 360) + 360) % 360
    : info.defaultDir;
  const rawZ0 = params.get("z0");
  const roughness = rawZ0 !== null && Number.isFinite(Number(rawZ0)) && Number(rawZ0) > 0
    ? Math.max(0.0002, Math.min(2.0, Number(rawZ0)))
    : info.defaultRoughness;
  const still = params.get("still") === "1";
  return { scene, speed, dir, roughness, still };
}

export function hashFromState(state) {
  const p = new URLSearchParams();
  if (state.scene && state.scene !== "ridge") p.set("scene", state.scene);
  const info = SCENE_INFO[state.scene] ?? SCENE_INFO.ridge;
  if (Math.abs(state.speed - info.defaultSpeed) > 0.05) p.set("speed", state.speed.toFixed(1));
  if (Math.abs(state.dir - info.defaultDir) > 0.5) p.set("dir", String(Math.round(state.dir)));
  if (Math.abs(state.roughness - info.defaultRoughness) > 0.001) {
    p.set("z0", String(state.roughness));
  }
  if (state.still) p.set("still", "1");
  const s = p.toString();
  return s ? `#${s}` : "";
}
