// state.js — preset metadata and URL-hash state parsing/serialization for
// the Evolution & Peppered Moth 3D woodland showcase.

export const PRESET_INFO = Object.freeze({
  "clean-1848": {
    slug: "clean-1848",
    title: "1848: Clean lichen woods — pale typica blend in",
    blurb:
      "Pale lichen-covered birch and oak trunks match wild-type typica moths (L ≈ 0.50). Rare dark carbonaria mutants stand out sharply against the lichen and are picked off by birds, holding melanism near 1%.",
    caption:
      "Drag to orbit · scroll to zoom · drag Soot or Year to blacken the bark and trigger selection.",
    chartTitle: "Allele & melanic frequency vs Manchester record",
    defaultSoot: 0.05,
    defaultYear: 1848,
    defaultN: 500,
    defaultPredation: 0.45,
    defaultDominance: 1.0,
    defaultMigration: 0.12,
  },
  "industrial-1895": {
    slug: "industrial-1895",
    title: "Industrial Manchester 1848 → 1895 — soot blackens bark",
    blurb:
      "Victorian coal smoke kills pale foliose lichen and coats trunks in soot (L ≈ 0.08). Pale typica now glow against black bark and vanish to birds; dominant carbonaria sweeps past Manchester's 98% marker in ~45 generations (Haldane 1924).",
    caption:
      "Amber flutter cues mark conspicuous pale moths picked off by birds on soot-blackened trunks.",
    chartTitle: "Industrial sweep vs Manchester historical markers",
    defaultSoot: 0.95,
    defaultYear: 1895,
    defaultN: 500,
    defaultPredation: 0.45,
    defaultDominance: 1.0,
    defaultMigration: 0.12,
  },
  "recovery-2000": {
    slug: "recovery-2000",
    title: "Clean Air Act 1956 → 2003 — lichen returns, melanism falls",
    blurb:
      "After the 1956 Clean Air Act cuts coal soot, pale lichen recolonises the bark. Selection reverses sign: dark carbonaria are now conspicuous and decline toward the early-2000s Cook (2003) survey (<10%).",
    caption:
      "Scrub the Year slider across 1848 → 1956 → 2003 to watch selection reverse in real time.",
    chartTitle: "Full 1848 → 2003 rise & Clean Air Act recovery",
    defaultSoot: 0.06,
    defaultYear: 2003,
    defaultN: 500,
    defaultPredation: 0.45,
    defaultDominance: 1.0,
    defaultMigration: 0.12,
  },
  "drift-lab": {
    slug: "drift-lab",
    title: "Wright-Fisher drift lab — 200 neutral replicate lines",
    blurb:
      "On neutral mid-grey bark (L = 0.28, s = 0), camouflage gives neither morph an edge. Each trunk cluster drifts independently: small N = 10 fixes or loses alleles fast, ~1/(2N) new mutants fix, and fixation times centre near 4N generations.",
    caption:
      "Switch N = 10 / 50 / 500 below to compare genetic drift speed and the 4N fixation-time histogram.",
    chartTitle: "Neutral drift trajectories & 4N fixation-time histogram",
    defaultSoot: 0.49,
    defaultYear: 1850,
    defaultN: 50,
    defaultPredation: 0.0,
    defaultDominance: 1.0,
    defaultMigration: 0.12,
  },
  cline: {
    slug: "cline",
    title: "City-to-countryside cline — migration vs local selection",
    blurb:
      "24 stepping-stone demes span from soot-blackened Manchester city trunks (left) to clean lichen countryside (right). Nearest-neighbour migration m balances opposite selection, forming an S-shaped cline of width w ∝ σ/√s (σ = √m).",
    caption:
      "Raise Migration m to widen the S-curve, or raise Predation to sharpen the boundary.",
    chartTitle: "Spatial cline across 24 demes (city → countryside)",
    defaultSoot: 0.5,
    defaultYear: 1950,
    defaultN: 400,
    defaultPredation: 0.45,
    defaultDominance: 1.0,
    defaultMigration: 0.12,
  },
});

export function defaultStateForPreset(presetSlug = "clean-1848") {
  const info = PRESET_INFO[presetSlug] || PRESET_INFO["clean-1848"];
  return {
    preset: info.slug,
    soot: info.defaultSoot,
    year: info.defaultYear,
    n: info.defaultN,
    predation: info.defaultPredation,
    dominance: info.defaultDominance,
    migration: info.defaultMigration,
    gen: 0,
    still: false,
  };
}

function clamp(v, lo, hi) {
  return Math.min(hi, Math.max(lo, v));
}

function parseNum(raw, fallback, lo, hi) {
  if (raw === undefined || raw === null || raw === "") return fallback;
  const v = Number(raw);
  return Number.isFinite(v) ? clamp(v, lo, hi) : fallback;
}

/** Parses URL hash (e.g. `#preset=industrial-1895&still=1`) into demo state. */
export function stateFromHash(hash) {
  const clean = (hash || "").replace(/^#/, "");
  const params = new URLSearchParams(clean);
  const rawPreset = params.get("preset") || "clean-1848";
  const info = PRESET_INFO[rawPreset] || PRESET_INFO["clean-1848"];
  const base = defaultStateForPreset(info.slug);

  return {
    preset: base.preset,
    soot: parseNum(params.get("soot"), base.soot, 0, 1),
    year: parseNum(params.get("year"), base.year, 1800, 2020),
    n: Math.round(parseNum(params.get("n"), base.n, 2, 2000)),
    predation: parseNum(params.get("predation"), base.predation, 0, 0.95),
    dominance: parseNum(params.get("dominance"), base.dominance, 0, 1),
    migration: parseNum(params.get("migration"), base.migration, 0.005, 0.5),
    gen: Math.round(parseNum(params.get("gen"), 0, 0, 200)),
    still: params.get("still") === "1" || params.get("still") === "true",
    sootExplicit: params.has("soot"),
    yearExplicit: params.has("year"),
  };
}

/** Serializes current state back into a concise URL hash string. */
export function hashFromState(state) {
  const info = PRESET_INFO[state.preset] || PRESET_INFO["clean-1848"];
  const parts = [`preset=${encodeURIComponent(info.slug)}`];
  if (Math.abs(state.soot - info.defaultSoot) > 0.005) {
    parts.push(`soot=${state.soot.toFixed(2)}`);
  }
  if (Math.abs(state.year - info.defaultYear) >= 1) {
    parts.push(`year=${Math.round(state.year)}`);
  }
  if (state.n !== info.defaultN) {
    parts.push(`n=${Math.round(state.n)}`);
  }
  if (Math.abs(state.predation - info.defaultPredation) > 0.005) {
    parts.push(`predation=${state.predation.toFixed(2)}`);
  }
  if (Math.abs(state.dominance - info.defaultDominance) > 0.005) {
    parts.push(`dominance=${state.dominance.toFixed(2)}`);
  }
  if (Math.abs(state.migration - info.defaultMigration) > 0.005) {
    parts.push(`migration=${state.migration.toFixed(3)}`);
  }
  if (state.still) parts.push("still=1");
  return `#${parts.join("&")}`;
}
