import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { renderLog } from "./log-list.js";

/** A stand-in `<ul>` that records the children it is given. */
function fakeList() {
  const ul = {
    children: [],
    ownerDocument: { createElement: (tag) => ({ tag, textContent: "", className: "" }) },
    replaceChildren(...kids) { this.children = kids; },
  };
  return ul;
}

describe("renderLog", () => {
  // Each log line becomes one list item with its text; warnings get the
  // "warning" class that draws the caution marker, plain lines get none.
  it("makes one item per line and marks warnings", () => {
    const ul = fakeList();
    renderLog(ul, [
      { warning: false, text: "3 parts" },
      { warning: true, text: "attribute JOINTS_0 ignored" },
    ]);
    assert.deepEqual(ul.children, [
      { tag: "li", textContent: "3 parts", className: "" },
      { tag: "li", textContent: "attribute JOINTS_0 ignored", className: "warning" },
    ]);
  });

  // Rendering again replaces the old items instead of appending to them,
  // so switching models never shows a stale log.
  it("replaces the previous log", () => {
    const ul = fakeList();
    renderLog(ul, [{ warning: false, text: "old" }]);
    renderLog(ul, []);
    assert.deepEqual(ul.children, []);
  });
});
