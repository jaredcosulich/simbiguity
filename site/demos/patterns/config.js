export const TABS = {
  leopard: {
    preset: "leopard",
    title: "Noise resolving into leopard spots",
    blurb:
      "Schnakenberg reaction–diffusion (a = 0.1, b = 0.9, d = Dv/Du = 20) amplifies spatial modes inside the unstable Turing band from tiny random noise, locking into hexagonal spots at the predicted wavelength λ* ≈ 12.4.",
    dt: 0.05,
    warmupSteps: 340,
    stepsPerFrame: 6,
    palette: "leopard",
    isGrayScott: false,
    defaultRatio: 20.0,
  },
  tail: {
    preset: "tail",
    title: "Why tails are striped: Murray's geometric selection rule",
    blurb:
      "The exact same Schnakenberg kinetics run on a wide body (spots, low anisotropy) and a tapering tail cylinder. Where tail circumference C falls below λ*, circumferential mode kθ = 2π/C exits the unstable band, leaving only transverse rings.",
    dt: 0.05,
    warmupSteps: 380,
    stepsPerFrame: 6,
    palette: "leopard",
    isGrayScott: false,
    defaultRatio: 20.0,
  },
  mitosis: {
    preset: "mitosis",
    title: "Gray–Scott mitosis: spots that grow and divide",
    blurb:
      "At F = 0.028, k = 0.062 (Pearson 1993), isolated activator droplets swell, pinch into dumbbells, and divide until they tile the domain. Click anywhere on the (F, k) map to cross into stripes, mazes, or giraffe polygons.",
    dt: 1.0,
    warmupSteps: 950,
    stepsPerFrame: 20,
    palette: "mitosis",
    isGrayScott: true,
    defaultRatio: 2.0,
    defaultFeed: 0.028,
    defaultKill: 0.062,
  },
  vanish: {
    preset: "vanish",
    title: "Closing the Turing band: lowering diffusion ratio below critical threshold",
    blurb:
      "Turing patterns require the inhibitor to diffuse faster than the activator (d > d_c ≈ 8.59 for Schnakenberg). Below d_c the dispersion curve drops wholly below Re(λ) = 0 and existing spots dissolve smoothly back to uniform.",
    dt: 0.05,
    warmupSteps: 220,
    stepsPerFrame: 6,
    palette: "leopard",
    isGrayScott: false,
    defaultRatio: 5.0,
    preGrowRatio: 20.0,
    preGrowSteps: 200,
  },
};

export const COAT_PRESETS = {
  leopard: { palette: "leopard", isGrayScott: false, dt: 0.05, warmupSteps: 360, stepsPerFrame: 6, ratio: 20.0 },
  cheetah: { palette: "cheetah", isGrayScott: false, dt: 0.03, warmupSteps: 360, stepsPerFrame: 6, ratio: 22.0 },
  zebra: { palette: "zebra", isGrayScott: true, dt: 1.0, warmupSteps: 900, stepsPerFrame: 20, ratio: 2.0, feed: 0.042, kill: 0.060 },
  giraffe: { palette: "giraffe", isGrayScott: true, dt: 1.0, warmupSteps: 1100, stepsPerFrame: 20, ratio: 2.0, feed: 0.046, kill: 0.0594 },
  pufferfish: { palette: "pufferfish", isGrayScott: true, dt: 1.0, warmupSteps: 1100, stepsPerFrame: 20, ratio: 2.0, feed: 0.029, kill: 0.057 },
  "gierer-meinhardt": { palette: "gm", isGrayScott: false, dt: 0.04, warmupSteps: 320, stepsPerFrame: 6, ratio: 30.0 },
};

export const PALETTES = {
  leopard: [
    [234, 194, 118],
    [214, 159, 76],
    [138, 84, 30],
    [42, 26, 14],
  ],
  cheetah: [
    [240, 206, 138],
    [224, 178, 96],
    [82, 54, 24],
    [24, 18, 12],
  ],
  zebra: [
    [248, 246, 240],
    [215, 212, 204],
    [46, 44, 42],
    [18, 18, 20],
  ],
  giraffe: [
    [246, 232, 198],
    [210, 152, 74],
    [148, 82, 28],
    [94, 48, 16],
  ],
  pufferfish: [
    [232, 224, 182],
    [164, 154, 108],
    [76, 84, 58],
    [28, 36, 28],
  ],
  mitosis: [
    [246, 241, 228],
    [194, 214, 204],
    [44, 114, 122],
    [16, 44, 62],
  ],
  gm: [
    [242, 226, 194],
    [206, 166, 110],
    [122, 68, 36],
    [38, 20, 14],
  ],
};

