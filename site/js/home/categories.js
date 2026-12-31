// Subject classification for the full demo gallery.
// Any slug not listed here lands in "More" so newly added demos never disappear.

export const SUBJECTS = [
  "Light & rendering",
  "Earth & sky",
  "Water",
  "Life",
  "Mind & body",
  "Physics & engineering",
  "Electricity",
  "Fun & puzzles",
];

export const FALLBACK_SUBJECT = "More";

export const SUBJECT_BY_SLUG = Object.freeze({
  // Light & rendering
  "flagship-room": "Light & rendering",
  obscura: "Light & rendering",
  lenses: "Light & rendering",
  night: "Light & rendering",
  air: "Light & rendering",
  camera: "Light & rendering",
  "imported-model": "Light & rendering",
  house: "Light & rendering",
  materials: "Light & rendering",
  "material-catalog": "Light & rendering",
  "material-library": "Light & rendering",
  shadows: "Light & rendering",
  smoothness: "Light & rendering",
  colour: "Light & rendering",
  indirect: "Light & rendering",
  films: "Light & rendering",

  // Earth & sky
  sun: "Earth & sky",
  weather: "Earth & sky",
  landscape: "Earth & sky",
  world: "Earth & sky",
  winter: "Earth & sky",
  wind: "Earth & sky",
  clouds: "Earth & sky",
  lightning: "Earth & sky",
  dunes: "Earth & sky",
  lava: "Earth & sky",
  wildfire: "Earth & sky",
  quakes: "Earth & sky",
  glaciers: "Earth & sky",
  aurora: "Earth & sky",
  avalanche: "Earth & sky",
  hurricanes: "Earth & sky",
  orbits: "Earth & sky",

  // Water
  fluids: "Water",
  moisture: "Water",
  sea: "Water",
  caustics: "Water",
  rivers: "Water",
  tides: "Water",
  surf: "Water",
  "frozen-lake": "Water",
  caves: "Water",

  // Life
  flocks: "Life",
  garden: "Life",
  forest: "Life",
  life: "Life",
  gaits: "Life",
  fireflies: "Life",
  patterns: "Life",
  ants: "Life",
  epidemics: "Life",
  evolution: "Life",

  // Mind & body
  bioelectric: "Mind & body",
  hemodynamics: "Mind & body",
  signals: "Mind & body",
  neurons: "Mind & body",
  perception: "Mind & body",
  rhythms: "Mind & body",
  learn: "Mind & body",
  turbid: "Mind & body",

  // Physics & engineering
  acoustics: "Physics & engineering",
  analogies: "Physics & engineering",
  physics: "Physics & engineering",
  mechanisms: "Physics & engineering",
  hands: "Physics & engineering",
  softbodies: "Physics & engineering",
  waves: "Physics & engineering",
  thermal: "Physics & engineering",
  walk: "Physics & engineering",
  chemistry: "Physics & engineering",
  flames: "Physics & engineering",
  breakage: "Physics & engineering",
  granular: "Physics & engineering",

  // Electricity
  "circuit-3d": "Electricity",
  "circuit-3d-parallel": "Electricity",
  "circuit-lab": "Electricity",
  "hello-circuit": "Electricity",
  "rc-charging": "Electricity",
  sandbox: "Electricity",

  // Fun & puzzles
  "circuit-puzzles": "Fun & puzzles",
  ciphers: "Fun & puzzles",
});

/** Return the subject label for a demo slug, falling back to "More". */
export function categoryForSlug(slug) {
  return SUBJECT_BY_SLUG[slug] || FALLBACK_SUBJECT;
}

/**
 * Group manifest entries by subject in canonical display order.
 * Unmapped slugs are collected in a trailing "More" group.
 */
export function groupDemos(manifest) {
  const buckets = new Map();
  for (const subject of SUBJECTS) buckets.set(subject, []);
  const more = [];

  for (const demo of Array.isArray(manifest) ? manifest : []) {
    const subject = categoryForSlug(demo.slug);
    if (buckets.has(subject)) buckets.get(subject).push(demo);
    else more.push(demo);
  }

  const groups = [];
  for (const [subject, demos] of buckets) {
    if (demos.length) groups.push({ subject, demos });
  }
  if (more.length) groups.push({ subject: FALLBACK_SUBJECT, demos: more });
  return groups;
}
