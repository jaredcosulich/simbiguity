// readouts.js — pure formatter and DOM writer for simbiguity-snow-wasm telemetry.

/** Formats raw readout telemetry from `SnowScene.readouts()` into element id -> text pairs. */
export function formatReadouts(r) {
  const days = Math.floor(r.hours / 24);
  const remH = (r.hours - days * 24).toFixed(1);
  return {
    "r-time": days > 0 ? `Day ${days + 1}, ${remH} h` : `${r.hours.toFixed(1)} h`,
    "r-phase": r.phase,
    "r-temp": `${r.air_temp_c >= 0 ? "+" : ""}${r.air_temp_c.toFixed(1)} °C`,
    "r-precip": r.precip_mm_h > 0.05
      ? `${r.precip_mm_h.toFixed(1)} mm/h (${r.is_snow ? "snow" : "rain"})`
      : "Dry (0.0 mm/h)",
    "r-solar": `${Math.round(r.solar_w_m2)} W/m²`,
    "r-ground": `${r.ground_depth_cm.toFixed(1)} cm`,
    "r-density": `${Math.round(r.ground_density)} kg/m³`,
    "r-swe": `${r.ground_swe_mm.toFixed(1)} mm`,
    "r-albedo": r.ground_albedo.toFixed(2),
    "r-south": `${r.south_roof_cm.toFixed(1)} cm`,
    "r-north": `${r.north_roof_cm.toFixed(1)} cm`,
    "r-steep": `${r.steep_roof_cm.toFixed(1)} cm`,
    "r-fence": `${r.fence_top_cm.toFixed(1)} cm`,
    "r-wall": `${r.wall_cm.toFixed(1)} cm`,
    "r-ice": `${r.ice_cm.toFixed(1)} cm`,
    "r-fdd": `${r.fdd.toFixed(1)} °C·d`,
  };
}

/** Writes formatted physical telemetry into the readout panel elements. */
export function writeReadouts(doc, r) {
  for (const [id, text] of Object.entries(formatReadouts(r))) {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  }
}
