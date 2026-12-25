// scene-view.js — 3D paddock HUD badge, Froude crossing indicator, and speed slider ticks.
// (The legacy 2D side-view stick silhouette painter has been retired in favour of the
// photorealistic WebGL2 GPU-skinned 3D paddock rendered by simbiguity-locomotion-wasm.)

import { GAIT_COLOURS } from "./canvas-utils.js";
import { formatGaitLabel, gaitMechanismLabel } from "./readouts.js";
import { SPEED_BOUNDS, SPEED_TICKS } from "./state.js";

/**
 * Formats the 3D viewport HUD status line including gait name, Froude number,
 * and whether the animal has crossed the Fr = 0.5 walk→trot/run transition.
 */
export function formatPaddockHud(snapshot) {
  const gait = snapshot?.gait ?? "walk";
  const fr = Number.isFinite(snapshot?.froude) ? snapshot.froude : 0;
  const crossed = fr >= 0.5;
  return {
    badgeText: `${formatGaitLabel(gait).toUpperCase()} · Fr = ${fr.toFixed(2)}`,
    badgeColor: GAIT_COLOURS[gait] || "#1d4ed8",
    froudeStatus: crossed ? "Fr ≥ 0.50 (bouncing spring-mass)" : "Fr < 0.50 (vaulting pendulum)",
    mechanism: gaitMechanismLabel(gait),
    crossedHalf: crossed,
  };
}

/**
 * Returns percentage positions along `[0, maxSpeed]` for the species' Froude
 * threshold tick marks on the speed slider.
 */
export function computeSpeedTickPositions(species) {
  const bounds = SPEED_BOUNDS[species] ?? SPEED_BOUNDS.horse;
  const maxSpeed = bounds[1] || 15.0;
  const ticks = SPEED_TICKS[species] ?? SPEED_TICKS.horse;
  return ticks.map((t) => ({
    speed: t.speed,
    label: t.label,
    percent: Math.max(0, Math.min(100, (t.speed / maxSpeed) * 100)),
  }));
}

/**
 * Updates the overlay HUD elements on a 3D paddock panel (`horse`, `human`, or `dog`).
 */
export function syncPaddockHud(prefix, snapshot, doc = document) {
  const hud = formatPaddockHud(snapshot);
  const badge = doc.getElementById(`${prefix}-hud-badge`);
  if (badge) {
    badge.textContent = hud.badgeText;
    badge.style.background = hud.badgeColor;
  }
  const froudeNote = doc.getElementById(`${prefix}-hud-froude`);
  if (froudeNote) {
    froudeNote.textContent = hud.froudeStatus;
    froudeNote.dataset.crossed = String(hud.crossedHalf);
  }
}
