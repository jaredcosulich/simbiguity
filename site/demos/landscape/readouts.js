// readouts.js — Formats live readouts for the outdoor landscape demo.

export function formatHour(hour) {
  const totalMin = Math.round(hour * 60);
  const h = Math.floor(totalMin / 60) % 24;
  const m = totalMin % 60;
  return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}`;
}

export function readoutText(r) {
  const pct = (v) => `${(v * 100).toFixed(1)}%`;
  return {
    "r-pos": `${r.eye.x.toFixed(0)} m, ${r.eye.z.toFixed(0)} m`,
    "r-alt": `${r.eye.y.toFixed(1)} m (ground ${r.groundY.toFixed(1)} m)`,
    "r-sun": `${formatHour(r.hour)} (${r.sunElevationDeg.toFixed(1)}°)`,
    "r-t4": `R ${pct(r.transmittance4km[0])} · G ${pct(r.transmittance4km[1])} · B ${pct(r.transmittance4km[2])}`,
    "r-t10": pct(r.transmittance10kmG),
    "r-clipmap": `${r.clipmapRings} rings · ${r.clipmapVertices.toLocaleString("en-US")} verts`,
    "r-inst": `${r.lod0Count} near · ${r.lodCoarseCount} mid · ${r.impostorCount} impostors`,
  };
}

export function writeReadouts(doc, map) {
  for (const [id, text] of Object.entries(map)) {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  }
}
