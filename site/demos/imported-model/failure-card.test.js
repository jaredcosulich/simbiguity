import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { showFailure } from "./failure-card.js";

/** A stand-in document with the hint, the failure card and its reason. */
function fakePage() {
  const els = {
    hint: { hidden: false },
    failed: { hidden: true },
    "failed-reason": { textContent: "" },
  };
  return { doc: { getElementById: (id) => els[id] }, els, canvas: { hidden: false } };
}

describe("showFailure", () => {
  // A reason hides the canvas and its hint and shows the card with the
  // reader's sentence in it.
  it("shows the card in place of the canvas", () => {
    const { doc, els, canvas } = fakePage();
    showFailure(doc, canvas, "The reader says: the file ends early, inside part 0.");
    assert.equal(canvas.hidden, true);
    assert.equal(els.hint.hidden, true);
    assert.equal(els.failed.hidden, false);
    assert.equal(els["failed-reason"].textContent, "The reader says: the file ends early, inside part 0.");
  });

  // Null brings the canvas and hint back and hides the card, so loading a
  // good model after a damaged one restores the view.
  it("restores the canvas for a good model", () => {
    const { doc, els, canvas } = fakePage();
    showFailure(doc, canvas, "bad");
    showFailure(doc, canvas, null);
    assert.equal(canvas.hidden, false);
    assert.equal(els.hint.hidden, false);
    assert.equal(els.failed.hidden, true);
  });
});
