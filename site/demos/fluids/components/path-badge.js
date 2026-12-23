// path-badge.js — Fluids simulation-path badge and `#compare=1` split-pane
// DOM presentation component.

import { exposeSimPath } from "../../../js/gpu-sim.js";

/** Formats the simulation-path badge label shown on the Fluids page. Pure. */
export function formatSmokeBadge({ backend, dims, autoScaled = false }) {
  const d = Array.isArray(dims) && dims.length === 3 ? `${dims[0]}×${dims[1]}×${dims[2]}` : "24×40×24";
  if (backend === "gpu") {
    return autoScaled ? `GPU ${d} (auto-scaled)` : `GPU ${d}`;
  }
  return `CPU ${d}`;
}

/** Updates DOM path badge, `exposeSimPath` dataset, and `#compare=1` split-view visibility. */
export function updateFluidsPathBadge(doc, {
  backend,
  dims,
  autoScaled = false,
  software = false,
  sharedDevice = false,
  fallbackReason = null,
  stepMs = null,
  compare = false,
  is3d = true,
}) {
  const badgeEl = doc?.getElementById?.("sim-badge");
  const dStr = Array.isArray(dims) && dims.length === 3 ? `${dims[0]}×${dims[1]}×${dims[2]}` : "24×40×24";
  const label = formatSmokeBadge({ backend, dims, autoScaled });
  if (badgeEl) {
    badgeEl.hidden = !is3d;
    badgeEl.textContent = label;
    if (badgeEl.dataset) badgeEl.dataset.backend = backend;
  }
  exposeSimPath(doc, {
    backend,
    resolution: dStr,
    software,
    sharedDevice,
    fallbackReason,
    stepMs,
  });

  const gridEl = doc?.getElementById?.("view-grid");
  const primaryLabel = doc?.getElementById?.("compare-primary-label");
  const comparePane = doc?.getElementById?.("compare-pane");
  const showingCompare = Boolean(compare && is3d);
  if (gridEl?.classList) gridEl.classList.toggle("comparing", showingCompare);
  if (primaryLabel) {
    primaryLabel.hidden = !showingCompare;
    primaryLabel.textContent = backend === "gpu" ? label : `GPU 128×213×128 (CPU fallback: ${dStr})`;
  }
  if (comparePane) comparePane.hidden = !showingCompare;
}
