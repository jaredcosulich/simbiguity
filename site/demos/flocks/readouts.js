// readouts.js — formats live collective motion readouts and writes them to
// the sidebar panel. Pure formatters are unit-tested in Node.

/**
 * Formats numeric readouts from `FlockScene.readouts()` into display strings
 * and order-parameter bar percentage. Pure.
 * @param {Record<string, any>} r
 * @param {string} scene
 */
export function readoutText(r, scene) {
  const phiClamped = Math.max(0, Math.min(1, Number(r.order_phi) || 0));
  const predStatus = r.predator_active
    ? (r.predator_mode === "steered" ? "steered" : "pursuing")
    : "off";
  return {
    species: String(r.species),
    count: Number(r.count).toLocaleString("en-US"),
    phi: phiClamped.toFixed(3),
    phiPercent: `${Math.round(phiClamped * 100)}%`,
    k: scene === "vicsek" ? "metric (r = 1)" : String(r.topological_k),
    speed: scene === "vicsek"
      ? `${Number(r.mean_speed).toFixed(2)} /step`
      : `${Number(r.mean_speed).toFixed(1)} m/s`,
    wind: `${Number(r.wind_ms).toFixed(1)} m/s`,
    pred: predStatus,
    agit: `${Math.round(Number(r.agitation) * 100)} %`,
    noise: `${Number(r.noise).toFixed(2)} rad`,
    heading: `${Number(r.heading_deg).toFixed(1)}°`,
  };
}

/**
 * Which scene-specific readout rows should be visible for `scene`. Pure.
 * @param {string} scene
 */
export function readoutVisibility(scene) {
  const hasPredator = scene === "murmuration" || scene === "sardines";
  return {
    "row-wind": scene === "murmuration",
    "row-pred": hasPredator,
    "row-agit": hasPredator,
    "row-noise": scene === "vicsek",
    "row-heading": scene === "single",
  };
}

/** Writes formatted readout values, phi bar width and row visibility into `doc`. */
export function writeReadouts(doc, r, scene) {
  const t = readoutText(r, scene);
  doc.getElementById("r-species").textContent = t.species;
  doc.getElementById("r-count").textContent = t.count;
  doc.getElementById("r-phi").textContent = t.phi;
  doc.getElementById("phi-fill").style.width = t.phiPercent;
  doc.getElementById("r-k").textContent = t.k;
  doc.getElementById("r-speed").textContent = t.speed;
  doc.getElementById("r-wind").textContent = t.wind;
  doc.getElementById("r-pred").textContent = t.pred;
  doc.getElementById("r-agit").textContent = t.agit;
  doc.getElementById("r-noise").textContent = t.noise;
  doc.getElementById("r-heading").textContent = t.heading;

  const vis = readoutVisibility(scene);
  for (const [id, shown] of Object.entries(vis)) {
    doc.getElementById(id).hidden = !shown;
  }
}
