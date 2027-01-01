// state.js — preset metadata, URL hash parsing, and time-rate helpers for the
// 3D Solar System & Orbital Dynamics demo.

import { INTEGRATORS, PRESETS } from "../../js/engines/orbits.js";

export const LIVE_INTERVAL_MS = 120;

export const PRESET_META = Object.freeze({
  inner: {
    title: "Inner planets & Kepler's 2nd law — equal areas in equal times",
    blurb: "Mercury's eccentric orbit (e = 0.206) is divided into 12 equal-time wedges (~7.33 d each). Near perihelion it races at 59 km/s across a short, wide wedge; near aphelion it slows to 39 km/s across a long, narrow wedge — sweeping the exact same area.",
    caption: "Alternating gold and cyan fans mark Mercury's 12 equal-time wedges; symplectic leapfrog conserves r × v identically.",
    chartTitle: "Kepler's 2nd law — speed & equal-area conservation",
    stepDays: 14,
    defaultRate: 18,
  },
  hohmann: {
    title: "Hohmann transfer to Mars — minimum-energy half-ellipse",
    blurb: "Depart Earth when Mars leads by 44.3°. A Δv₁ = 2.95 km/s prograde burn sends the spacecraft coasting 259 days along a half-ellipse to aphelion at Mars's orbit (1.524 AU), where Δv₂ = 2.65 km/s circularises into Mars's path.",
    caption: "Bright cyan arc traces the live integrated spacecraft trajectory from Earth (1.00 AU) out to Mars (1.52 AU).",
    chartTitle: "Hohmann transfer — Δv budget & transit progress",
    stepDays: 25,
    defaultRate: 45,
  },
  trojans: {
    title: "Jupiter's Trojans — stable L4/L5 vs unstable L1",
    blurb: "Because Jupiter's mass ratio μ = 9.54×10⁻⁴ lies well below Routh's stability threshold (0.03852), asteroid swarms seeded 60° ahead (L4, green) and behind (L5, cyan) stay bound in tadpole orbits while a swarm dropped at collinear L1 (orange) disperses.",
    caption: "Emerald markers show Routh-stable L4/L5 with bound Trojan clouds; orange-red collinear markers L1–L3 shed their test swarm.",
    chartTitle: "CR3BP stability — L4/L5 bound vs L1 escaped",
    stepDays: 180,
    defaultRate: 360,
  },
  resonance: {
    title: "Neptune–Pluto 3:2 mean-motion resonance",
    blurb: "Pluto's tilted (17.1°), eccentric orbit crosses inside Neptune's, yet the two never collide: for every 3 orbits of Neptune, Pluto completes 2, and the resonant argument φ = 3λ♇ − 2λ♆ − ϖ♇ librates around 180° (±80–90°) over 20 000 years.",
    caption: "Violet-rose orbit marks Pluto dipping inside azure Neptune while Saturn's tilted ring and the outer giants revolve.",
    chartTitle: "Resonant angle φ = 3λ♇ − 2λ♆ − ϖ♇ (libration about 180°)",
    stepDays: 3652.5,
    defaultRate: 14610,
  },
  showdown: {
    title: "Integrator showdown — RK4 secular drift vs symplectic bounds",
    blurb: "Three copies of the Solar System run side by side at dt = 2 days: non-symplectic RK4 leaks energy steadily downward/upward, while symplectic Leapfrog and Yoshida4 preserve a shadow Hamiltonian so their energy error only oscillates.",
    caption: "Toggle True scale to see real linear AU spacing with a cyan 'You are here' Earth beacon in the vastness of space.",
    chartTitle: "Relative energy error |ΔE / E₀| (log₁₀ scale)",
    stepDays: 1826.25,
    defaultRate: 730.5,
  },
  kozai: {
    title: "Planet in a binary (Kozai) — inclination–eccentricity oscillation",
    blurb: "A planet at 1 AU around a 1 M☉ star perturbed by a 1 M☉ companion on a circular 20 AU orbit. Above the critical inclination i_crit = 39.23°, the von Zeipel–Lidov–Kozai mechanism trades inclination for eccentricity up to e_max = √(1 − (5/3)·cos² i₀) while conserving √(1−e²)·cos i.",
    caption: "Gold outer ring marks the 20 AU companion orbit in the xy-plane; cyan tube traces the planet's live osculating ellipse as it stretches and tilts.",
    chartTitle: "Kozai–Lidov cycle — eccentricity e(t) & inclination i(t)",
    stepDays: 182625,
    defaultRate: 36525,
  },
});

export function parseHash(hash) {
  const clean = (hash || "").replace(/^#/, "");
  const params = new URLSearchParams(clean);
  const preset = PRESETS[params.get("preset")] !== undefined ? params.get("preset") : "inner";
  const scale = params.get("scale") === "true" ? "true" : "orrery";
  const days = Number(params.get("days") || "0");
  const seed = Number(params.get("seed") || "42");
  const still = params.get("still") === "1" || params.get("play") === "0";
  const rawInt = params.get("integrator");
  const integrator = rawInt && INTEGRATORS[rawInt] !== undefined ? rawInt : null;
  const camStr = params.get("cam");
  let cam = null;
  if (camStr) {
    const parts = camStr.split(",").map(Number);
    if (parts.length === 3 && parts.every(Number.isFinite)) cam = parts;
  }
  const rawInc = params.get("inclination");
  const incNum = rawInc !== null ? Number(rawInc) : NaN;
  const inclination = Number.isFinite(incNum) && incNum >= 0 && incNum <= 180 ? incNum : null;
  return {
    preset,
    scale,
    days: Number.isFinite(days) && days > 0 ? days : 0,
    seed: Number.isFinite(seed) ? seed : 42,
    still,
    integrator,
    cam,
    inclination,
  };
}

export function stepButtonLabel(preset) {
  const meta = PRESET_META[preset] || PRESET_META.inner;
  if (preset === "resonance") return "+10 yr";
  if (preset === "showdown") return "+5 yr";
  if (preset === "kozai") return "+500 yr";
  return `+${meta.stepDays} d`;
}

export function currentRateDaysPerSec(preset, sliderValue) {
  const meta = PRESET_META[preset] || PRESET_META.inner;
  const val = Number.isFinite(Number(sliderValue)) ? Math.max(1, Number(sliderValue)) : 35;
  return meta.defaultRate * (val / 35);
}

export function formatRateLabel(daysPerSec) {
  return daysPerSec >= 730
    ? `${(daysPerSec / 365.25).toFixed(1)} yr/s`
    : `${daysPerSec.toFixed(0)} d/s`;
}
