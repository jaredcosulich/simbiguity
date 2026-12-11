// Pure readout calculations and DOM formatters for the Hemodynamics demo.
// Zero DOM dependencies in the summary/formatter helpers so they can be unit-tested in Node.

/** Whole-blood density in g/mL used to translate Mosso's ΔV into grams. */
export const BLOOD_DENSITY_G_PER_ML = 1.06;

/**
 * Extracts peak flow, peak venous volume, minimum deoxyhaemoglobin,
 * peak BOLD %, and Mosso's regional blood volume/mass increase.
 */
export function summarizeBalloon(balloon, balloonBoldPct) {
  let peakFlow = 1.0;
  let peakVol = 1.0;
  let minDeoxy = 1.0;
  let peakDeltaMl = 0.0;
  let peakBoldPct = 0.0;
  const n = balloon?.flow?.length ?? 0;
  for (let i = 0; i < n; i++) {
    if (balloon.flow[i] > peakFlow) peakFlow = balloon.flow[i];
    if (balloon.volume[i] > peakVol) peakVol = balloon.volume[i];
    if (balloon.deoxyHb[i] < minDeoxy) minDeoxy = balloon.deoxyHb[i];
    if (balloon.deltaVolMl[i] > peakDeltaMl) peakDeltaMl = balloon.deltaVolMl[i];
    if ((balloonBoldPct?.[i] ?? 0) > peakBoldPct) peakBoldPct = balloonBoldPct[i];
  }
  return {
    peakFlow,
    peakVol,
    minDeoxy,
    peakDeltaMl,
    peakBoldPct,
    bloodMassG: peakDeltaMl * BLOOD_DENSITY_G_PER_ML,
  };
}

/** Formats the timeline panel's peak-lag, undershoot-lag and BOLD readouts. */
export function formatTimelineReadouts(peakInfo, onsetRef, peakBoldPct) {
  const hasPeak = Boolean(peakInfo && peakInfo.peakVal > 1e-4);
  const hasTrough = Boolean(peakInfo && peakInfo.troughVal < -1e-4);
  return {
    peakLag: hasPeak ? `${(peakInfo.peakTime - onsetRef).toFixed(1)} s` : "—",
    troughLag: hasTrough ? `${(peakInfo.troughTime - onsetRef).toFixed(1)} s` : "—",
    bold: `+${Number(peakBoldPct || 0).toFixed(2)}%`,
  };
}

/** Formats the Balloon–Windkessel and Mosso's balance readouts. */
export function formatBalloonReadouts(summary) {
  return {
    flow: `${summary.peakFlow.toFixed(2)}×`,
    volume: `${summary.peakVol.toFixed(3)}×`,
    deoxy: `${summary.minDeoxy.toFixed(3)}×`,
    mosso: `+${summary.peakDeltaMl.toFixed(2)} mL (+${summary.bloodMassG.toFixed(2)} g)`,
  };
}

/** Formats the arterial Windkessel systolic/diastolic, pulse pressure, MAP and τ readouts. */
export function formatPulseReadouts(pulseMetrics, refMetrics) {
  return {
    bp: `${pulseMetrics.systolic.toFixed(0)} / ${pulseMetrics.diastolic.toFixed(0)} mmHg`,
    pp: `${pulseMetrics.pulsePressure.toFixed(0)} mmHg (ref ${refMetrics.pulsePressure.toFixed(0)})`,
    map: `${pulseMetrics.mean.toFixed(0)} mmHg`,
    tau: `${pulseMetrics.tau.toFixed(2)} s`,
  };
}

/** Writes all formatted readout strings into their corresponding DOM elements. */
export function writeReadouts(doc, { timeline, balloon, pulse }) {
  const set = (id, value) => {
    const el = doc.getElementById(id);
    if (el) el.textContent = value;
  };
  set("readout-peak-lag", timeline.peakLag);
  set("readout-trough-lag", timeline.troughLag);
  set("readout-bold", timeline.bold);
  set("readout-flow", balloon.flow);
  set("readout-volume", balloon.volume);
  set("readout-deoxy", balloon.deoxy);
  set("readout-mosso", balloon.mosso);
  set("readout-bp", pulse.bp);
  set("readout-pp", pulse.pp);
  set("readout-map", pulse.map);
  set("readout-tau", pulse.tau);
}
