export const DEFAULT_STATE = Object.freeze({
  view: "head",
  model: "shells",
  reference: "average",
  angle: 90,
  depth: 62,
  posAngle: 20,
  axis: 60,
  swap: "none",
  mislabel: false,
  trueIdx: 3,
  silentAmp: 1.2,
});

const VALID_VIEWS = new Set(["head", "heart", "silent"]);
const VALID_MODELS = new Set(["infinite", "sphere", "shells"]);
const VALID_REFS = new Set(["average", "ears", "cz"]);
const VALID_SWAPS = new Set(["none", "ra-la", "ra-ll", "la-ll"]);

function clampNumber(val, min, max, fallback) {
  const n = Number(val);
  if (!Number.isFinite(n)) return fallback;
  return Math.max(min, Math.min(max, n));
}

export function parseHash(hashString) {
  const state = { ...DEFAULT_STATE };
  const raw = (hashString || "").replace(/^#/, "");
  if (!raw) return state;

  const params = new URLSearchParams(raw);
  const view = params.get("view");
  if (view && VALID_VIEWS.has(view)) state.view = view;

  const model = params.get("model");
  if (model && VALID_MODELS.has(model)) state.model = model;

  const ref = params.get("reference");
  if (ref && VALID_REFS.has(ref)) state.reference = ref;

  if (params.has("angle")) {
    state.angle = clampNumber(params.get("angle"), 0, 180, state.angle);
  }
  if (params.has("depth")) {
    state.depth = clampNumber(params.get("depth"), 0, 72, state.depth);
  }
  if (params.has("posAngle")) {
    state.posAngle = clampNumber(params.get("posAngle"), -180, 180, state.posAngle);
  }
  if (params.has("axis")) {
    state.axis = clampNumber(params.get("axis"), -90, 180, state.axis);
  }
  const swap = params.get("swap");
  if (swap && VALID_SWAPS.has(swap)) state.swap = swap;

  if (params.has("mislabel")) {
    state.mislabel = params.get("mislabel") === "1" || params.get("mislabel") === "true";
  }
  if (params.has("trueIdx")) {
    state.trueIdx = Math.round(clampNumber(params.get("trueIdx"), 0, 17, state.trueIdx));
  }
  if (params.has("silentAmp")) {
    state.silentAmp = clampNumber(params.get("silentAmp"), 0, 2.5, state.silentAmp);
  }
  return state;
}

export function serializeHash(state) {
  const params = new URLSearchParams();
  params.set("view", state.view);
  if (state.view === "head") {
    params.set("model", state.model);
    params.set("reference", state.reference);
    params.set("angle", String(Math.round(state.angle)));
    params.set("depth", String(Math.round(state.depth)));
    params.set("posAngle", String(Math.round(state.posAngle)));
  } else if (state.view === "heart") {
    params.set("axis", String(Math.round(state.axis)));
    params.set("swap", state.swap);
    if (state.mislabel) params.set("mislabel", "1");
  } else if (state.view === "silent") {
    params.set("trueIdx", String(state.trueIdx));
    params.set("silentAmp", state.silentAmp.toFixed(2));
  }
  return "#" + params.toString();
}

/**
 * Converts head-view polar controls (`depth` mm, `posAngle` deg, `angle` deg
 * where 0° = radial outward, 90° = tangential) into 3D dipole position (m) and
 * 10 nA·m dipole moment (A·m) inside the upper hemisphere of the head.
 */
export function dipoleFromHeadControls(state) {
  const r = (state.depth / 1000) * 1.0; // metres (0 .. 0.072 m < 0.079 m brain radius)
  const polarRad = (42 * Math.PI) / 180; // upper cortex latitude
  const azRad = (state.posAngle * Math.PI) / 180;
  const dirX = Math.sin(polarRad) * Math.sin(azRad);
  const dirY = Math.cos(polarRad);
  const dirZ = Math.sin(polarRad) * Math.cos(azRad);

  const posX = r * dirX;
  const posY = r * dirY;
  const posZ = r * dirZ;

  // Radial unit vector (or +Y at the exact centre) and a perpendicular tangential unit vector.
  const radVec = r > 1e-6 ? [dirX, dirY, dirZ] : [0, 1, 0];
  // Tangential direction along local East/azimuth: (cos az, 0, -sin az)
  const tangVec = [Math.cos(azRad), 0, -Math.sin(azRad)];

  const tilt = (state.angle * Math.PI) / 180;
  const mag = 10e-9; // 10 nA·m
  const momX = mag * (Math.cos(tilt) * radVec[0] + Math.sin(tilt) * tangVec[0]);
  const momY = mag * (Math.cos(tilt) * radVec[1] + Math.sin(tilt) * tangVec[1]);
  const momZ = mag * (Math.cos(tilt) * radVec[2] + Math.sin(tilt) * tangVec[2]);

  return { posX, posY, posZ, momX, momY, momZ };
}
