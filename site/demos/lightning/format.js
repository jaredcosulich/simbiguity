const STORM_NAMES = {
  1: "Church spire (40.5 m)",
  2: "Church nave",
  3: "West cottage",
  4: "East farmhouse",
  5: "Hilltop oak tree",
};

const ROD_NAMES = {
  1: "Lightning rod",
  2: "House roof",
};

/** Maps a struck structure id + scene name into a human-readable target label. */
export function targetLabelFor(scene, struckId, contacted) {
  if (!contacted) return "Growing…";
  if (scene === "lichtenberg") return "Outer copper ring";
  if (scene === "eta") return "Ground plane";
  if (scene === "storm") return STORM_NAMES[struckId] || "Open village field";
  if (scene === "rod") return ROD_NAMES[struckId] || "Open ground";
  return "Ground";
}

/** Formats decoded WASM readouts into display strings for the readouts panel. */
export function readoutTextFor(scene, r, elapsedMs) {
  const target = targetLabelFor(scene, r.struckStructureId, r.contacted);
  const point =
    scene === "lichtenberg"
      ? `(${(r.strikeX * 100).toFixed(1)} cm, ${(r.strikeY * 100).toFixed(1)} cm)`
      : `(${r.strikeX.toFixed(1)} m, ${r.strikeY.toFixed(1)} m)`;
  const eta = r.eta.toFixed(1);
  const use3d = scene !== "lichtenberg" && Number.isFinite(r.fractalDimension3d);
  const dimVal = use3d ? r.fractalDimension3d : r.fractalDimension;
  const r2Val = use3d && Number.isFinite(r.fractalR23d) ? r.fractalR23d : r.fractalR2;
  const fractal = `${dimVal.toFixed(2)} (R² ${r2Val.toFixed(2)})`;
  const segTotal = use3d && Number.isFinite(r.bolt3dSegments) && r.bolt3dSegments > 0
    ? r.bolt3dSegments
    : r.segmentCount;
  const segments = `${segTotal} (${r.mainChannelSegments} main)`;
  const thunder = `${r.thunderDelayS.toFixed(2)} s`;
  const rumble = `${r.thunderDurationS.toFixed(2)} s`;
  const protectedLabel = r.houseProtected ? "Protected" : "Exposed";
  const capturePct =
    r.totalStrikes > 0 ? Math.round((100 * r.primaryTargetHits) / r.totalStrikes) : 0;
  const capture =
    r.totalStrikes > 0
      ? `${r.primaryTargetHits}/${r.totalStrikes} (${capturePct}%)`
      : "–";
  const ms = elapsedMs !== null && Number.isFinite(elapsedMs) ? `${elapsedMs.toFixed(1)} ms` : "–";

  return {
    target,
    point,
    eta,
    fractal,
    segments,
    thunder,
    rumble,
    protectedLabel,
    houseProtected: r.houseProtected,
    capture,
    ms,
  };
}
