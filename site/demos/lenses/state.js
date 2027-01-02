// state.js — the "Lenses and mirrors" demo's page state, read from and written
// to the URL hash so every bench configuration is a shareable, capturable link.
// Pure: no DOM.
//
//   #bench=magnifier&u=0.04      magnifying glass (f = 0.05 m, u = 0.04 m)
//   #bench=spectacles&near=1.0   reading glasses for a 1 m near point (+3 D)
//   #bench=spectacles&far=0.5    distance glasses for a 0.5 m far point (-2 D)
//   #bench=anamorphic            anamorphic cylinder mirror on a smeared table
//   #bench=anamorphic&mirror=cone anamorphic cone mirror on a radial ring smear

import { ANAMORPHIC_MIRRORS, LENS_BENCHES, LENS_FORMS } from "../../js/engines/optics.js";

export const FOCAL_MIN_M = 0.025;
export const FOCAL_MAX_M = 0.40;
export const OBJECT_MIN_M = 0.015;
export const OBJECT_MAX_M = 0.25;
export const EYE_POINT_MIN_M = 0.25;
export const EYE_POINT_MAX_M = 3.0;
export const RADIUS_MIN_M = 0.02;
export const RADIUS_MAX_M = 0.07;
export const EYE_DIST_MIN_M = 0.28;
export const EYE_DIST_MAX_M = 0.70;
export const CONE_ANGLE_MIN_DEG = 22;
export const CONE_ANGLE_MAX_DEG = 38;

export const DEFAULTS = Object.freeze({
  bench: "magnifier",
  focalLengthM: 0.05,
  objectDistanceM: 0.04,
  apertureM: 0.03,
  edgeRays: false,
  lensForm: "flat-first",
  spectaclesMode: "reading",
  eyePointM: 1.0,
  worn: false,
  radiusM: 0.04,
  heightM: 0.12,
  eyeHeightM: 0.36,
  eyeDistanceM: 0.44,
  anamorphicMirror: "cylinder",
  coneHalfAngleDeg: 30,
  raindropReflections: 1,
});

const clamp = (x, lo, hi) => Math.min(hi, Math.max(lo, x));
const round3 = (x) => Math.round(x * 1000) / 1000;
const isFlagOn = (v) => v === "on" || v === "1" || v === "true";

/**
 * Parses URL hash parameters into a validated Lenses & Mirrors state object.
 * @param {string} hash
 */
