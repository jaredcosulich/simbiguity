import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BREEZE_HTML, bindBreeze, windIsSet, windLabel } from "./breeze-control.js";

/** A fake controls panel holding just the slider and its readout. */
function fakePanel() {
  const input = { value: "0", oninput: null, onchange: null };
  const output = { textContent: "" };
  return {
    input,
    output,
    querySelector: (sel) => (sel === "#wind" ? input : sel === "#wind-value" ? output : null),
  };
}

describe("windIsSet", () => {
  // A number, zero included, is a breeze the user chose; null and a
  // missing value both mean "leave the preset's own wind".
  it("treats only null and undefined as unset", () => {
    assert.equal(windIsSet(0), true);
    assert.equal(windIsSet(2.5), true);
    assert.equal(windIsSet(null), false);
    assert.equal(windIsSet(undefined), false);
  });
});

describe("windLabel", () => {
  // The readout shows the speed once set, and the word preset before.
  it("shows the speed or the word preset", () => {
    assert.equal(windLabel(true, "1.5"), "1.5");
    assert.equal(windLabel(true, 0), "0");
    assert.equal(windLabel(false, "3"), "preset");
  });
});

describe("bindBreeze", () => {
  // The markup has the slider and readout ids the binding looks up.
  it("markup carries the slider and readout", () => {
    assert.match(BREEZE_HTML, /id="wind"/);
    assert.match(BREEZE_HTML, /id="wind-value"/);
  });

  // With no breeze in the URL the slider rests at zero, says preset, and
  // reads back null so the flag keeps its own wind.
  it("starts unset when the state has no breeze", () => {
    const p = fakePanel();
    const b = bindBreeze(p, { wind: null }, () => {});
    assert.equal(p.input.value, 0);
    assert.equal(p.output.textContent, "preset");
    assert.equal(b.read(), null);
  });

  // A breeze from the URL is shown on the slider and read back as a number.
  it("shows a breeze from the state", () => {
    const p = fakePanel();
    const b = bindBreeze(p, { wind: 1.5 }, () => {});
    assert.equal(p.input.value, 1.5);
    assert.equal(p.output.textContent, "1.5");
    assert.equal(b.read(), 1.5);
  });

  // Dragging the slider sets the breeze, even back to zero, and letting go
  // reports the change.
  it("dragging sets the breeze and letting go reports it", () => {
    const p = fakePanel();
    let changes = 0;
    const b = bindBreeze(p, { wind: null }, () => { changes++; });
    p.input.value = "0";
    p.input.oninput();
    assert.equal(p.output.textContent, "0");
    assert.equal(b.read(), 0);
    p.input.onchange();
    assert.equal(changes, 1);
  });

  // Syncing to a state without a breeze (another preset picked from the
  // URL) returns the slider to unset.
  it("sync can clear the breeze again", () => {
    const p = fakePanel();
    const b = bindBreeze(p, { wind: 4 }, () => {});
    b.sync({ wind: null });
    assert.equal(b.read(), null);
    assert.equal(p.output.textContent, "preset");
  });
});
