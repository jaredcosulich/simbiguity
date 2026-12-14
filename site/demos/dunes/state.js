// state.js — URL-hash state and scenario metadata for the 3D dunes & snow drifts demo.

export const SCENE_INFO = Object.freeze({
  barchans: {
    title: "Sand sea in fast-forward — a flat sheet becoming migrating barchans",
    blurb: "Above Bagnold's fluid threshold (u*t = 0.230 m/s for 0.25 mm quartz sand), grains hop downwind in saltation with flux rising as u*³. Thin flanks migrate faster than tall crests (c ∝ 1/H), curving sand into crescentic barchan dunes with 15° lee shadow traps and 33° slip faces.",
    caption: "Drag to orbit · Scroll to zoom · Sunlit stoss slopes feed hopping grains into shaded 33° lee slip faces.",
    defaultMaterial: "sand",
    defaultUStar: 0.48,
    defaultDir: 270,
  },
  threshold: {
    title: "Below threshold — wind just under u*t moves nothing",
    blurb: "Friction velocity is held at u* = 0.21 m/s — just beneath quartz sand's fluid threshold u*t = 0.230 m/s. Bagnold flux is identically zero, no grains hop, and the dune sea stays frozen until wind crosses the threshold line on the flux plot.",
    caption: "No saltation streaks appear below u*t = 0.230 m/s. Slide u* above 0.23 m/s to wake the dune field.",
    defaultMaterial: "sand",
    defaultUStar: 0.21,
    defaultDir: 270,
  },
  snowfence: {
    title: "Snow fence — lee shadow collects a sculpted alpine drift",
    blurb: "Switching to fresh snow lowers grain density and threshold (u*t ≈ 0.156 m/s). Wind-driven snow carries over the slatted fence and drops immediately into its 15° lee shadow zone, piling a classic sculpted snow drift while total snow mass stays conserved.",
    caption: "Fresh dry snow drifts over the wooden fence and accumulates in its sheltered lee shadow.",
    defaultMaterial: "fresh-snow",
    defaultUStar: 0.34,
    defaultDir: 270,
  },
  reversal: {
    title: "Wind reversal — crests flip when the wind turns 180°",
    blurb: "Dunes built by steady westerly wind (270°) are hit by an opposing easterly wind (90°). The 15° shadow zone snaps to the opposite flank, eroding the former slip face and curling the crest over until the entire dune reverses direction.",
    caption: "Click 'Flip wind 180°' or watch the easterly wind invert the dunes' crests and slip faces.",
    defaultMaterial: "sand",
    defaultUStar: 0.50,
    defaultDir: 90,
  },
});

const VALID_SCENES = new Set(Object.keys(SCENE_INFO));
const VALID_MATERIALS = new Set(["sand", "fine-sand", "fresh-snow", "old-snow"]);

export function stateFromHash(hash) {
  const params = new URLSearchParams((hash || "").replace(/^#/, ""));
  const rawScene = params.get("scene") || "barchans";
  const scene = VALID_SCENES.has(rawScene) ? rawScene : "barchans";
  const info = SCENE_INFO[scene];

  const rawMat = params.get("mat");
  const material = rawMat && VALID_MATERIALS.has(rawMat) ? rawMat : info.defaultMaterial;

  const rawU = params.get("ustar");
  const uStar = rawU !== null && Number.isFinite(Number(rawU))
    ? Math.max(0, Math.min(0.8, Number(rawU)))
    : info.defaultUStar;

  const rawDir = params.get("dir");
  const dir = rawDir !== null && Number.isFinite(Number(rawDir))
    ? ((Number(rawDir) % 360) + 360) % 360
    : info.defaultDir;

  const still = params.get("still") === "1";
  return { scene, material, uStar, dir, still };
}

export function hashFromState(state) {
  const p = new URLSearchParams();
  if (state.scene && state.scene !== "barchans") p.set("scene", state.scene);
  const info = SCENE_INFO[state.scene] ?? SCENE_INFO.barchans;
  if (state.material && state.material !== info.defaultMaterial) p.set("mat", state.material);
  if (Math.abs(state.uStar - info.defaultUStar) > 0.005) p.set("ustar", state.uStar.toFixed(2));
  if (Math.abs(state.dir - info.defaultDir) > 0.5) p.set("dir", String(Math.round(state.dir)));
  if (state.still) p.set("still", "1");
  const s = p.toString();
  return s ? `#${s}` : "";
}