export function stateFromHash(hash) {
  const p = new URLSearchParams(String(hash).replace(/^#/, ""));
  const benchRaw = p.get("bench");
  const bench = LENS_BENCHES.includes(benchRaw) ? benchRaw : DEFAULTS.bench;

  const fRaw = Number(p.get("f"));
  const uRaw = Number(p.get("u"));
  const nearRaw = Number(p.get("near"));
  const farRaw = Number(p.get("far"));
  const rRaw = Number(p.get("r"));
  const ezRaw = Number(p.get("ez"));
  const mirrorRaw = p.get("mirror");
  const anamorphicMirror = ANAMORPHIC_MIRRORS.includes(mirrorRaw)
    ? mirrorRaw
    : DEFAULTS.anamorphicMirror;
  const angleRaw = Number(p.get("angle"));

  let spectaclesMode = DEFAULTS.spectaclesMode;
  let eyePointM = DEFAULTS.eyePointM;
  if (p.has("far") && Number.isFinite(farRaw) && farRaw > 0) {
    spectaclesMode = "distance";
    eyePointM = clamp(round3(farRaw), EYE_POINT_MIN_M, EYE_POINT_MAX_M);
  } else if (p.has("near") && Number.isFinite(nearRaw) && nearRaw > 0) {
    spectaclesMode = "reading";
    eyePointM = clamp(round3(nearRaw), EYE_POINT_MIN_M, EYE_POINT_MAX_M);
  } else if (p.get("mode") === "distance") {
    spectaclesMode = "distance";
    eyePointM = 0.5;
  }

  const worn = isFlagOn(p.get("glasses"));
  const edgeRays = isFlagOn(p.get("edge"));
  const formRaw = p.get("form");
  const lensForm = LENS_FORMS.includes(formRaw) ? formRaw : DEFAULTS.lensForm;
  const raindropReflections = p.get("k") === "2" ? 2 : DEFAULTS.raindropReflections;

  return {
    bench,
    focalLengthM:
      p.has("f") && Number.isFinite(fRaw) && fRaw > 0
        ? clamp(round3(fRaw), FOCAL_MIN_M, FOCAL_MAX_M)
        : DEFAULTS.focalLengthM,
    objectDistanceM:
      p.has("u") && Number.isFinite(uRaw) && uRaw > 0
        ? clamp(round3(uRaw), OBJECT_MIN_M, OBJECT_MAX_M)
        : DEFAULTS.objectDistanceM,
    apertureM: DEFAULTS.apertureM,
    edgeRays,
    lensForm,
    spectaclesMode,
    eyePointM,
    worn,
    radiusM:
      p.has("r") && Number.isFinite(rRaw) && rRaw > 0
        ? clamp(round3(rRaw), RADIUS_MIN_M, RADIUS_MAX_M)
        : DEFAULTS.radiusM,
    heightM: DEFAULTS.heightM,
    eyeHeightM: DEFAULTS.eyeHeightM,
    eyeDistanceM:
      p.has("ez") && Number.isFinite(ezRaw) && ezRaw > 0
        ? clamp(round3(ezRaw), EYE_DIST_MIN_M, EYE_DIST_MAX_M)
        : DEFAULTS.eyeDistanceM,
    anamorphicMirror,
    coneHalfAngleDeg:
      p.has("angle") && Number.isFinite(angleRaw) && angleRaw > 0
        ? clamp(Math.round(angleRaw), CONE_ANGLE_MIN_DEG, CONE_ANGLE_MAX_DEG)
        : DEFAULTS.coneHalfAngleDeg,
    raindropReflections,
  };
}

/** Formats `state` back to a compact URL hash string (omitting defaults). */
export function hashFromState(state) {
  const s = { ...DEFAULTS, ...state };
  const p = [];
  if (s.bench !== DEFAULTS.bench) p.push(`bench=${s.bench}`);
  if (s.bench === "magnifier") {
    if (s.objectDistanceM !== DEFAULTS.objectDistanceM) p.push(`u=${s.objectDistanceM}`);
    if (s.focalLengthM !== DEFAULTS.focalLengthM) p.push(`f=${s.focalLengthM}`);
    if (s.edgeRays) p.push("edge=on");
    if (s.lensForm !== DEFAULTS.lensForm) p.push(`form=${s.lensForm}`);
  } else if (s.bench === "spectacles") {
    if (s.spectaclesMode === "distance") {
      p.push(`far=${s.eyePointM}`);
    } else {
      p.push(`near=${s.eyePointM}`);
    }
    if (s.worn) p.push("glasses=on");
  } else if (s.bench === "anamorphic") {
    if (s.anamorphicMirror !== DEFAULTS.anamorphicMirror) p.push(`mirror=${s.anamorphicMirror}`);
    if (s.anamorphicMirror === "cone") {
      if (s.coneHalfAngleDeg !== DEFAULTS.coneHalfAngleDeg) p.push(`angle=${s.coneHalfAngleDeg}`);
    } else if (s.radiusM !== DEFAULTS.radiusM) {
      p.push(`r=${s.radiusM}`);
    }
    if (s.eyeDistanceM !== DEFAULTS.eyeDistanceM) p.push(`ez=${s.eyeDistanceM}`);
  } else if (s.bench === "raindrop") {
    if (s.raindropReflections === 2) p.push("k=2");
  }
  return p.length ? `#${p.join("&")}` : "";
}
