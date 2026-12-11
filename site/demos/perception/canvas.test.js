import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { CORTEX_BOUNDS, canvasToCortex, cortexMetrics, cortexToCanvas } from "./canvas.js";

describe("cortexCoordinateTransforms", () => {
  // Computes positive isotropic scaling and finite offsets for standard canvas sizes.
  it("computes isotropic scale and centered plot offsets", () => {
    const m = cortexMetrics(520, 300);
    assert.ok(m.scale > 0);
    assert.ok(m.ox >= m.pad.l);
    assert.ok(m.oy >= m.pad.t);
    assert.ok(CORTEX_BOUNDS.uMax > CORTEX_BOUNDS.uMin);
  });

  // Round-trips arbitrary cortical coordinates through cortexToCanvas and canvasToCortex.
  it("round-trips cortical coordinates through pixel space", () => {
    const pts = [
      [0, 0],
      [18, -3],
      [36, -27.5],
      [46.06, 15.2],
    ];
    for (const [u, v] of pts) {
      const px = cortexToCanvas(u, v, 560, 300);
      const back = canvasToCortex(px.x, px.y, 560, 300);
      assert.ok(Math.abs(back.u - u) < 1e-10);
      assert.ok(Math.abs(back.v - v) < 1e-10);
    }
  });

  // Maps larger u to the right and larger dorsal v upward on canvas.
  it("preserves anterior rightward and dorsal upward orientation", () => {
    const origin = cortexToCanvas(0, 0, 560, 300);
    const anterior = cortexToCanvas(30, 0, 560, 300);
    const dorsal = cortexToCanvas(0, 15, 560, 300);
    assert.ok(anterior.x > origin.x);
    assert.ok(dorsal.y < origin.y);
  });
});
