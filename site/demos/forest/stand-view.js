// stand-view.js — pure HUD and picking helpers for the 3D Forest Succession demo.
// The legacy Canvas2D isometric painter has been retired in favour of the
// Rust `ForestScene` + `WebGL2Executor` photoreal 3D viewport.

const TREE_STRIDE = 10;

/** Converts canvas-local CSS pixels `(px, py)` into normalised device coordinates `[-1, 1]²`. */
export function canvasPixelToNdc(width, height, px, py) {
  const w = Math.max(1, Number(width) || 1);
  const h = Math.max(1, Number(height) || 1);
  return {
    ndcX: (2 * px) / w - 1,
    ndcY: 1 - (2 * py) / h,
  };
}

/** Finds the nearest living tree to world point `(wx, wz)` for HUD hover / readout feedback. */
export function pickNearestTree(instances, wx, wz, maxDist = 5.5) {
  if (!instances || instances.length < TREE_STRIDE) return null;
  let best = null;
  let bestScore = Infinity;
  const maxD2 = maxDist * maxDist;
  for (let i = 0; i < instances.length; i += TREE_STRIDE) {
    const x = instances[i];
    const z = instances[i + 1];
    const h = instances[i + 3];
    const cr = instances[i + 4];
    const dx = x - wx;
    const dz = z - wz;
    const d2 = dx * dx + dz * dz;
    const pickR2 = Math.max(maxD2, cr * cr);
    if (d2 <= pickR2) {
      const score = d2 - h * 0.45;
      if (score < bestScore) {
        bestScore = score;
        best = {
          x,
          z,
          dbh: instances[i + 2],
          height: h,
          crownR: cr,
          species: Math.round(instances[i + 6]),
          light: instances[i + 7],
          age: Math.round(instances[i + 8]),
          id: Math.round(instances[i + 9]),
        };
      }
    }
  }
  return best;
}
