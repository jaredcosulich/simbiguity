// state.js — the material library demo's page state, read from and written
// to the URL hash so every view is a shareable, capturable link. Pure: no DOM.
//
//   #view=normals      gallery (default), normals or seeds
//   #material=plaster  which material the normals view compares (by slug)
//   #seed=7            the seed every texture is baked from (default 1)
//   #t=2.5             where the bulb is on its loop, seconds
//   #still             hold the bulb there instead of animating

/** The three views, in the bridge's mode order. */
export const VIEWS = Object.freeze(["gallery", "normals", "seeds"]);

/** Preset slugs, in the bridge's id order (simbiguity_texture::Preset). */
export const MATERIALS = Object.freeze([
  "oak", "walnut", "floorboards", "plaster", "damask", "brass", "tarnished-brass",
]);

/** The line under the picture for each view. */
export const CAPTIONS = Object.freeze({
  gallery: "Floorboards, damask wallpaper and plaster walls; oak, walnut, new and tarnished brass spheres.",
  normals: "Left: with its normal map. Right: the same colours and roughness, flat. Watch the bulb pass.",
  seeds: "Oak baked from two seeds: the same rules, a different tree.",
});

/** The caption for `view` (the gallery's for an unknown view). */
export function captionFor(view) {
  return Object.hasOwn(CAPTIONS, view) ? CAPTIONS[view] : CAPTIONS.gallery;
}

/** A material slug for people: "tarnished-brass" → "Tarnished brass". */
export function materialLabel(slug) {
  const s = String(slug).replace(/-/g, " ");
  return s.charAt(0).toUpperCase() + s.slice(1);
}

/**
 * @param {string} hash e.g. "#view=normals&material=floorboards&t=2&still"
 * @returns {{ view: string, material: string, seed: number, t: number, still: boolean }}
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const view = VIEWS.includes(p.get("view")) ? p.get("view") : "gallery";
  const material = MATERIALS.includes(p.get("material")) ? p.get("material") : "plaster";
  const seed = Math.round(Number(p.get("seed")));
  const t = Number(p.get("t"));
  return {
    view,
    material,
    seed: Number.isFinite(seed) && seed >= 0 && seed <= 0xffffffff && p.has("seed") ? seed : 1,
    t: Number.isFinite(t) && t >= 0 ? t : 0,
    still: p.has("still"),
  };
}

/** The hash for `state` (defaults left out). */
export function hashFromState({ view = "gallery", material = "plaster", seed = 1, t = 0, still = false }) {
  const p = [];
  if (view !== "gallery") p.push(`view=${view}`);
  if (view === "normals" && material !== "plaster") p.push(`material=${material}`);
  if (seed !== 1) p.push(`seed=${seed}`);
  if (still) {
    p.push(`t=${t}`);
    p.push("still");
  }
  return p.length ? `#${p.join("&")}` : "";
}

/** The bridge's constructor arguments for `state`. */
export function bridgeArgs({ view, material, seed }) {
  return {
    mode: Math.max(0, VIEWS.indexOf(view)),
    material: Math.max(0, MATERIALS.indexOf(material)),
    seed,
  };
}
