// readouts.js — Pure formatting helpers for locomotion readouts and summaries.

export const GRAVITY = 9.80665;

export function formatGaitLabel(gait) {
  switch (gait) {
    case "walk":
      return "Walk";
    case "run":
      return "Run";
    case "trot":
      return "Trot";
    case "pace":
      return "Pace";
    case "canter":
      return "Canter";
    case "gallop":
      return "Gallop";
    default:
      return String(gait ?? "Walk");
  }
}

export function gaitMechanismLabel(gait) {
  return gait === "walk" ? "Inverted pendulum (vault)" : "SLIP spring-mass (bounce)";
}

export function maxWalkSpeed(legLength) {
  return Math.sqrt(GRAVITY * legLength);
}

export function formatNumber(value, digits = 2) {
  if (!Number.isFinite(value)) return "—";
  return value.toFixed(digits);
}

export function describePanelState(panel, snapshot) {
  if (panel === "diagrams") {
    return "Four quadruped gaits side by side (horse, L = 1.35 m): compare the lateral-sequence walk (β > 0.5), diagonal-pair trot (FL+HR, FR+HL), lateral-pair pace (FL+HL, FR+HR), and asymmetric 4-beat transverse gallop with aerial suspension.";
  }
  if (!snapshot) return "";
  const g = formatGaitLabel(snapshot.gait);
  const fr = formatNumber(snapshot.froude, 2);
  const duty = `${Math.round(snapshot.dutyFactor * 100)}%`;
  const vmax = formatNumber(maxWalkSpeed(snapshot.legLength), 2);
  if (panel === "human") {
    const side =
      snapshot.gait === "walk"
        ? `vaulting over a stiff stance leg (Fr = ${fr} < 0.50, duty factor ${duty} > 50%)`
        : `bouncing on a spring-mass leg with aerial flight phases (Fr = ${fr} >= 0.50, duty factor ${duty} < 50%)`;
    return `Human biped (L = 0.90 m, pendulum limit √gL = ${vmax} m/s): ${g} at ${formatNumber(snapshot.speed, 2)} m/s — ${side}.`;
  }
  if (panel === "dog") {
    const terr = snapshot.terrainKind === 1 ? "bumpy hills" : "flat ground";
    return `Dog quadruped (L = 0.45 m) on ${terr}: ${g} at ${formatNumber(snapshot.speed, 2)} m/s (Fr = ${fr}, duty ${duty}) — two-link IK plants each paw onto ground_at(x, z) and pitches the torso over slopes.`;
  }
  return `Horse quadruped (L = 1.35 m, pendulum limit √gL = ${vmax} m/s): ${g} at ${formatNumber(snapshot.speed, 2)} m/s — Fr = ${fr}, duty factor ${duty}, stride frequency ${formatNumber(snapshot.strideFreqHz, 2)} Hz.`;
}

export function gaitDiagramAnnotation(gait) {
  switch (gait) {
    case "walk":
      return "4-beat lateral sequence (HL → FL → HR → FR), duty > 50%, always 2–3 hooves down";
    case "trot":
      return "2-beat diagonal pairs (FL+HR & FR+HL, Δφ = 0.50), duty < 50%, brief suspension";
    case "pace":
      return "2-beat lateral pairs (FL+HL & FR+HR, Δφ = 0.50), duty < 50%, same-side swing";
    case "gallop":
      return "4-beat asymmetric transverse sequence (HL → HR → FL → FR) + gathered flight";
    default:
      return "";
  }
}

export function formatSwimMode(mode) {
  switch (mode) {
    case "anguilliform":
      return "Anguilliform (whole-body wave)";
    case "thunniform":
      return "Thunniform (stiff body + lunate tail)";
    case "carangiform":
    default:
      return "Carangiform (posterior wave)";
  }
}

export function formatFlightRegime(regime) {
  switch (regime) {
    case "takeoff":
      return "Takeoff";
    case "hover":
      return "Hover";
    case "stall":
      return "Stall (V < V_min)";
    case "cruise":
    default:
      return "Cruise";
  }
}

export function describeSwimState(primary, secondary, { primaryLabel = "Trout", secondaryLabel = "Eel" } = {}) {
  if (!primary) return "";
  const p = `${primaryLabel} (${primary.mode}) cruises at ${formatNumber(primary.speed, 2)} m/s with St = ${formatNumber(primary.strouhal, 3)}`;
  if (!secondary) return `${p} — Lighthill elongated-body thrust balancing active swimming drag.`;
  return `${p}; ${secondaryLabel} (${secondary.mode}) swims at ${formatNumber(secondary.speed, 2)} m/s with St = ${formatNumber(secondary.strouhal, 3)} — both inside the 0.20–0.40 Strouhal cruising band.`;
}

export function describeFlyState(snapshot, species = "pigeon") {
  if (!snapshot) return "";
  const name = species === "hummingbird" ? "Ruby-throated hummingbird" : species === "gull" ? "Herring gull" : "Rock pigeon";
  if (species === "hummingbird") {
    return `${name} (m = ${(snapshot.massKg * 1000).toFixed(1)} g, b = ${(snapshot.wingspanM * 100).toFixed(1)} cm): hovering at V = ${formatNumber(snapshot.airspeed, 2)} m/s with symmetrical figure-8 flapping at ${formatNumber(snapshot.activeHz, 1)} Hz.`;
  }
  const status = snapshot.stalled
    ? `STALLED below V_min = ${formatNumber(snapshot.minSpeed, 2)} m/s (lift ${formatNumber(snapshot.liftN, 2)} N < weight ${formatNumber(snapshot.massKg * GRAVITY, 2)} N)`
    : `${formatFlightRegime(snapshot.regime)} at ${formatNumber(snapshot.airspeed, 2)} m/s (V_min = ${formatNumber(snapshot.minSpeed, 2)} m/s, Pennycuick f = ${formatNumber(snapshot.pennycuickHz, 2)} Hz)`;
  return `${name} (W/S = ${formatNumber(snapshot.wingLoading, 1)} N/m²): ${status}.`;
}

export function swimLabelsForState(state) {
  if (state?.preset === "trout-sprint") {
    return {
      primaryLabel: "Trout (Cruise)",
      secondaryLabel: "Trout (Sprint)",
      primaryKey: "trout",
      secondaryKey: "sprint",
    };
  }
  const cap = (s) => (s ? s[0].toUpperCase() + s.slice(1) : "Trout");
  const p = state?.primary ?? "trout";
  const s = state?.secondary ?? "eel";
  return {
    primaryLabel: cap(p),
    secondaryLabel: cap(s),
    primaryKey: p,
    secondaryKey: s,
  };
}
