// Formatting helpers for the 3D Earthquakes demo readouts and sliders.

export function fmtNum(value, digits = 2) {
  if (!Number.isFinite(value)) return "–";
  return value.toFixed(digits);
}

export function fmtSec(value) {
  if (!Number.isFinite(value) || value <= 0) return "–";
  return `${value.toFixed(2)} s`;
}

export function fmtPgv(metersPerSec) {
  if (!Number.isFinite(metersPerSec) || metersPerSec < 0) return "–";
  const cmPerSec = metersPerSec * 100;
  if (cmPerSec >= 10) return `${cmPerSec.toFixed(1)} cm/s`;
  if (cmPerSec >= 1) return `${cmPerSec.toFixed(2)} cm/s`;
  return `${cmPerSec.toFixed(3)} cm/s`;
}

export function fmtDriftPct(ratio) {
  if (!Number.isFinite(ratio) || ratio < 0) return "–";
  return `${(ratio * 100).toFixed(3)}%`;
}

export function fmtMoment(momentNm) {
  if (!Number.isFinite(momentNm) || momentNm <= 0) return "–";
  const exp = Math.floor(Math.log10(momentNm));
  const mant = momentNm / Math.pow(10, exp);
  return `${mant.toFixed(2)}×10^${exp} N·m`;
}

export function fmtCoords(x, y) {
  if (!Number.isFinite(x) || !Number.isFinite(y)) return "–";
  return `(${x.toFixed(1)}, ${y.toFixed(1)}) km`;
}

export function fmtYears(years) {
  if (!Number.isFinite(years)) return "–";
  if (years >= 1000) return `${(years / 1000).toFixed(2)} kyr`;
  return `${Math.round(years)} yr`;
}

/** Formats slider value labels and scene-dependent step button caption. */
export function formatSliderValues(state) {
  const stepLabel =
    state.scene === "ofc"
      ? "+1,000 quakes"
      : state.scene === "block"
        ? "+60 steps"
        : "+2 s";
  return {
    speedLabel: `${Number(state.speed ?? 0.28).toFixed(2)} m/s`,
    alphaLabel: Number(state.alpha ?? 0.22).toFixed(2),
    magLabel: `Mw ${Number(state.magnitude ?? 6.0).toFixed(1)}`,
    slowLabel: `${Number(state.timeScale ?? 0.4).toFixed(2)}×`,
    gainLabel: `×${Math.round(Number(state.visualGain ?? 12))}`,
    stepLabel,
    playLabel: state.play ? "Pause" : "Play",
  };
}

