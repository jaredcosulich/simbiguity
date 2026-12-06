import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindPicker, markPressed } from "./model-picker.js";

/** Stand-in buttons for the three models, with attributes and click handlers. */
function fakeButtons() {
  const buttons = ["chair", "skinned", "corrupt"].map((model) => ({
    dataset: { model },
    attrs: {},
    onclick: null,
    setAttribute(k, v) { this.attrs[k] = v; },
    addEventListener(type, fn) { if (type === "click") this.onclick = fn; },
  }));
  return { buttons, doc: { querySelectorAll: () => buttons } };
}

describe("markPressed", () => {
  // Exactly the shown model's button reads as pressed to screen readers
  // and the stylesheet; the others read as not pressed.
  it("presses only the shown model", () => {
    const { buttons, doc } = fakeButtons();
    markPressed(doc, "skinned");
    assert.deepEqual(buttons.map((b) => b.attrs["aria-pressed"]), ["false", "true", "false"]);
  });
});

describe("bindPicker", () => {
  // Clicking a button reports that button's model name.
  it("reports the clicked model", () => {
    const { buttons, doc } = fakeButtons();
    const picked = [];
    bindPicker(doc, (m) => picked.push(m));
    buttons[2].onclick();
    buttons[0].onclick();
    assert.deepEqual(picked, ["corrupt", "chair"]);
  });
});
