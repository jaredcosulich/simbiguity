// state.js — the materials demo's page state, read from and written to the
// URL hash so every view is a shareable, capturable link. Pure: no DOM.
//
//   #d=2           the bulb hangs 2 m above the spheres (default 1)
//   #lights=8      eight coloured bulbs instead of one (1..8)
//   #ninth         also ask the decoder to take a ninth light

/** The bulb distances the page offers, metres. */
export const DISTANCES = Object.freeze([1, 2]);

/**
 * @param {string} hash e.g. "#d=2&lights=8"
 * @returns {{ distance: number, lights: number, ninth: boolean }}
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const d = Number(p.get("d"));
  const n = Math.round(Number(p.get("lights")));
  return {
    distance: Number.isFinite(d) && d > 0 && d <= 10 ? d : 1,
    lights: Number.isFinite(n) && n >= 1 && n <= 8 ? n : 1,
    ninth: p.has("ninth"),
  };
}

/** The hash for `state` (defaults left out). */
export function hashFromState({ distance = 1, lights = 1, ninth = false }) {
  const p = [];
  if (distance !== 1) p.push(`d=${distance}`);
  if (lights !== 1) p.push(`lights=${lights}`);
  if (ninth) p.push("ninth");
  return p.length ? `#${p.join("&")}` : "";
}

/** Lux a bulb of `lumens` puts on a surface facing it `metres` away: Φ / 4π / d². */
export function luxAt(lumens, metres) {
  return lumens / (4 * Math.PI) / (metres * metres);
}

/** Allowed scene presets for the materials + reference photo demo. */
export const PHOTO_SCENES = Object.freeze(["materials", "mis", "sky"]);

/** Default interactive convergence target in samples per pixel. */
export const DEFAULT_MAX_SPP = 32;

/**
 * Reads the reference-photo controls from the URL hash. Pure: no DOM.
 *   #photo            enable progressive path-traced photo mode
 *   #split=0.5        live-vs-photo divider fraction (`0..=1`, default `0.5`)
 *   #spp=16           optional sample-count cap for reproducible captures
 *   #scene=mis|sky    scene preset (`"materials"` by default)
 * @param {string} hash
 * @returns {{ photo: boolean, split: number, spp: number | null, scene: string }}
 */
export function photoStateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const rawSplit = p.has("split") ? Number(p.get("split")) : 0.5;
  const split = Number.isFinite(rawSplit) ? Math.min(1, Math.max(0, rawSplit)) : 0.5;
  const rawSpp = p.has("spp") ? Number(p.get("spp")) : NaN;
  const spp = Number.isFinite(rawSpp) && rawSpp > 0 && rawSpp <= 512 ? rawSpp : null;
  const rawScene = p.get("scene");
  const scene = PHOTO_SCENES.includes(rawScene) ? rawScene : "materials";
  return {
    photo: p.has("photo"),
    split,
    spp,
    scene,
  };
}

/**
 * Builds the full URL hash combining lighting state and photo-mode state
 * (omitting defaults).
 */
export function hashWithPhoto(state, photoState = {}) {
  const base = hashFromState(state).replace(/^#/, "");
  const parts = base ? [base] : [];
  if (photoState.scene && photoState.scene !== "materials") parts.push(`scene=${photoState.scene}`);
  if (photoState.photo) {
    parts.push("photo");
    const split = typeof photoState.split === "number" ? photoState.split : 0.5;
    if (Math.abs(split - 0.5) > 1e-3) parts.push(`split=${split.toFixed(2).replace(/\.?0+$/, "")}`);
    if (typeof photoState.spp === "number" && photoState.spp > 0) parts.push(`spp=${photoState.spp}`);
  }
  return parts.length ? `#${parts.join("&")}` : "";
}

/** Maps a scene preset name to the bridge's `render_photo_scene` integer id. */
export function scenePresetId(scene) {
  if (scene === "mis") return 1;
  if (scene === "sky") return 2;
  return 0;
}