/** Produces formatted readout text values and dynamic labels for the active snapshot. */
export function readoutTextFor(snap) {
  if (!snap || !snap.readouts) return { values: {}, labels: {} };
  const r = snap.readouts;
  const values = { steps: String(r.steps ?? 0) };
  const labels = {};

  if (r.sceneCode === 0) {
    if ((r.blockCount ?? 1) <= 1) {
      labels["block-theory"] = "Theory 2(Fs−Fd)/(k·v)";
      labels["block-measured"] = "Measured stick interval";
      labels["block-ratio"] = "Simulated ÷ theory";
      values["block-phase"] = r.slipping ? "Slipping" : "Stuck (loading)";
      values["block-force"] = `${fmtNum(r.springForce, 2)} / ${fmtNum(r.staticFriction, 1)} N`;
      values["block-slips"] = String(r.slipCount ?? 0);
      values["block-theory"] = fmtSec(r.theoryStickPeriod);
      values["block-measured"] = fmtSec(r.measuredStickPeriod);
      values["block-ratio"] =
        r.periodRatio > 0 ? `${r.periodRatio.toFixed(6)}×` : "waiting for 2nd slip";
    } else {
      labels["block-theory"] = "Last cascade magnitude";
      labels["block-measured"] = "Blocks ruptured";
      labels["block-ratio"] = "Total cascade slip";
      values["block-phase"] =
        r.slippingBlocks > 0 ? `${r.slippingBlocks} / ${r.blockCount} slipping` : "All stuck";
      values["block-force"] = `${fmtNum(r.maxForce, 2)} / ${fmtNum(r.staticFriction, 1)} N`;
      values["block-slips"] = `${r.eventCount ?? 0} cascades`;
      values["block-theory"] = `Mw ${fmtNum(r.lastMagnitude, 2)}`;
      values["block-measured"] = `${r.lastRuptureBlocks ?? 0} blocks`;
      values["block-ratio"] = `${fmtNum(r.lastTotalSlip, 2)} m`;
    }
  } else if (r.sceneCode === 1) {
    values["ofc-years"] = fmtYears(r.years);
    values["ofc-events"] = (r.catalogSize ?? 0).toLocaleString();
    values["ofc-b"] = r.akiB > 0 ? `${r.akiB.toFixed(2)} ± ${r.akiBError.toFixed(2)}` : "–";
    values["ofc-r2"] = r.fitR2 > 0 ? r.fitR2.toFixed(3) : "–";
    values["ofc-maxm"] = r.maxMagnitude > 0 ? `Mw ${r.maxMagnitude.toFixed(2)}` : "–";
  } else if (r.sceneCode === 2) {
    values["tri-true"] = fmtCoords(r.trueX, r.trueY);
    values["tri-est"] = fmtCoords(r.estX, r.estY);
    values["tri-rms"] = Number.isFinite(r.rmsKm) ? `${r.rmsKm.toFixed(3)} km` : "–";
    const s = snap.stations || [];
    if (s.length >= 30) {
      values["tri-spa"] = `${s[5].toFixed(2)} s (${s[2].toFixed(1)} km)`;
      values["tri-spb"] = `${s[15].toFixed(2)} s (${s[12].toFixed(1)} km)`;
      values["tri-spc"] = `${s[25].toFixed(2)} s (${s[22].toFixed(1)} km)`;
    }
  } else if (r.sceneCode === 3) {
    values["wave-mag"] = `Mw ${fmtNum(r.magnitude, 1)}`;
    values["wave-moment"] = fmtMoment(r.momentNm);
    const s = snap.stations || [];
    if (s.length >= 40) {
      values["wave-10"] = `${fmtPgv(s[6])} (S−P ${s[5].toFixed(1)} s)`;
      values["wave-40"] = `${fmtPgv(s[16])} (S−P ${s[15].toFixed(1)} s)`;
      values["wave-100"] = `${fmtPgv(s[26])} (S−P ${s[25].toFixed(1)} s)`;
      values["wave-200"] = `${fmtPgv(s[36])} (S−P ${s[35].toFixed(1)} s)`;
    }
  } else if (r.sceneCode === 4) {
    const sPeriod = r.sFreqHz > 0 ? 1 / r.sFreqHz : 0.625;
    values["town-time"] = `${fmtNum(r.timeS, 2)} s (Mw ${fmtNum(r.magnitude, 1)})`;
    values["town-speriod"] = `${sPeriod.toFixed(3)} s (${fmtNum(r.sFreqHz || 1.6, 1)} Hz)`;
    values["town-b2"] = `T = 0.20 s · peak ${fmtDriftPct(r.peakDrift2)}`;
    values["town-b6"] = `T = 0.60 s · peak ${fmtDriftPct(r.peakDrift6)}`;
    values["town-b20"] = `T = 2.00 s · peak ${fmtDriftPct(r.peakDrift20)}`;
    const ratio6 =
      Math.max(r.peakDrift2 || 0, r.peakDrift20 || 0) > 1e-9
        ? (r.peakDrift6 || 0) / Math.max(r.peakDrift2 || 0, r.peakDrift20 || 0)
        : 0;
    values["town-ratio"] = ratio6 > 0 ? `${ratio6.toFixed(2)}× mid-rise amplification` : "awaiting S-wave";
  }

  return { values, labels };
}
