// readouts.js — sidebar metric formatting for the 3D lava flows showcase.

function set(doc, id, text) {
  const el = doc.getElementById(id);
  if (el) el.textContent = text;
}

export function formatViscosity(mu) {
  if (!Number.isFinite(mu) || mu >= 1e9) return "solid (>10⁹ Pa·s)";
  if (mu >= 1e4) return `${(mu / 1e4).toFixed(1)}×10⁴ Pa·s`;
  if (mu >= 1e3) return `${(mu / 1e3).toFixed(2)}×10³ Pa·s`;
  return `${Math.round(mu)} Pa·s`;
}

export function formatTemp(k) {
  if (!Number.isFinite(k) || k <= 0) return "–";
  const c = Math.round(k - 273.15);
  return `${Math.round(k)} K (${c} °C)`;
}

export function formatTime(seconds) {
  if (!Number.isFinite(seconds)) return "0 s";
  if (seconds >= 120) return `${(seconds / 60).toFixed(1)} min`;
  return `${Math.round(seconds)} s`;
}

export function writeReadouts(doc, r) {
  set(doc, "r-time", formatTime(r.elapsed_s));
  set(doc, "r-lava", r.lava_label);
  set(doc, "r-regime", r.regime);
  set(doc, "r-core-temp", formatTemp(r.core_temp_k));
  set(doc, "r-front-temp", formatTemp(r.front_temp_k));
  set(doc, "r-crust", `${r.crust_pct.toFixed(0)}%`);

  set(doc, "r-mu", formatViscosity(r.mu_front_pa_s));
  set(doc, "r-tau", r.tau_front_pa >= 1e4
    ? `${(r.tau_front_pa / 1e3).toFixed(1)} kPa`
    : `${Math.round(r.tau_front_pa)} Pa`);
  set(doc, "r-hc", r.hc_front_m >= 50 ? "frozen" : `${r.hc_front_m.toFixed(2)} m`);

  set(doc, "r-runout", `${r.runout_m.toFixed(0)} m`);
  set(doc, "r-maxh", `${r.max_thickness_m.toFixed(2)} m`);
  set(doc, "r-speed", `${r.max_speed_m_s.toFixed(2)} m/s`);
  set(doc, "r-vol", `${Math.round(r.stored_m3)} m³ (${r.vol_err_pct >= 0 ? "+" : ""}${r.vol_err_pct.toFixed(3)}%)`);

  const cmpBox = doc.getElementById("compare-box");
  if (cmpBox) {
    cmpBox.hidden = !r.is_compare;
    if (r.is_compare) {
      set(doc, "r-cmp-basalt", `${r.runout_m.toFixed(0)} m`);
      set(doc, "r-cmp-andesite", `${r.compare_runout_m.toFixed(0)} m`);
      set(doc, "r-cmp-depth", `${r.compare_max_thickness_m.toFixed(2)} m`);
    }
  }
}
