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
    wind: 0,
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
    wind: 0,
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
    wind: 0,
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
    wind: 0,
  },
  "birch-breeze": {
    title: "Silver birch in a gentle breeze — modal branch sway and twig flutter",
    blurb: "Each branch oscillates at its Euler–Bernoulli first cantilever frequency driven by aerodynamic drag ½ρC_dAv² from WeatherSim wind and gusts; parent-to-child coupling carries outer twigs that flutter faster than the trunk.",
    hint: "Drag the Wind speed slider from Still (0 m/s) to Storm (24 m/s), or watch twigs flutter faster than primary limbs.",
    species: "birch",
    age: 34,
    competition: "alone",
    doy: 178,
    temp: 21,
    hour: 14.8,
    wind: 5.5,
  },
  "storm-sapling": {
    title: "Storm wind — flexible sapling bent far over beside a sturdy old oak",
    blurb: "Bending stiffness scales with radius to the fourth power (EI ∝ r⁴): under the same 24 m/s storm gusts, the slender young birch sapling on the right arches sharply over while the thick 50-year oak trunk on the left barely moves.",
    hint: "Compare the old oak trunk lean with the slender sapling bend angle in the sidebar, or click Still (0 m/s) to calm the storm.",
    species: "oak",
    age: 50,
    competition: "alone",
    doy: 195,
    temp: 16,
    hour: 15.2,
    wind: 24.0,
  },
  "meadow-gusts": {
    title: "Gusty meadow — travelling wind waves rolling across instanced grass",
    blurb: "Rust steps a 2D tile grid of damped grass oscillators driven by a seeded scrolling gust field moving at the wind speed, uploading the per-tile bend texture each frame for the GPU vertex shader to bend thousands of blades.",
    hint: "Watch sunlit gust crests roll across the meadow at the wind speed. Set Wind to 0 m/s for completely still air.",
    species: "birch",
    age: 32,
    competition: "alone",
    doy: 175,
    temp: 22,
    hour: 15.8,
    wind: 7.5,
    fallMode: "mixed",
    probeKind: "compare",
    drought: 0,
  },
  "autumn-fall": {
    title: "Autumn leaf fall — flutter, tumble, and spinning maple samaras",
    blurb: "Each falling leaf solves the Andersen, Pesavento & Wang (2005) quasi-steady plate model: light, thin leaves flutter side to side while thick, heavy leaves tumble end over end. Drop one specimen at a time in the sidebar to trace its exact trajectory.",
    hint: "Switch between Still and Breeze to see leaves drift downwind, or pick Light vs heavy to compare fluttering and tumbling side by side.",
    species: "maple",
    age: 30,
    competition: "alone",
    doy: 292,
    temp: 7.5,
    hour: 15.4,
    wind: 0,
    fallMode: "mixed",
    probeKind: "compare",
    drought: 0,
  },
  "samara-dispersal": {
    title: "Maple samaras — autorotating helicopter seeds carried across a field",
    blurb: "Blade-element momentum balance across the coned rotor disc (~20° coning angle; Norberg 1973, Azuma & Yasuda 1989) slows maple samaras to ~1.0 m/s so a steady autumn breeze carries them far downwind (x ≈ H·U/v_t).",
    hint: "Adjust Wind speed to see ballistic dispersal distance H·U/v_t stretch across the meadow, or drop a single samara in the sidebar.",
    species: "maple",
    age: 28,
    competition: "alone",
    doy: 294,
    temp: 8.5,
    hour: 15.2,
    wind: 4.5,
    fallMode: "samaras",
    probeKind: "samara",
    drought: 0,
  },
  "root-taproot": {
    title: "Seedling taproot — gravitropic growth at 1 cm/day in moist loam",
    blurb: "A newly germinated oak seedling sends its primary taproot straight downward under gravitropism in uniform wet loam (0.30 m after 30 days) as first-order lateral roots begin emerging behind the apical zone.",
    hint: "Click anywhere in the cut-away soil panel to pour water, step +5 days, or switch to Watered side to watch hydrotropism bend the roots.",
    species: "oak",
    age: 3,
    competition: "alone",
    doy: 160,
    temp: 20,
    hour: 13.5,
    wind: 0,
    drought: 0,
  },
  "root-hydrotropism": {
    title: "Watered side — roots bending toward moist soil (hydrotropism)",
    blurb: "Watering the right side of the soil profile creates a capillary moisture plume solved by simbiguity-moisture's Richards grid. Growing root tips sense the moisture gradient and curve toward the wet pocket, shifting the root-length centroid positively toward the water.",
    hint: "Click Water left or click directly inside the soil cutaway to wet a new spot, then click +5 days or Grow roots to watch tips steer toward it.",
    species: "oak",
    age: 10,
    competition: "alone",
    doy: 175,
    temp: 22,
    hour: 14.0,
    wind: 0,
    drought: 0.18,
  },
  "root-drought": {
    title: "Drought & wilting — Feddes uptake falling to zero at −1.5 MPa",
    blurb: "As soil matric potential drops past the stress onset toward permanent wilting (−1.5 MPa), Feddes water uptake falls off and stops completely. With transpiration unmet, the tree's foliage above ground visibly droops and loses turgor.",
    hint: "Drag the Drought slider from 0% (wet) to 100% (wilted) or click Water evenly to relieve drought stress and watch leaves recover.",
    species: "oak",
    age: 14,
    competition: "alone",
    doy: 210,
    temp: 31,
    hour: 14.5,
    wind: 0,
    drought: 0.95,
  },
  "root-competition": {
    title: "Competing roots — two neighbouring plants sharing one soil-moisture field",
    blurb: "Two neighbouring oaks draw water from the same Richards soil profile. Where their root zones overlap in the centre, combined uptake depletes moisture twice as fast, drying a visible trough between them and steering outer roots into untapped moist soil.",
    hint: "Step +5 days to watch the shared central soil dry further, or pour water into the depleted zone between the two trees.",
    species: "oak",
    age: 12,
    competition: "pair",
    doy: 185,
    temp: 23,
    hour: 14.0,
    wind: 0,
    drought: 0.25,
  },
  "cut-trunk": {
    title: "Cut the trunk — a century of weather recorded in growth rings and wood grain",
    blurb: "A simplified Vaganov–Shashkin ring model turns 100 years of growing-season temperature and soil moisture into annual ring widths and latewood fractions. The same ring widths drive both the concentric end-grain disc and the sawn plank texture in simbiguity-texture, while standardisation removes the biological age trend so two valley trees cross-date to the exact year.",
    hint: "Drag the Drought decade slider to watch narrow, dark latewood rings shift across both the end-grain disc and the sawn plank, or switch to Cross-dating to match a second tree from the same valley.",
    species: "oak",
    age: 50,
    competition: "alone",
    doy: 185,
    temp: 22,
    hour: 14.2,
    wind: 0,
    trunkView: "end-grain",
    droughtStart: 40,
    droughtSeverity: 0.85,
    sampleShift: 24,
  },
});

