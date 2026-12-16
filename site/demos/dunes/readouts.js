// readouts.js — writes live Rust-computed aeolian metrics into the sidebar table.

import { formatWindDir } from "./controls.js";

/** Formats elapsed hours cleanly as hours or days + hours. */
export function formatElapsedHours(hours) {
  const h = Math.max(0, Number(hours) || 0);
  if (h < 48) return `${h.toFixed(1)} h`;
  const days = Math.floor(h / 24);
  const rem = h - days * 24;
  return `${days} d ${rem.toFixed(0)} h`;
}

/** Updates all physics readout cells from the Rust JSON payload. */
export function writeReadouts(doc, r) {
  if (!r) return;
  const set = (id, text) => {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  };

  set("r-time", formatElapsedHours(r.elapsed_hours));
  set("r-material", r.material_label || r.material);
  set("r-ustar", `${r.u_star.toFixed(3)} m/s`);
  set("r-ut", `${r.u_star_t.toFixed(3)} m/s`);
  set("r-wind10", `${r.wind_10m.toFixed(1)} m/s`);
  set("r-dir", formatWindDir(r.from_deg));
  set("r-regime", r.saltating ? "Saltating (active)" : "Below threshold (static)");

  set("r-flux", `${r.flux_kg_m_s.toFixed(5)} kg/(m·s)`);
  set("r-vflux", `${(r.vol_flux_m2_s * 3600).toFixed(4)} m²/h`);
  set("r-hop", r.saltating ? `${r.hop_m.toFixed(1)} m` : "0.0 m");

  set("r-maxh", `${r.max_height_m.toFixed(2)} m`);
  set("r-slope", `${r.max_slope_deg.toFixed(1)}° (≤ ${r.repose_deg.toFixed(0)}°)`);
  set("r-shadow", `${r.shadowed_pct.toFixed(1)}%`);
  set("r-vol", `${r.total_volume_m3.toFixed(0)} m³ (${r.volume_drift_pct >= 0 ? "+" : ""}${r.volume_drift_pct.toFixed(4)}%)`);
}
