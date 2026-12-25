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
export const PHOTO_SCENES = Object.freeze([
  "materials",
  "mis",
  "sky",
  "glass",
  "bottle",
  "frosted",
  "prism",
  "underwater",
  "clearcoat",
  "sheen",
  "aniso",
  "multiscatter",
  "metals",
  "temper",
  "thinfilm",
  "tarnish",
  "marble",
  "candle",
  "backlit",
  "milk",
  "skybrass",
  "arealights",
  "wetstreet",
  "streetbefore",
  "streetduring",
  "streetafter",
  "nightpuddle",
  "firstsnow",
  "rainwindow",
  "spectroscope",
]);

/** Allowed spectroscope light-source choices (white or Fraunhofer F/d/C lines). */
export const LIGHT_CHOICES = Object.freeze(["white", "f", "d", "c"]);

/** Probe wavelength in nanometres for each spectroscope light choice (`0` = white). */
export const LIGHT_WAVELENGTH_NM = Object.freeze({
  white: 0,
  f: 486.13,
  d: 589.3,
  c: 656.27,
});

/** Default spectroscope glass optical constants (Schott N-SF11). */
export const SF11_OPTICAL = Object.freeze({ nD: 1.78472, b: 0.01600 });

/** Catalog metals with measured complex refractive indices, in Rust `METALS` order. */
export const METAL_CHOICES = Object.freeze([
  "gold",
  "silver",
  "copper",
  "aluminium",
  "iron",
  "brass",
  "chromium",
]);

/** Default interactive metal-picker and thin-film temper parameters (tempered steel). */
export const DEFAULT_METAL_FILM = Object.freeze({ metal: "iron", film: 48 });

/** Default interactive glass-of-water parameters (pure water). */
export const DEFAULT_GLASS = Object.freeze({ ior: 1.333, roughness: 0.02, tint: 0.15 });

/** Default interactive convergence target in samples per pixel. */
export const DEFAULT_MAX_SPP = 32;

/**
 * Reads the reference-photo controls from the URL hash. Pure: no DOM.
 *   #photo            enable progressive path-traced photo mode
 *   #split=0.5        live-vs-photo divider fraction (`0..=1`, default `0.5`)
 *   #spp=16           optional sample-count cap for reproducible captures
 *   #scene=<name>     scene preset (`"materials"` by default)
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
 * Reads the interactive glass-of-water sliders from the URL hash. Pure: no DOM.
 *   #ior=1.52         index of refraction (`1.0..=2.42`, default `1.333`)
 *   #rough=0.45       surface roughness (`0.0..=0.80`, default `0.02`)
 *   #tint=0.8         Beer–Lambert absorption tint (`0.0..=1.0`, default `0.15`)
 * @param {string} hash
 * @returns {{ ior: number, roughness: number, tint: number }}
 */
export function glassStateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const rawIor = p.has("ior") ? Number(p.get("ior")) : DEFAULT_GLASS.ior;
  const rawRough = p.has("rough") ? Number(p.get("rough")) : DEFAULT_GLASS.roughness;
  const rawTint = p.has("tint") ? Number(p.get("tint")) : DEFAULT_GLASS.tint;
  return {
    ior: Number.isFinite(rawIor) ? Math.min(2.42, Math.max(1.0, rawIor)) : DEFAULT_GLASS.ior,
    roughness: Number.isFinite(rawRough) ? Math.min(0.8, Math.max(0.0, rawRough)) : DEFAULT_GLASS.roughness,
    tint: Number.isFinite(rawTint) ? Math.min(1.0, Math.max(0.0, rawTint)) : DEFAULT_GLASS.tint,
  };
}

/**
 * Reads the interactive metal-picker and film-thickness/temper controls from
 * the URL hash. Pure: no DOM.
 *   #metal=<id>       catalog metal id (`gold|silver|copper|aluminium|iron|brass|chromium`)
 *   #film=<nm>        oxide / thin-film thickness in nanometres (`0..=400`, default `48`)
 * @param {string} hash
 * @returns {{ metal: string, film: number }}
 */
