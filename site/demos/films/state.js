// state.js — URL-hash state parsing and scene metadata for site/demos/films/.

export const SCENE_INFO = Object.freeze({
  bubble: {
    label: "Iridescent Bubble",
    caption: "A freshly blown soap bubble drains under gravity and capillary suction: pastel high-order bands sweep downward until the cap turns gold, magenta, blue, silver, and 30 nm black film before popping.",
    evap: 3.5,
  },
  catenoid: {
    label: "Catenoid Snap",
    caption: "Two wire rings stretch a minimal-area catenoid. Past Goldschmidt's h/R ≈ 1.055 two flat discs have lower area; at h/R ≈ 1.326 the neck collapses and snaps to two discs.",
    ratio: 1.0,
  },
  plateau: {
    label: "Plateau's Laws",
    caption: "Six soap films spanning a regular tetrahedral wire frame relax by area-gradient flow so three films meet along every internal border at 120.0° and four borders meet at arccos(−1/3) ≈ 109.5°.",
  },
  foam: {
    label: "2D Foam Coarsening",
    caption: "A periodic 2D foam in a Hele-Shaw cell coarsens under von Neumann's law dA/dt = (π/3)κ(n−6): bubbles with n < 6 shrink (blue), hexagons hold area (silver), and n > 6 bubbles grow (gold/rose).",
  },
});

const VALID_SCENES = new Set(Object.keys(SCENE_INFO));

function parseNum(raw, min, max) {
  if (raw == null || raw === "") return null;
  const v = Number(raw);
  if (!Number.isFinite(v)) return null;
  return Math.min(max, Math.max(min, v));
}

function parseLens(raw) {
  if (!raw) return null;
  const parts = String(raw).split(",");
  if (parts.length !== 2) return null;
  const focal35mm = Number(parts[0]);
  const ev100 = Number(parts[1]);
  if (!Number.isFinite(focal35mm) || focal35mm <= 0 || !Number.isFinite(ev100)) return null;
  return { focal35mm, ev100 };
}

/** Parses URL hash parameters into a normalised demo state object. */
export function stateFromHash(hash) {
  const clean = (hash || "").replace(/^#/, "");
  const params = new URLSearchParams(clean);
  const rawScene = params.get("scene") || "bubble";
  const scene = VALID_SCENES.has(rawScene) ? rawScene : "bubble";
  const ratio = parseNum(params.get("ratio"), 0.30, 1.50) ?? 1.0;
  const evap = parseNum(params.get("evap"), 0.0, 40.0) ?? SCENE_INFO.bubble.evap;
  const seed = Math.round(parseNum(params.get("seed"), 1, 999999) ?? 42);
  const fixedTime = parseNum(params.get("t"), 0.0, 240.0);
  const yaw = parseNum(params.get("yaw"), -Math.PI * 2, Math.PI * 2);
  const pitch = parseNum(params.get("pitch"), -1.5, 1.5);
  const dist = parseNum(params.get("dist"), 0.65, 4.0);
  const popped = params.get("pop") === "1";
  const lens = parseLens(params.get("lens"));

  const out = {
    scene,
    ratio,
    evap,
    seed,
    fixedTime,
    still: fixedTime !== null || popped,
    yaw,
    pitch,
    dist,
    popped,
  };
  if (lens) out.lens = lens;
  return out;
}

/** Serialises interactive state back to a clean URL hash. */
export function hashFromState(state) {
  const parts = [`scene=${encodeURIComponent(state.scene)}`];
  if (state.scene === "catenoid") {
    parts.push(`ratio=${state.ratio.toFixed(2)}`);
  } else if (state.scene === "bubble" && Math.abs(state.evap - SCENE_INFO.bubble.evap) >= 0.1) {
    parts.push(`evap=${state.evap.toFixed(1)}`);
  }
  if (
    state.lens &&
    Number.isFinite(state.lens.focal35mm) &&
    state.lens.focal35mm > 0 &&
    Number.isFinite(state.lens.ev100)
  ) {
    parts.push(`lens=${Number(state.lens.focal35mm.toFixed(2))},${Number(state.lens.ev100.toFixed(2))}`);
  }
  return `#${parts.join("&")}`;
}
