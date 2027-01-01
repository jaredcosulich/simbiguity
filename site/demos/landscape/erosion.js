// erosion.js — Pure state, hash parsing, formatting and control helpers for
// the water-carved landscape evolution modes in site/demos/landscape/.

import { hashFromState } from "./state.js";

/** Curated erosion presets served by `simbiguity-terrain-wasm`. */
export const EROSION_PRESETS = Object.freeze(["plateau", "mesa", "basin", "storm"]);

/** Default erosion state (inactive until an erosion world is chosen). */
export const EROSION_DEFAULTS = Object.freeze({
  preset: null,
  years: 0,
  storm: 0,
  seed: 42,
});

/** Clamps geological years to `0..=5_000_000`. */
export function clampYears(y) {
  return Number.isFinite(y) ? Math.min(5_000_000, Math.max(0, Math.round(y))) : 0;
}

/** Clamps storm duration seconds to `0..=600`. */
export function clampStorm(s) {
  return Number.isFinite(s) ? Math.min(600, Math.max(0, Math.round(s))) : 0;
}

/** Parses erosion-specific parameters from the URL hash. */
export function erosionStateFromHash(hash) {
  const e = { ...EROSION_DEFAULTS };
  const raw = (hash || "").replace(/^#/, "");
  if (!raw) return e;
  const params = new URLSearchParams(raw);
  const w = params.get("world");
  if (EROSION_PRESETS.includes(w)) e.preset = w;
  if (params.has("years")) e.years = clampYears(Number(params.get("years")));
  if (params.has("storm")) e.storm = clampStorm(Number(params.get("storm")));
  if (params.has("seed")) {
    const n = Number(params.get("seed"));
    if (Number.isInteger(n) && n >= 0) e.seed = n;
  }
  return e;
}

/** Serializes combined base + erosion landscape state into a clean URL hash. */
export function combinedHash(baseState, erosionState) {
  if (!erosionState || !erosionState.preset) {
    return hashFromState(baseState);
  }
  const baseHash = hashFromState({ ...baseState, world: "hills" });
  const params = new URLSearchParams(baseHash.replace(/^#/, ""));
  params.set("world", erosionState.preset);
  if (erosionState.preset === "storm") {
    if (erosionState.storm > 0) params.set("storm", String(Math.round(erosionState.storm)));
  } else if (erosionState.years > 0) {
    params.set("years", String(Math.round(erosionState.years)));
  }
  if (erosionState.seed !== EROSION_DEFAULTS.seed) {
    params.set("seed", String(erosionState.seed));
  }
  const str = params.toString();
  return str ? `#${str}` : "";
}

/** Formats elapsed geological years or storm seconds for the counter readout. */
export function formatErosionTime(preset, years, stormSeconds) {
  if (preset === "storm") {
    return `${Math.round(stormSeconds)} s storm`;
  }
  const y = Math.round(years);
  if (y >= 1_000_000) return `${(y / 1_000_000).toFixed(2)} Myr`;
  if (y >= 1_000) return `${Math.round(y / 1_000).toLocaleString("en-US")} kyr`;
  return `${y.toLocaleString("en-US")} yr`;
}

/** Formats mean channel steepness `k_s = S·√A` beside steady-state `U/K`. */
export function formatChannelSteepness(preset, ks, uOverK) {
  if (preset === "storm" || !Number.isFinite(ks) || !Number.isFinite(uOverK)) {
    return "–";
  }
  return `k_s = ${ks.toFixed(1)} m (U/K = ${uOverK.toFixed(1)} m)`;
}

/** Formats readouts specific to an eroded `TerrainWorld`. */
export function erodedReadoutText(r, preset) {
  const pct = (v) => `${(v * 100).toFixed(1)}%`;
  const totalMin = Math.round(r.hour * 60);
  const hh = String(Math.floor(totalMin / 60) % 24).padStart(2, "0");
  const mm = String(totalMin % 60).padStart(2, "0");
  return {
    "r-pos": `${r.eye.x.toFixed(0)} m, ${r.eye.z.toFixed(0)} m`,
    "r-alt": `${r.eye.y.toFixed(0)} m · ${r.reliefMeters.toFixed(0)} m relief`,
    "r-sun": `${hh}:${mm} (${r.sunElevationDeg.toFixed(1)}°)`,
    "r-t4": `R ${pct(r.transmittance4km[0])} · G ${pct(r.transmittance4km[1])} · B ${pct(r.transmittance4km[2])}`,
    "r-t10": pct(r.transmittance10kmG),
    "r-clipmap": `${r.clipmapRings} rings · ${r.clipmapVertices.toLocaleString("en-US")} verts`,
    "r-inst": preset === "storm" ? "Virtual pipes" : "Stream power",
    "r-years": formatErosionTime(preset, r.elapsedYears, r.elapsedStormSeconds),
    "r-ks": formatChannelSteepness(preset, r.channelSteepnessKs, r.expectedSteepnessUOverK),
  };
}

/** Syncs erosion preset buttons, years counter, and Erode button label. */
export function syncErosionControls(doc, erosionState, running) {
  const active = Boolean(erosionState.preset);
  const isStorm = erosionState.preset === "storm";

  for (const b of doc.querySelectorAll("[data-erosion-world]")) {
    b.setAttribute("aria-pressed", String(b.dataset.erosionWorld === erosionState.preset));
  }
  if (active) {
    for (const b of doc.querySelectorAll("[data-world]")) {
      b.setAttribute("aria-pressed", "false");
    }
  }

  const counter = doc.getElementById("r-years");
  if (counter && !active) {
    counter.textContent = "–";
  }

  const ks = doc.getElementById("r-ks");
  if (ks && !active) {
    ks.textContent = "–";
  }

  const erodeBtn = doc.getElementById("erode-toggle");
  if (erodeBtn) {
    erodeBtn.setAttribute("aria-pressed", String(Boolean(running)));
    erodeBtn.textContent = running
      ? "Pause erosion"
      : (isStorm ? "Run storm" : "Erode");
  }

  const stepBtn = doc.getElementById("erode-step");
  if (stepBtn) {
    stepBtn.textContent = isStorm ? "+20 s storm" : "+100 kyr";
  }

  const jumpBtn = doc.getElementById("erode-jump");
  if (jumpBtn) {
    jumpBtn.textContent = isStorm ? "+120 s storm" : "+1 Myr";
  }
}

/** Wires erosion preset buttons, Erode play/pause, step and jump actions. */
export function bindErosionControls(doc, { onSelectPreset, onToggleErode, onStep, onJump }) {
  for (const b of doc.querySelectorAll("[data-erosion-world]")) {
    b.addEventListener("click", () => onSelectPreset(b.dataset.erosionWorld));
  }
  const erodeBtn = doc.getElementById("erode-toggle");
  if (erodeBtn) erodeBtn.addEventListener("click", () => onToggleErode());
  const stepBtn = doc.getElementById("erode-step");
  if (stepBtn) stepBtn.addEventListener("click", () => onStep());
  const jumpBtn = doc.getElementById("erode-jump");
  if (jumpBtn) jumpBtn.addEventListener("click", () => onJump());
}
