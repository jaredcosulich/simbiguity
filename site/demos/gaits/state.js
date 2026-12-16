// state.js — URL hash state and presets for the Gaits / Locomotion demo.

export const PANELS = Object.freeze(["horse", "human", "dog", "diagrams", "swim", "fly"]);

export const SPEED_BOUNDS = Object.freeze({
  horse: Object.freeze([0.0, 15.0]),
  human: Object.freeze([0.0, 8.5]),
  dog: Object.freeze([0.0, 12.0]),
  fly: Object.freeze([0.0, 22.0]),
});

/** Physical Froude-threshold tick speeds (m/s) for each 3D terrestrial species. */
export const SPEED_TICKS = Object.freeze({
  horse: Object.freeze([
    { speed: 2.573, label: "Fr 0.5 (Trot)" },
    { speed: 4.882, label: "Fr 1.8 (Canter)" },
    { speed: 6.089, label: "Fr 2.8 (Gallop)" },
  ]),
  human: Object.freeze([
    { speed: 2.101, label: "Fr 0.5 (Run)" },
    { speed: 2.971, label: "Fr 1.0 (√gL)" },
  ]),
  dog: Object.freeze([
    { speed: 1.486, label: "Fr 0.5 (Trot)" },
    { speed: 2.819, label: "Fr 1.8 (Canter)" },
    { speed: 3.516, label: "Fr 2.8 (Gallop)" },
  ]),
});

export const SWIM_PRESETS = Object.freeze({
  "trout-vs-eel": {
    primary: "trout",
    secondary: "eel",
    freq: 4.0,
    amp: 0.06,
    freq2: 3.0,
    amp2: 0.08,
    label: "Trout vs Eel (side by side)",
  },
  "trout-sprint": {
    primary: "trout",
    secondary: "trout",
    freq: 4.0,
    amp: 0.06,
    freq2: 10.0,
    amp2: 0.06,
    label: "Trout: Cruise (4 Hz) vs Sprint (10 Hz)",
  },
  "eel-wave": {
    primary: "eel",
    secondary: "trout",
    freq: 3.2,
    amp: 0.08,
    freq2: 4.0,
    amp2: 0.06,
    label: "Eel Whole-Body Wave vs Trout",
  },
  "tuna-cruise": {
    primary: "tuna",
    secondary: "trout",
    freq: 2.5,
    amp: 0.2,
    freq2: 4.0,
    amp2: 0.06,
    label: "Tuna (Thunniform) vs Trout",
  },
});

export const FLY_PRESETS = Object.freeze({
  "pigeon-sequence": {
    species: "pigeon",
    flyMode: "sequence",
    speed: 13.5,
    throttle: 1.0,
    label: "Pigeon: Takeoff → Cruise → Stall",
  },
  "pigeon-takeoff": {
    species: "pigeon",
    flyMode: "takeoff",
    speed: 13.5,
    throttle: 1.35,
    label: "Pigeon Takeoff",
  },
  "pigeon-cruise": {
    species: "pigeon",
    flyMode: "normal",
    speed: 13.5,
    throttle: 1.0,
    label: "Pigeon Cruise (13.5 m/s)",
  },
  "pigeon-stall": {
    species: "pigeon",
    flyMode: "normal",
    speed: 5.5,
    throttle: 0.6,
    label: "Pigeon Stall (< 8.44 m/s)",
  },
  "hummingbird-hover": {
    species: "hummingbird",
    flyMode: "normal",
    speed: 0.0,
    throttle: 1.0,
    label: "Hummingbird Hover (0 m/s)",
  },
  "gull-cruise": {
    species: "gull",
    flyMode: "normal",
    speed: 12.0,
    throttle: 1.0,
    label: "Gull Cruise (3.6 Hz)",
  },
});

