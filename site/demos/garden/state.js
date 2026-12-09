// state.js — pure URL hash parser and scene metadata for the Garden demo.

export const SCENE_META = Object.freeze({
  "field-oak": {
    title: "Field oak — 50 years of space colonisation in open sunlight",
    blurb: "Grown from a seedling over 50 years with no neighbours: buds spread into a wide dome crown while Leonardo's pipe model thickens the trunk to conserve cross-sectional area at every fork.",
    hint: "Drag to orbit, scroll to zoom. Scrub age from seedling to 50 years, switch species, or add a competing tree beside it.",
    species: "oak",
    age: 50,
    competition: "alone",
    doy: 185,
    temp: 22,
    hour: 14.2,
  },
  "crowded-stand": {
    title: "Crowded stand — the same oak competing with neighbours for light",
    blurb: "Identical oak seed grown for 50 years surrounded by four competing trees on the 3D shadow-voxel grid: shaded lower limbs self-prune and shoots race upward into a tall, narrow crown.",
    hint: "Compare the height/width aspect ratio with the Field oak tab. Orbit around the stand to inspect self-pruned lower trunks.",
    species: "oak",
    age: 50,
    competition: "stand",
    doy: 185,
    temp: 21,
    hour: 13.8,
  },
  "birch-seasons": {
    title: "Silver birch through the seasons — bud, summer green, autumn gold, bare",
    blurb: "Leaf reflectance and transmittance come from PROSPECT-style mixing of cited chlorophyll a/b and carotenoid spectra: as chlorophyll breaks down in October, persistent beta-carotene turns the birch golden yellow before abscission.",
    hint: "Use the season buttons or scrub Day of Year (1–365) and watch the 380–780 nm leaf reflectance spectrum shift in real time.",
    species: "birch",
    age: 36,
    competition: "alone",
    doy: 286,
    temp: 10,
    hour: 14.5,
  },
  "autumn-maple": {
    title: "Back-lit autumn maple — anthocyanin crimson and diffuse leaf translucency",
    blurb: "Cool autumn air triggers vacuolar anthocyanin synthesis that absorbs green light near 530 nm while transmitting red; viewed against the low afternoon sun, leaves glow from behind via PBR diffuse transmission.",
    hint: "Lower temperature or scrub Day of Year and Sun Hour to see back-lit leaf transmittance glow through the crimson canopy.",
    species: "maple",
    age: 42,
    competition: "alone",
    doy: 288,
    temp: 6.5,
    hour: 16.0,
  },
});

const VALID_SCENES = Object.keys(SCENE_META);
const VALID_SPECIES = ["oak", "birch", "maple", "pine", "apple", "hedge"];
const VALID_COMP = ["alone", "pair", "stand"];

export function defaultSceneState(scene = "field-oak") {
  const key = VALID_SCENES.includes(scene) ? scene : "field-oak";
  const m = SCENE_META[key];
  return {
    scene: key,
    species: m.species,
    age: m.age,
    competition: m.competition,
    doy: m.doy,
    temp: m.temp,
    hour: m.hour,
    still: false,
  };
}

export function stateFromHash(hash) {
  const raw = (hash || "").replace(/^#/, "");
  const params = new URLSearchParams(raw);
  const base = defaultSceneState(params.get("scene") || "field-oak");
  const sp = params.get("species");
  if (sp && VALID_SPECIES.includes(sp)) base.species = sp;
  const comp = params.get("comp");
  if (comp && VALID_COMP.includes(comp)) base.competition = comp;
  if (params.has("age")) {
    const age = Number(params.get("age"));
    if (Number.isFinite(age) && age >= 1 && age <= 60) base.age = Math.round(age);
  }
  if (params.has("doy")) {
    const doy = Number(params.get("doy"));
    if (Number.isFinite(doy) && doy >= 1 && doy <= 365) base.doy = Math.round(doy);
  }
  if (params.has("temp")) {
    const temp = Number(params.get("temp"));
    if (Number.isFinite(temp) && temp >= -10 && temp <= 40) base.temp = temp;
  }
  if (params.has("hour")) {
    const hour = Number(params.get("hour"));
    if (Number.isFinite(hour) && hour >= 6 && hour <= 20) base.hour = hour;
  }
  base.still = params.get("still") === "1";
  return base;
}

export function hashFromState(state) {
  const params = new URLSearchParams();
  params.set("scene", state.scene);
  const def = SCENE_META[state.scene];
  if (state.species !== def.species) params.set("species", state.species);
  if (state.age !== def.age) params.set("age", String(state.age));
  if (state.competition !== def.competition) params.set("comp", state.competition);
  if (Math.round(state.doy) !== def.doy) params.set("doy", String(Math.round(state.doy)));
  if (Math.abs(state.temp - def.temp) > 0.2) params.set("temp", state.temp.toFixed(1));
  if (Math.abs(state.hour - def.hour) > 0.05) params.set("hour", state.hour.toFixed(1));
  if (state.still) params.set("still", "1");
  return `#${params.toString()}`;
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const MONTH_LEN = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

export function formatDayOfYear(doy) {
  let rem = Math.max(1, Math.min(365, Math.round(doy)));
  for (let i = 0; i < 12; i++) {
    if (rem <= MONTH_LEN[i]) return `${MONTHS[i]} ${rem}`;
    rem -= MONTH_LEN[i];
  }
  return "Dec 31";
}