export function metalFilmStateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const rawMetal = p.get("metal");
  const metal = METAL_CHOICES.includes(rawMetal) ? rawMetal : DEFAULT_METAL_FILM.metal;
  const rawFilm = p.has("film") ? Number(p.get("film")) : DEFAULT_METAL_FILM.film;
  const film = Number.isFinite(rawFilm) ? Math.min(400, Math.max(0, Math.round(rawFilm))) : DEFAULT_METAL_FILM.film;
  return { metal, film };
}

/** Maps a metal id to its `METALS` index (`0..=6`, default `4` = iron/steel). */
export function metalIndex(metal) {
  const idx = METAL_CHOICES.indexOf(metal);
  return idx >= 0 ? idx : 4;
}

/**
 * Reads the spectroscope light-source choice (`white|f|d|c`) from the URL hash.
 * Pure: no DOM.
 * @param {string} hash
 * @returns {"white" | "f" | "d" | "c"}
 */
export function lightStateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const raw = (p.get("light") || "").toLowerCase();
  return LIGHT_CHOICES.includes(raw) ? raw : "white";
}

/**
 * Builds the full URL hash combining lighting state, photo-mode state,
 * glass-of-water slider state, metal/thin-film slider state, and spectroscope
 * light state (omitting defaults).
 */
export function hashWithPhoto(
  state,
  photoState = {},
  glassState = null,
  metalFilmState = null,
  lightChoice = "white",
) {
  const base = hashFromState(state).replace(/^#/, "");
  const parts = base ? [base] : [];
  if (photoState.scene && photoState.scene !== "materials") parts.push(`scene=${photoState.scene}`);
  if (photoState.scene === "spectroscope" && lightChoice && lightChoice !== "white") {
    parts.push(`light=${lightChoice}`);
  }
  if (photoState.scene === "glass" && glassState) {
    if (Math.abs(glassState.ior - DEFAULT_GLASS.ior) > 1e-3) {
      parts.push(`ior=${glassState.ior.toFixed(3).replace(/\.?0+$/, "")}`);
    }
    if (Math.abs(glassState.roughness - DEFAULT_GLASS.roughness) > 1e-3) {
      parts.push(`rough=${glassState.roughness.toFixed(2).replace(/\.?0+$/, "")}`);
    }
    if (Math.abs(glassState.tint - DEFAULT_GLASS.tint) > 1e-3) {
      parts.push(`tint=${glassState.tint.toFixed(2).replace(/\.?0+$/, "")}`);
    }
  }
  if (photoState.scene === "temper" && metalFilmState) {
    if (metalFilmState.metal && metalFilmState.metal !== DEFAULT_METAL_FILM.metal) {
      parts.push(`metal=${metalFilmState.metal}`);
    }
    if (Math.abs(metalFilmState.film - DEFAULT_METAL_FILM.film) >= 1) {
      parts.push(`film=${Math.round(metalFilmState.film)}`);
    }
  }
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
  const idx = PHOTO_SCENES.indexOf(scene);
  return idx >= 0 ? idx : 0;
}

/**
 * Parses optional orbit camera offsets (`yaw`, `pitch` in degrees) from the
 * URL hash so deep-linked scenes can aim away from screen-space occluders.
 * Pure: no DOM.
 * @param {string} hash
 * @returns {{ yaw: number, pitch: number }}
 */
export function orbitPoseFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const parse = (key, limit) => {
    const raw = p.get(key);
    if (raw == null || raw === "") return 0;
    const v = Number(raw);
    return Number.isFinite(v) ? Math.max(-limit, Math.min(limit, v)) : 0;
  };
  return {
    yaw: parse("yaw", 360),
    pitch: parse("pitch", 85),
  };
}

/**
 * Parses all URL-hash state slices for the materials demo at once.
 * Pure: no DOM.
 * @param {string} hash
 */
export function parseDemoHash(hash) {
  return {
    state: stateFromHash(hash),
    photoState: photoStateFromHash(hash),
    glassState: glassStateFromHash(hash),
    metalFilmState: metalFilmStateFromHash(hash),
    lightChoice: lightStateFromHash(hash),
  };
}
