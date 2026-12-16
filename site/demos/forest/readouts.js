// readouts.js — pure readout formatters for the Forest Succession demo.

export const SPECIES_META = Object.freeze([
  { code: 0, slug: "oak", name: "Oak", color: "#587d34", bark: "#4e3b2a", role: "Mid-tolerant" },
  { code: 1, slug: "birch", name: "Birch", color: "#9ac94b", bark: "#e4e0d5", role: "Pioneer" },
  { code: 2, slug: "maple", name: "Maple", color: "#c96a35", bark: "#5c4d44", role: "Shade-tolerant" },
  { code: 3, slug: "pine", name: "Pine", color: "#2c6b57", bark: "#6e422c", role: "Pioneer" },
  { code: 4, slug: "apple", name: "Apple", color: "#7aa84d", bark: "#5c4536", role: "Understory" },
  { code: 5, slug: "hedge", name: "Hedge", color: "#5c8c42", bark: "#4f3e32", role: "Understory" },
  { code: 6, slug: "beech", name: "Beech", color: "#215a36", bark: "#868580", role: "Climax" },
]);

/** Succession stack order from bottom (climax) to top (pioneers) for clear visual storytelling. */
export const STACK_ORDER = Object.freeze([
  { key: "beech", histIdx: 5, name: "Beech (climax)", color: "#215a36" },
  { key: "maple", histIdx: 4, name: "Maple (tolerant)", color: "#c96a35" },
  { key: "oak", histIdx: 3, name: "Oak (mid)", color: "#688c38" },
  { key: "pine", histIdx: 2, name: "Pine (pioneer)", color: "#2e7362" },
  { key: "birch", histIdx: 1, name: "Birch (pioneer)", color: "#a4cf4c" },
]);

/** Formats raw WASM readout JSON into display strings for the sidebar table. */
export function formatStandReadouts(r) {
  if (!r) return null;
  const pct = (v) => `${Math.round((Number(v) || 0) * 100)}%`;
  const fixed = (v, d = 1) => (Number.isFinite(Number(v)) ? Number(v).toFixed(d) : "–");
  const yoda = Number(r.yodaSlope);
  const yodaText = Number.isFinite(yoda) && Math.abs(yoda) > 0.05 ? `${yoda.toFixed(2)} (theory −1.50)` : "canopy closing…";
  const fellText =
    r.lastFelledId > 0
      ? `${r.lastFelledSpecies} #${r.lastFelledId} (${fixed(r.lastFelledHeightM, 1)} m, ${fixed(r.lastFelledDbhCm, 0)} cm, age ${r.lastFelledAge} yr)`
      : "Click any tree on canvas to fell";

  return {
    year: `Year ${r.year}`,
    stems: `${r.treeCount} (${Math.round(r.densityHa)} / ha)`,
    totalBa: `${fixed(r.totalBa, 1)} m²/ha`,
    pioneerShare: pct(r.pioneerStemShare),
    tolerantShare: pct(r.tolerantBaShare),
    floorLight: `${pct(r.meanFloorLight)} (LAI ${fixed(r.meanLai, 2)})`,
    tallest: `${fixed(r.maxHeightM, 1)} m · ${fixed(r.maxDbhCm, 0)} cm DBH`,
    meanMass: `${fixed(r.meanMassKg, 1)} kg/tree`,
    fallen: `${r.fallenCount} logs`,
    yoda: yodaText,
    lastFelled: fellText,
  };
}

/** Formats the on-demand `Forest::to_plant` individual tree expansion summary. */
export function formatPlantInspection(info) {
  if (!info) return "Click 'Expand tallest → 3D Plant' to expand one forest tree via Forest::to_plant().";
  return `${info.species} #${info.id} (sprouted yr ${info.birthYear}, age ${info.ageYears} yr, DBH ${info.dbhCm} cm, light ${Math.round(info.light * 100)}%) → expanded via Forest::to_plant(): ${info.plantBranches} woody branches, ${info.plantLeaves} golden-angle leaves (${info.plantHeightM} m tall, ${info.plantCrownM} m crown).`;
}

/** Finds the unique ID of the tallest living tree in a stride-10 instance buffer. */
export function findTallestTreeId(instances, stride = 10) {
  if (!instances || instances.length < stride) return 0;
  let bestId = 0;
  let bestH = -1;
  for (let i = 0; i <= instances.length - stride; i += stride) {
    const h = instances[i + 3];
    if (h > bestH) {
      bestH = h;
      bestId = Math.round(instances[i + 9]);
    }
  }
  return bestId;
}

/** Formats the canvas prompt line for the active tool mode or hovered tree. */
export function formatHoverHint(hoverTree, tool = "orbit") {
  if (hoverTree) {
    return `Tree #${hoverTree.id} (${hoverTree.height.toFixed(1)} m, DBH ${hoverTree.dbh.toFixed(0)} cm, light ${Math.round(hoverTree.light * 100)}%) — click to fell and open a sunlit gap.`;
  }
  if (tool === "fell") {
    return "Fell-tree tool active: click anywhere in the 3D stand to fell the nearest canopy tree and open a sunlit gap.";
  }
  if (tool === "storm") {
    return "Drop-storm tool active: click anywhere in the 3D stand to drop a windthrow storm patch and flood the gap with light.";
  }
  return "Drag to orbit, scroll to zoom. Switch to Fell tree or Drop storm to open sunlit gaps, or scrub centuries & seasons below.";
}
