import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { HdrUnsupportedError } from "../../js/webgl2-executor.js";
import { drawOrExplain, unsupportedMessage } from "./unsupported.js";

describe("unsupportedMessage", () => {
  // A missing float-target extension is explained in words that name it.
  it("explains a missing float target", () => {
    assert.match(unsupportedMessage(new HdrUnsupportedError()), /EXT_color_buffer_float/);
  });

  // No error means no message.
  it("says nothing when nothing went wrong", () => {
    assert.equal(unsupportedMessage(null), null);
  });

  // Any other error is a bug in the page or engine, so it is rethrown
  // instead of being dressed up as a browser limitation.
  it("rethrows other errors", () => {
    assert.throws(() => unsupportedMessage(new TypeError("bad frame")), TypeError);
  });
});

function overlay() {
  const p = { textContent: "" };
  return { hidden: true, p, querySelector: () => p };
}

describe("drawOrExplain", () => {
  // A frame that draws hides the overlay.
  it("hides the overlay when the frame draws", () => {
    const o = overlay();
    o.hidden = false;
    const drawn = drawOrExplain({ execute: () => {} }, [], o);
    assert.equal(drawn, true);
    assert.equal(o.hidden, true);
  });

  // Without float targets the overlay is shown with the reason.
  it("shows the reason without float targets", () => {
    const o = overlay();
    const drawn = drawOrExplain({ execute: () => { throw new HdrUnsupportedError(); } }, [], o);
    assert.equal(drawn, false);
    assert.equal(o.hidden, false);
    assert.match(o.p.textContent, /no lower-quality fallback/);
  });
});