export const GS_LANDMARKS = [
  { name: "Mitosis", feed: 0.028, kill: 0.062, color: "#58d5d3" },
  { name: "Spots", feed: 0.025, kill: 0.060, color: "#f6bd60" },
  { name: "Mazes", feed: 0.029, kill: 0.057, color: "#90be6d" },
  { name: "Stripes", feed: 0.042, kill: 0.060, color: "#f8f9fa" },
  { name: "Giraffe", feed: 0.046, kill: 0.0594, color: "#e07a5f" },
];

export const MAP_BOUNDS = Object.freeze({
  kMin: 0.048,
  kMax: 0.068,
  fMin: 0.016,
  fMax: 0.064,
  padL: 42,
  padR: 14,
  padT: 14,
  padB: 28,
});

export function parseHash(hashStr = "") {
  const raw = String(hashStr).replace(/^#/, "");
  const params = new URLSearchParams(raw);
  const key = params.get("tab") || params.get("preset") || "leopard";
  const isTab = Boolean(TABS[key]);
  return {
    tab: isTab ? key : "leopard",
    coat: isTab ? (params.get("coat") || null) : (COAT_PRESETS[key] ? key : null),
    ratio: params.has("d") ? Number(params.get("d")) : null,
    feed: params.has("f") ? Number(params.get("f")) : null,
    kill: params.has("k") ? Number(params.get("k")) : null,
    growth: params.has("growth") ? Number(params.get("growth")) : 0,
    steps: params.has("steps") ? Number(params.get("steps")) : null,
    seed: params.has("seed") ? Number(params.get("seed")) : 42,
    play: params.get("play") !== "0",
  };
}

export function resolveSceneConfig({ tab, coat, ratio, feed, kill, growth, steps }) {
  const resolvedTab = TABS[tab] ? tab : "leopard";
  const tSpec = TABS[resolvedTab];
  const cSpec = coat ? COAT_PRESETS[coat] : null;
  const title =
    cSpec && resolvedTab === "leopard" && coat !== "leopard"
      ? `${coat[0].toUpperCase()}${coat.slice(1)} coat pattern`
      : tSpec.title;
  return {
    tab: resolvedTab,
    preset: coat || tSpec.preset,
    palette: cSpec ? cSpec.palette : tSpec.palette,
    isGrayScott: cSpec ? cSpec.isGrayScott : tSpec.isGrayScott,
    dt: cSpec ? cSpec.dt : tSpec.dt,
    stepsPerFrame: cSpec ? cSpec.stepsPerFrame : tSpec.stepsPerFrame,
    title,
    blurb: tSpec.blurb,
    targetRatio: ratio ?? (cSpec ? cSpec.ratio : tSpec.defaultRatio),
    targetFeed: feed ?? (cSpec?.feed ?? tSpec.defaultFeed ?? 0),
    targetKill: kill ?? (cSpec?.kill ?? tSpec.defaultKill ?? 0),
    targetGrowth: growth ?? 0,
    warmupSteps: steps ?? (cSpec ? cSpec.warmupSteps : tSpec.warmupSteps),
    preGrowRatio: tSpec.preGrowRatio ?? null,
    preGrowSteps: tSpec.preGrowSteps ?? 0,
  };
}

export function samplePalette(paletteName, t) {
  const stops = PALETTES[paletteName] || PALETTES.leopard;
  const clamped = Math.max(0, Math.min(1, t));
  const pos = clamped * (stops.length - 1);
  const idx = Math.min(stops.length - 2, Math.floor(pos));
  const f = pos - idx;
  const a = stops[idx];
  const b = stops[idx + 1];
  return [
    Math.round(a[0] + (b[0] - a[0]) * f),
    Math.round(a[1] + (b[1] - a[1]) * f),
    Math.round(a[2] + (b[2] - a[2]) * f),
  ];
}

export function normalizeField(field, isGrayScott) {
  let lo = Infinity;
  let hi = -Infinity;
  for (let i = 0; i < field.length; i++) {
    const v = field[i];
    if (v < lo) lo = v;
    if (v > hi) hi = v;
  }
  const span = hi - lo;
  // When contrast is tiny (e.g. uniform or vanished coat), map around neutral 0.15
  // instead of stretching 1e-7 noise into full-contrast spots.
  if (span < 0.04) {
    const mid = isGrayScott ? 0.0 : 0.15;
    return { lo: lo - 0.5, invSpan: 1.0, flat: true, flatLevel: mid };
  }
  return { lo, invSpan: 1.0 / span, flat: false, flatLevel: 0 };
}

export function mapPointToGrayScott(px, py, width, height) {
  const { kMin, kMax, fMin, fMax, padL, padR, padT, padB } = MAP_BOUNDS;
  const u = Math.max(0, Math.min(1, (px - padL) / (width - padL - padR)));
  const v = Math.max(0, Math.min(1, (py - padT) / (height - padT - padB)));
  return {
    kill: kMin + u * (kMax - kMin),
    feed: fMax - v * (fMax - fMin),
  };
}