const VALID_SCENES = Object.keys(SCENE_META);
const VALID_SPECIES = ["oak", "birch", "maple", "pine", "apple", "hedge"];
const VALID_COMP = ["alone", "pair", "stand"];
const VALID_FALL_MODES = ["mixed", "leaves", "samaras", "compare"];
const VALID_PROBES = ["light-leaf", "heavy-leaf", "samara", "compare"];

export function isFallScene(scene) {
  return scene === "autumn-fall" || scene === "samara-dispersal";
}
const VALID_TRUNK_VIEWS = ["end-grain", "cross-date", "plank"];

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
    wind: m.wind,
    fallMode: m.fallMode || "mixed",
    probeKind: m.probeKind || "compare",
    drought: m.drought ?? 0,
    still: false,
    trunkView: m.trunkView || "end-grain",
    droughtStart: m.droughtStart ?? 40,
    droughtSeverity: m.droughtSeverity ?? 0.85,
    sampleShift: m.sampleShift ?? 24,
    dist: null,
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
  if (params.has("wind")) {
    const wind = Number(params.get("wind"));
    if (Number.isFinite(wind) && wind >= 0 && wind <= 35) base.wind = wind;
  }
  const fm = params.get("fall");
  if (fm && VALID_FALL_MODES.includes(fm)) base.fallMode = fm;
  const pr = params.get("probe");
  if (pr && VALID_PROBES.includes(pr)) base.probeKind = pr;
  const view = params.get("view");
  if (view && VALID_TRUNK_VIEWS.includes(view)) base.trunkView = view;
  if (params.has("drought")) {
    const drought = Number(params.get("drought"));
    if (base.scene === "cut-trunk") {
      if (Number.isFinite(drought) && drought >= 5 && drought <= 85) {
        base.droughtStart = Math.round(drought);
      }
    } else if (Number.isFinite(drought) && drought >= 0 && drought <= 1) {
      base.drought = drought;
    }
  }
  if (params.has("sev")) {
    const sev = Number(params.get("sev"));
    if (Number.isFinite(sev) && sev >= 0 && sev <= 1) base.droughtSeverity = sev;
  }
  if (params.has("shift")) {
    const shift = Number(params.get("shift"));
    if (Number.isFinite(shift) && shift >= 5 && shift <= 42) {
      base.sampleShift = Math.round(shift);
    }
  }
  base.still = params.get("still") === "1";
  if (params.has("dist")) {
    const dist = Number(params.get("dist"));
    if (Number.isFinite(dist) && dist >= 2.5 && dist <= 120) base.dist = dist;
  }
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
  if (Math.abs(state.wind - def.wind) > 0.05) params.set("wind", state.wind.toFixed(1));
  if (isFallScene(state.scene)) {
    if (state.fallMode && state.fallMode !== (def.fallMode || "mixed")) {
      params.set("fall", state.fallMode);
    }
    if (state.probeKind && state.probeKind !== (def.probeKind || "compare")) {
      params.set("probe", state.probeKind);
    }
  }
  if (state.scene === "cut-trunk") {
    if (state.trunkView !== (def.trunkView || "end-grain")) params.set("view", state.trunkView);
    if (state.droughtStart !== (def.droughtStart ?? 40)) {
      params.set("drought", String(state.droughtStart));
    }
    if (Math.abs(state.droughtSeverity - (def.droughtSeverity ?? 0.85)) > 0.02) {
      params.set("sev", state.droughtSeverity.toFixed(2));
    }
    if (state.sampleShift !== (def.sampleShift ?? 24)) {
      params.set("shift", String(state.sampleShift));
    }
  } else if (Math.abs((state.drought ?? 0) - (def.drought ?? 0)) > 0.02) {
    params.set("drought", (state.drought ?? 0).toFixed(2));
  }
  if (state.still) params.set("still", "1");
  if (state.dist != null) params.set("dist", state.dist.toFixed(1));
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
