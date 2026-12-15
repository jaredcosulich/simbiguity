// Pure readout formatting and DOM rendering for the Fireflies telemetry cards.

/** Formats all telemetry readout strings from a fireflies snapshot, state, and night-sky object. */
export function formatReadouts(snap, state, nightSky) {
  const hasArray = Array.isArray(snap.fireflies);
  const lit = hasArray ? snap.fireflies.filter((f) => f.flash > 0.25).length : (snap.lit ?? 0);
  const total = hasArray ? snap.fireflies.length : (snap.count ?? 0);
  const regime = snap.r >= 0.9 ? "(unison)" : snap.r >= 0.45 ? "(partial)" : "(waves / drift)";
  const result = {
    order: `${snap.r.toFixed(3)} ${regime}`,
    time: `${snap.time.toFixed(1)} s`,
    freq: `${snap.meanFreqHz.toFixed(3)} Hz`,
    torch: state.torch
      ? `${(1 / state.torchPeriod).toFixed(3)} Hz (${state.torchPeriod.toFixed(2)} s)`
      : "Manual / Off",
    lit: `${lit} / ${total}`,
    vis: state.radius >= 88 ? "All-to-all (∞)" : `${Math.round(state.radius)} m radius`,
    moon: null,
    skyBadge: null,
  };
  if (nightSky) {
    const pct = Math.round(nightSky.illuminatedFraction * 100);
    const evPart = Number.isFinite(nightSky.ev100) ? ` · EV ${nightSky.ev100.toFixed(1)}` : "";
    result.moon = `Moon ${pct}% lit · alt ${nightSky.moonAltDeg.toFixed(1)}° · ${nightSky.horizontalLux.toFixed(3)} lx (${Math.round(nightSky.colorTempK)} K)${evPart}`;
    result.skyBadge = `Smoky Mountains · ${nightSky.horizontalLux.toFixed(3)} lx moonlight`;
  }
  return result;
}

/** Writes formatted telemetry strings into the Fireflies page DOM. */
export function renderReadouts(doc, snap, state, nightSky) {
  const text = formatReadouts(snap, state, nightSky);
  const byId = (id) => doc.getElementById(id);
  byId("ro-order").textContent = text.order;
  byId("ro-time").textContent = text.time;
  byId("ro-freq").textContent = text.freq;
  byId("ro-torch").textContent = text.torch;
  byId("ro-lit").textContent = text.lit;
  byId("ro-vis").textContent = text.vis;
  if (text.moon !== null) {
    byId("ro-moon").textContent = text.moon;
    byId("sky-badge").textContent = text.skyBadge;
  }
}
