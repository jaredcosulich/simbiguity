// Pure formatting helpers for the Ant Foraging & Slime-Mould Networks demo.

/** Formats slider display labels and evaporation max bound for `state`. */
export function formatSliderValues(state) {
  return {
    ratioLabel: `${Number(state.ratio).toFixed(1)}×`,
    evapLabel: Number(state.evap).toFixed(3),
    evapMax: state.scene === "slime-mould" ? "0.20" : "0.06",
    sensorLabel: Number(state.sensor).toFixed(1),
    muLabel: Number(state.mu).toFixed(1),
  };
}

/** Formats decoded WASM readouts into display text, badge classes, and bar width. */
export function readoutTextFor(scene, r) {
  const safe = r || {};
  const out = {
    steps: String(safe.steps ?? 0),
    badges: {},
    barShortWidth: null,
  };

  if (scene === "double-bridge") {
    const pct = Math.round((safe.shortBranchShare ?? 0.5) * 100);
    out.share = `${pct}%`;
    out.badges.share = pct >= 80 ? "badge-ok" : "badge-warn";
    out.barShortWidth = `${pct}%`;
    out.split = `${safe.shortBranchAnts ?? 0} / ${safe.longBranchAnts ?? 0}`;
    out.deneubourg = (safe.deneubourgPShort ?? 0.5).toFixed(2);
    out.delivered = String(safe.foodDelivered ?? 0);
    out.carrying = String(safe.carryingCount ?? 0);
  } else if (scene === "foraging") {
    out.delivered = String(safe.foodDelivered ?? 0);
    out.carrying = String(safe.carryingCount ?? 0);
    out["food-mass"] = (safe.foodTrailMass ?? 0).toFixed(1);
    out["food-pos"] = `(${Math.round(safe.foodX ?? 0)}, ${Math.round(safe.foodZ ?? 0)})`;
  } else if (scene === "slime-mould") {
    out.oats = String(safe.foodCount ?? 0);
    out["slime-agents"] = String(safe.agentCount ?? 0);
    out["slime-mass"] = (safe.totalTrail ?? 0).toFixed(0);
    out["slime-peak"] = (safe.peakTrail ?? 0).toFixed(2);
  } else if (scene === "maze") {
    const ratio = safe.lengthRatio ?? 0;
    const converged = Math.abs(ratio - 1.0) < 0.02;
    out["tube-len"] = `${(safe.activeLength ?? 0).toFixed(1)} m`;
    out.dijkstra = `${(safe.shortestLength ?? 0).toFixed(1)} m`;
    out["maze-ratio"] = ratio > 0 ? ratio.toFixed(3) : "–";
    out.badges["maze-ratio"] = converged ? "badge-ok" : "badge-warn";
    out["tube-edges"] = `${safe.activeEdges ?? 0} / ${safe.totalEdges ?? 0}`;
    out.mu = (safe.mu ?? 1.0).toFixed(1);
  }

  return out;
}
