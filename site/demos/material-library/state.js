// state.js — the material library demo's page state, read from and written
// to the URL hash so every view is a shareable, capturable link. Pure: no DOM.
//
//   #view=aging        gallery (default), normals, seeds, aging or parallax
//   #material=plaster  which material the normals view compares (by slug)
//   #age=25            age in years (0..100) for the aging view
//   #env=dry-room      environment (dry-room, damp-cellar, outdoors)
//   #focus=all         aging subject (all, chair, lamp, pan, shelf)
//   #seed=7            the seed every texture is baked from (default 1)
//   #t=2.5             where the bulb is on its loop, seconds
//   #still             hold the bulb there instead of animating

/** The views, in the bridge's mode order. */
export const VIEWS = Object.freeze(["gallery", "normals", "seeds", "aging", "parallax"]);

/** Preset slugs, in the bridge's id order (simbiguity_texture::Preset). */
export const MATERIALS = Object.freeze([
  "oak", "walnut", "floorboards", "plaster", "damask", "brass", "tarnished-brass",
  "marble", "granite", "slate", "leather", "linen", "brushed-steel", "rust",
]);

/** Ambient aging environments, in simbiguity_texture::Environment order. */
export const ENVIRONMENTS = Object.freeze(["dry-room", "damp-cellar", "outdoors"]);

/** Aging view focus subjects, in AgingFocus order. */
export const FOCUSES = Object.freeze(["all", "chair", "lamp", "pan", "shelf"]);

/** Human-readable labels for each aging subject focus. */
export const FOCUS_LABELS = Object.freeze({
  all: "Chair, lamp & pan",
  chair: "Oak chair (arms)",
  lamp: "Brass lamp (crevices)",
  pan: "Cast-iron pan (dry vs damp)",
  shelf: "Dusty shelf (top vs sides)",
});

/** Human-readable label for an aging subject `slug`. */
export function focusLabel(slug) {
  return Object.hasOwn(FOCUS_LABELS, slug) ? FOCUS_LABELS[slug] : materialLabel(slug);
}

/**
 * Formats an age in years for the slider readout (`"New"` / `"25 yr"`) or
 * panel summary (`"New (0 yr)"` / `"25 yr"` when `verbose` is true).
 */
export function formatAgeLabel(age, verbose = false) {
  const n = Number.isFinite(Number(age)) ? Math.max(0, Math.round(Number(age))) : 0;
  if (n === 0) return verbose ? "New (0 yr)" : "New";
  return `${n} yr`;
}

/** The line under the picture for each view. */
export const CAPTIONS = Object.freeze({
  gallery: "Floorboards, damask wallpaper and plaster walls; oak, walnut, new and tarnished brass spheres.",
  normals: "Left: with its normal map. Right: the same colours and roughness, flat. Watch the bulb pass.",
  seeds: "Oak baked from two seeds: the same rules, a different tree.",
  aging: "Oak armchair, brass lamp and cast-iron pan aged by geometry, humidity and ISO 9223 corrosion rates.",
  parallax: "Carrara marble and granite tiles with parallax occlusion grout; slate, leather, linen, brushed steel and rust.",
});

/** The caption for `view` (the gallery's for an unknown view). */
export function captionFor(view) {
  return Object.hasOwn(CAPTIONS, view) ? CAPTIONS[view] : CAPTIONS.gallery;
}

/** A slug for people: "tarnished-brass" → "Tarnished brass". */
export function materialLabel(slug) {
  const s = String(slug).replace(/-/g, " ");
  return s.charAt(0).toUpperCase() + s.slice(1);
}

/**
 * @param {string} hash e.g. "#view=aging&age=50&env=damp-cellar&focus=pan&still"
 * @returns {{ view: string, material: string, seed: number, t: number, still: boolean, age: number, env: string, focus: string }}
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const view = VIEWS.includes(p.get("view")) ? p.get("view") : "gallery";
  const material = MATERIALS.includes(p.get("material")) ? p.get("material") : "plaster";
  const env = ENVIRONMENTS.includes(p.get("env")) ? p.get("env") : "dry-room";
  const focus = FOCUSES.includes(p.get("focus")) ? p.get("focus") : "all";
  const seed = Math.round(Number(p.get("seed")));
  const ageRaw = Number(p.get("age"));
  const age = Number.isFinite(ageRaw) && p.has("age") ? Math.max(0, Math.min(100, Math.round(ageRaw))) : 25;
  const t = Number(p.get("t"));
  return {
    view,
    material,
    seed: Number.isFinite(seed) && seed >= 0 && seed <= 0xffffffff && p.has("seed") ? seed : 1,
    t: Number.isFinite(t) && t >= 0 ? t : 0,
    still: p.has("still"),
    age,
    env,
    focus,
  };
}

/** The hash for `state` (defaults left out). */
export function hashFromState({
  view = "gallery",
  material = "plaster",
  seed = 1,
  t = 0,
  still = false,
  age = 25,
  env = "dry-room",
  focus = "all",
}) {
  const p = [];
  if (view !== "gallery") p.push(`view=${view}`);
  if (view === "normals" && material !== "plaster") p.push(`material=${material}`);
  if (view === "aging") {
    if (age !== 25) p.push(`age=${age}`);
    if (env !== "dry-room") p.push(`env=${env}`);
    if (focus !== "all") p.push(`focus=${focus}`);
  }
  if (seed !== 1) p.push(`seed=${seed}`);
  if (still) {
    p.push(`t=${t}`);
    p.push("still");
  }
  return p.length ? `#${p.join("&")}` : "";
}

/** The bridge's constructor arguments for `state`. */
export function bridgeArgs({ view, material, seed, age = 25, env = "dry-room", focus = "all" }) {
  const args = {
    mode: Math.max(0, VIEWS.indexOf(view)),
    material: Math.max(0, MATERIALS.indexOf(material)),
    seed,
  };
  if (view === "aging") {
    args.age = age;
    args.env = Math.max(0, ENVIRONMENTS.indexOf(env));
    args.focus = Math.max(0, FOCUSES.indexOf(focus));
  }
  return args;
}