export const HORSE_PRESETS = Object.freeze({
  walk: { speed: 1.6, gait: "auto", slowmo: false, cam: "side", label: "Walk (1.6 m/s)" },
  trot: { speed: 3.8, gait: "auto", slowmo: false, cam: "side", label: "Trot (3.8 m/s)" },
  canter: { speed: 5.5, gait: "auto", slowmo: false, cam: "side", label: "Canter (5.5 m/s)" },
  gallop: { speed: 8.8, gait: "auto", slowmo: false, cam: "side", label: "Gallop (8.8 m/s)" },
  "slowmo-gallop": {
    speed: 8.8,
    gait: "auto",
    slowmo: true,
    cam: "low",
    label: "Slow-Mo Gallop (0.25×, Low Hoof)",
  },
  pace: { speed: 3.8, gait: "pace", slowmo: false, cam: "rear", label: "Pace (3.8 m/s, Rear)" },
});

export const HUMAN_PRESETS = Object.freeze({
  stroll: { speed: 1.3, gait: "auto", label: "Stroll (1.3 m/s)" },
  "brisk-walk": { speed: 1.9, gait: "auto", label: "Brisk walk (1.9 m/s)" },
  run: { speed: 3.2, gait: "auto", label: "Run (3.2 m/s)" },
  sprint: { speed: 5.2, gait: "auto", label: "Sprint (5.2 m/s)" },
});

export const DOG_PRESETS = Object.freeze({
  "bumpy-trot": { speed: 2.2, terrain: "bumpy", gait: "auto", label: "Bumpy trot (2.2 m/s)" },
  "bumpy-gallop": { speed: 4.4, terrain: "bumpy", gait: "auto", label: "Bumpy gallop (4.4 m/s)" },
  "flat-trot": { speed: 2.2, terrain: "flat", gait: "auto", label: "Flat trot (2.2 m/s)" },
});

export function defaultStateForPanel(panel) {
  switch (panel) {
    case "human":
      return {
        panel: "human",
        preset: "run",
        speed: 3.2,
        terrain: "flat",
        gait: "auto",
        slowmo: false,
        follow: true,
        cam: "side",
        seed: 42,
        t: null,
      };
    case "dog":
      return {
        panel: "dog",
        preset: "bumpy-trot",
        speed: 2.2,
        terrain: "bumpy",
        gait: "auto",
        slowmo: false,
        follow: true,
        cam: "side",
        seed: 42,
        t: null,
      };
    case "diagrams":
      return {
        panel: "diagrams",
        preset: "all-four",
        speed: 3.8,
        terrain: "flat",
        gait: "auto",
        seed: 42,
        t: null,
      };
    case "swim":
      return {
        panel: "swim",
        preset: "trout-vs-eel",
        primary: "trout",
        secondary: "eel",
        freq: 4.0,
        amp: 0.06,
        freq2: 3.0,
        amp2: 0.08,
        speed: 0.8,
        terrain: "flat",
        gait: "auto",
        seed: 42,
        t: null,
      };
    case "fly":
      return {
        panel: "fly",
        preset: "pigeon-sequence",
        species: "pigeon",
        flyMode: "sequence",
        speed: 13.5,
        throttle: 1.0,
        terrain: "flat",
        gait: "auto",
        seed: 42,
        t: null,
      };
    case "horse":
    default:
      return {
        panel: "horse",
        preset: "trot",
        speed: 3.8,
        terrain: "flat",
        gait: "auto",
        slowmo: false,
        follow: true,
        cam: "side",
        seed: 42,
        t: null,
      };
  }
}

function clamp(v, lo, hi) {
  return Math.max(lo, Math.min(hi, v));
}

function speedBounds(panel) {
  return SPEED_BOUNDS[panel] ?? SPEED_BOUNDS.horse;
}

