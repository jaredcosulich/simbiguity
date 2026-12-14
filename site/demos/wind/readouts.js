// readouts.js — pure formatter and DOM writer for simbiguity-wind-wasm telemetry.

import { formatWindDir } from "./controls.js";

/** Formats raw readout telemetry from `WindScene.readouts()` into element id -> text pairs. */
export function formatReadouts(r) {
  const sign = r.speed_up_pct >= 0 ? "+" : "";
  const divStr = Number.isFinite(r.max_divergence)
    ? `${r.max_divergence.toExponential(1)} s⁻¹`
    : "0.0e+0 s⁻¹";
  const z0Str = r.roughness_m < 0.01
    ? `${r.roughness_m.toFixed(4)} m`
    : `${r.roughness_m.toFixed(2)} m`;
  return {
    "r-time": `${r.elapsed_s.toFixed(1)} s`,
    "r-mean": `${r.mean_speed_m_s.toFixed(1)} m/s`,
    "r-dir": formatWindDir(r.from_deg),
    "r-z0": z0Str,
    "r-ustar": `${r.u_star_m_s.toFixed(2)} m/s`,
    "r-upwind": `${r.upwind_10m_m_s.toFixed(1)} m/s`,
    "r-center": `${r.center_10m_m_s.toFixed(1)} m/s`,
    "r-inst": `${r.center_inst_m_s.toFixed(1)} m/s`,
    "r-downwind": `${r.downwind_10m_m_s.toFixed(1)} m/s`,
    "r-speedup": `${sign}${r.speed_up_pct.toFixed(1)} %`,
    "r-lee": `${Math.round(r.lee_ratio * 100)} % of upwind`,
    "r-sigma": `${r.sigma_u_over_ustar.toFixed(2)} u*`,
    "r-gust": `${Math.round(r.gust_envelope * 100)} %`,
    "r-grass": `${r.grass_bend_pct.toFixed(0)} % lean`,
    "r-div": divStr,
  };
}

/** Writes formatted wind telemetry into the readout panel elements. */
export function writeReadouts(doc, r) {
  for (const [id, text] of Object.entries(formatReadouts(r))) {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  }
}
