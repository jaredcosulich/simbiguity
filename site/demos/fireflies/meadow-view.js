// Pure HUD / telemetry adapters for the 3D WebGL2 Fireflies meadow.
// The legacy Canvas2D painter has been retired in favour of simbiguity-fireflies-wasm
// + WebGL2Executor (HDR bloom, GrassLayer meadow, moonlight, and mesopic night vision).

/** Normalises the JSON readout payload from `FirefliesScene.readouts()` into chart + HUD shapes. */
export function normalizeBridgeSnapshot(raw) {
  const history = Array.isArray(raw.history)
    ? raw.history.map(([t, r, flashFraction, meanFreqHz]) => ({
        t,
        r,
        flashFraction,
        meanFreqHz,
      }))
    : [];
  const snap = {
    time: raw.time ?? 0,
    r: raw.r ?? 0,
    psi: raw.psi ?? 0,
    meanFreqHz: raw.meanFreqHz ?? 1,
    lit: raw.lit ?? 0,
    count: raw.count ?? 0,
    firelights: raw.firelights ?? 0,
    ev100: raw.ev100 ?? -2.3,
    history,
  };
  const nightSky = {
    illuminatedFraction: raw.moonIllum ?? 0,
    moonAltDeg: raw.moonAltDeg ?? 0,
    horizontalLux: raw.moonLux ?? 0.001,
    colorTempK: raw.colorTempK ?? 4100,
    ev100: raw.ev100 ?? -2.3,
  };
  return { snap, nightSky };
}

/** Returns a concise camera interaction hint for the active camera mode. */
export function formatCameraHint(eyeLevel) {
  return eyeLevel
    ? "Eye level (1.6 m in the grass) — drag to look around, scroll to step, click the meadow to place an amber torch, or press Space."
    : "Hillside orbit — drag to orbit, scroll to zoom, click the meadow to place an amber torch, or press Space.";
}

/** Formats a human-readable moon-phase summary badge from `nightSky`. */
export function moonPhaseLabel(nightSky) {
  if (!nightSky) return "Smoky Mountains · Moonlight";
  const pct = Math.round((nightSky.illuminatedFraction ?? 0) * 100);
  const lux = (nightSky.horizontalLux ?? 0.001).toFixed(3);
  const phase = pct >= 85 ? "Full moon" : pct >= 35 ? "Quarter moon" : "New moon";
  return `${phase} (${pct}%) · ${lux} lx`;
}

