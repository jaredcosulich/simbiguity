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
