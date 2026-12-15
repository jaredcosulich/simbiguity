import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { canvasPixelToNdc, pickNearestTree } from "./stand-view.js";

describe("canvasPixelToNdc", () => {
  // Maps canvas center pixel to NDC origin zero zero.
  it("maps canvas center pixel to ndc origin", () => {
    const c = canvasPixelToNdc(800, 500, 400, 250);
    assert.ok(Math.abs(c.ndcX) < 1e-12);
    assert.ok(Math.abs(c.ndcY) < 1e-12);
  });

  // Maps top-left and bottom-right canvas corners to expected NDC extremes.
  it("maps top left and bottom right corners to ndc extremes", () => {
    const tl = canvasPixelToNdc(720, 450, 0, 0);
    assert.equal(tl.ndcX, -1);
    assert.equal(tl.ndcY, 1);

    const br = canvasPixelToNdc(720, 450, 720, 450);
    assert.equal(br.ndcX, 1);
    assert.equal(br.ndcY, -1);
  });

  // Guards zero or invalid canvas dimensions against NaN or division by zero.
  it("clamps zero dimensions safely without producing NaN", () => {
    const out = canvasPixelToNdc(0, 0, 0, 0);
    assert.ok(Number.isFinite(out.ndcX));
    assert.ok(Number.isFinite(out.ndcY));
  });
});

describe("pickNearestTree", () => {
  // Returns null for empty buffers or points far from every tree.
  it("returns null when empty or outside picking distance", () => {
    assert.equal(pickNearestTree(null, 10, 10), null);
    assert.equal(pickNearestTree(new Float32Array(0), 10, 10), null);
    const buf = new Float32Array([10, 10, 20, 15, 2.5, 6, 1, 0.8, 25, 7]);
    assert.equal(pickNearestTree(buf, 50, 50, 5.5), null);
  });

  // Picks the taller overlapping canopy giant when two trees stand close together.
  it("prefers taller canopy tree when two crowns overlap at click point", () => {
    const buf = new Float32Array([
      20, 20, 12, 8.0, 1.5, 3.0, 1, 0.4, 10, 11,
      20.5, 20.5, 80, 38.0, 6.0, 12.0, 6, 0.95, 200, 99,
    ]);
    const picked = pickNearestTree(buf, 20.2, 20.2, 5.5);
    assert.ok(picked);
    assert.equal(picked.id, 99);
    assert.equal(picked.species, 6);
  });
});
