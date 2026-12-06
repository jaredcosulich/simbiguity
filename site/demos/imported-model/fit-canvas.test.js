import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { fitCanvas } from "./fit-canvas.js";

describe("fitCanvas", () => {
  // A 480 × 300 CSS canvas on a 2× screen needs a 960 × 600 backing store.
  it("sizes the backing store to CSS size times pixel ratio", () => {
    const canvas = { clientWidth: 480, clientHeight: 300, width: 300, height: 150 };
    assert.deepEqual(fitCanvas(canvas, 2), [960, 600]);
    assert.deepEqual([canvas.width, canvas.height], [960, 600]);
  });

  // When the size is already right the canvas is left alone, because
  // assigning width or height clears what was drawn.
  it("leaves an already-fitted canvas untouched", () => {
    const writes = [];
    const canvas = {
      clientWidth: 100,
      clientHeight: 50,
      get width() { return 100; },
      set width(v) { writes.push(["width", v]); },
      get height() { return 50; },
      set height(v) { writes.push(["height", v]); },
    };
    assert.deepEqual(fitCanvas(canvas, 1), [100, 50]);
    assert.deepEqual(writes, []);
  });

  // A collapsed canvas, hidden behind the failure card, is still one pixel.
  it("never sizes a hidden canvas to zero", () => {
    const canvas = { clientWidth: 0, clientHeight: 0, width: 10, height: 10 };
    assert.deepEqual(fitCanvas(canvas, 2), [1, 1]);
  });
});
