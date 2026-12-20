import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { computeAutoProbeGridFromBvh } from "./wgpu-probe-grid.js";

function packBvhRoot(min, max, bvhOff = 80) {
  const buf = new Uint8Array(bvhOff + 32);
  const dv = new DataView(buf.buffer, bvhOff, 32);
  dv.setFloat32(0, min[0], true);
  dv.setFloat32(4, min[1], true);
  dv.setFloat32(8, min[2], true);
  dv.setFloat32(16, max[0], true);
  dv.setFloat32(20, max[1], true);
  dv.setFloat32(24, max[2], true);
  return buf;
}

describe("computeAutoProbeGridFromBvh", () => {
  // Computes the flagship room grid matching Rust Probes::auto_for_bounds with <= 48 probes.
  it("computes flagship room probe grid matching auto bounds formula", () => {
    const bytes = packBvhRoot([-2.4, 0.0, -2.2], [2.4, 3.0, 2.2], 80);
    const grid = computeAutoProbeGridFromBvh(bytes, 80);
    assert.ok(grid);
    const [nx, ny, nz, active] = grid.counts;
    assert.equal(active, 1.0);
    assert.ok(nx >= 2 && ny >= 2 && nz >= 2);
    assert.ok(nx * ny * nz <= 48);
    assert.equal(grid.spacing[3], nx * ny);
    assert.ok(grid.origin[0] > -2.4 && grid.origin[0] < -2.1);
    assert.ok(grid.origin[1] > 0.0 && grid.origin[1] < 0.3);
    assert.ok(grid.origin[3] >= 0.05 && grid.origin[3] <= 0.18);
  });

  // Clamps large outdoor bounds over 80 m and expands thin slabs to at least 0.4 m.
  it("clamps huge extents and expands thin slabs safely", () => {
    const huge = computeAutoProbeGridFromBvh(packBvhRoot([-500, -100, -500], [500, 100, 500], 0), 0);
    assert.ok(huge);
    assert.ok(huge.counts[0] * huge.counts[1] * huge.counts[2] <= 48);
    assert.ok(huge.origin[0] >= -40.5 && huge.origin[0] <= -39.0);
    assert.ok(huge.origin[1] >= -20.5 && huge.origin[1] <= -19.0);

    const thin = computeAutoProbeGridFromBvh(packBvhRoot([0, 0, 0], [2.0, 0.01, 2.0], 0), 0);
    assert.ok(thin);
    assert.ok(thin.spacing[1] > 0.1);
  });

  // Returns null on null buffers, truncated slices, degenerate tiny AABBs, or non-finite bounds.
  it("returns null for invalid truncated tiny or non-finite BVH buffers", () => {
    assert.equal(computeAutoProbeGridFromBvh(null, 0), null);
    assert.equal(computeAutoProbeGridFromBvh(new Uint8Array(24), 0), null);
    assert.equal(computeAutoProbeGridFromBvh(new Uint8Array(64), 48), null);
    assert.equal(computeAutoProbeGridFromBvh(packBvhRoot([0, 0, 0], [0.01, 0.01, 0.01], 0), 0), null);
    assert.equal(computeAutoProbeGridFromBvh(packBvhRoot([NaN, 0, 0], [2, 2, 2], 0), 0), null);
  });
});