export function parseHash(hashStr) {
  const raw = String(hashStr ?? "").replace(/^#/, "");
  const params = new URLSearchParams(raw);
  const rawPanel = params.get("panel") ?? "horse";
  const panel = PANELS.includes(rawPanel) ? rawPanel : "horse";
  const state = defaultStateForPanel(panel);

  const preset = params.get("preset");
  if (preset) {
    state.preset = preset;
    if (panel === "horse" && HORSE_PRESETS[preset]) {
      Object.assign(state, HORSE_PRESETS[preset]);
    } else if (panel === "human" && HUMAN_PRESETS[preset]) {
      Object.assign(state, HUMAN_PRESETS[preset]);
    } else if (panel === "dog" && DOG_PRESETS[preset]) {
      Object.assign(state, DOG_PRESETS[preset]);
    } else if (panel === "swim" && SWIM_PRESETS[preset]) {
      Object.assign(state, SWIM_PRESETS[preset]);
    } else if (panel === "fly" && FLY_PRESETS[preset]) {
      Object.assign(state, FLY_PRESETS[preset]);
    }
  }

  if (panel === "swim") {
    if (params.has("freq")) {
      const f = Number(params.get("freq"));
      if (Number.isFinite(f)) state.freq = clamp(f, 0.0, 14.0);
    }
    if (params.has("amp")) {
      const a = Number(params.get("amp"));
      if (Number.isFinite(a)) state.amp = clamp(a, 0.0, 0.28);
    }
    if (params.has("freq2")) {
      const f2 = Number(params.get("freq2"));
      if (Number.isFinite(f2)) state.freq2 = clamp(f2, 0.0, 14.0);
    }
  }

  if (panel === "fly") {
    if (params.has("species")) {
      const sp = params.get("species");
      if (["pigeon", "gull", "hummingbird"].includes(sp)) state.species = sp;
    }
    if (params.has("flyMode")) {
      const fm = params.get("flyMode");
      if (["normal", "takeoff", "sequence"].includes(fm)) state.flyMode = fm;
    }
    if (params.has("throttle")) {
      const th = Number(params.get("throttle"));
      if (Number.isFinite(th)) state.throttle = clamp(th, 0.0, 1.5);
    }
  }

  const [minV, maxV] = speedBounds(panel);
  if (params.has("speed")) {
    const v = Number(params.get("speed"));
    if (Number.isFinite(v)) {
      state.speed = clamp(v, minV, maxV);
      if (!preset) state.preset = "custom";
    }
  }

  if (params.has("terrain")) {
    const tr = params.get("terrain");
    if (tr === "flat" || tr === "bumpy") state.terrain = tr;
  }

  if (params.has("gait")) {
    const g = params.get("gait");
    if (["auto", "walk", "run", "trot", "pace", "canter", "gallop"].includes(g)) {
      state.gait = g;
    }
  }

  if (params.has("slowmo")) {
    const sm = params.get("slowmo");
    state.slowmo = sm === "1" || sm === "true";
  }

  if (params.has("follow")) {
    const fl = params.get("follow");
    state.follow = fl !== "0" && fl !== "false";
  }

  if (params.has("cam")) {
    const cam = params.get("cam");
    if (["side", "low", "rear"].includes(cam)) state.cam = cam;
  }

  if (params.has("seed")) {
    const s = Number(params.get("seed"));
    if (Number.isFinite(s) && s >= 0) state.seed = Math.round(s);
  }

  if (params.has("t")) {
    const t = Number(params.get("t"));
    if (Number.isFinite(t) && t >= 0) state.t = clamp(t, 0, 30);
  }

  return state;
}

export function formatHash(state) {
  const parts = [`panel=${state.panel}`];
  if (state.panel === "swim") {
    if (state.preset) parts.push(`preset=${state.preset}`);
    if (Number.isFinite(state.freq)) parts.push(`freq=${Number(state.freq).toFixed(1)}`);
  } else if (state.panel === "fly") {
    if (state.preset) parts.push(`preset=${state.preset}`);
    parts.push(`species=${state.species ?? "pigeon"}`);
    if (state.flyMode && state.flyMode !== "normal") parts.push(`flyMode=${state.flyMode}`);
    parts.push(`speed=${Number(state.speed).toFixed(1)}`);
  } else if (state.panel !== "diagrams") {
    parts.push(`speed=${Number(state.speed).toFixed(2)}`);
    if (state.terrain === "bumpy") parts.push("terrain=bumpy");
    if (state.gait && state.gait !== "auto") parts.push(`gait=${state.gait}`);
    if (state.slowmo) parts.push("slowmo=1");
    if (state.follow === false) parts.push("follow=0");
    if (state.cam && state.cam !== "side") parts.push(`cam=${state.cam}`);
  }
  if (state.t !== null && Number.isFinite(state.t)) {
    parts.push(`t=${Number(state.t).toFixed(2)}`);
  }
  return `#${parts.join("&")}`;
}
