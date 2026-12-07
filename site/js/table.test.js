import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { fillTable } from "./table.js";

/** Runs `fn` with a `document` whose elements are plain objects. */
function withFakeDocument(fn) {
  const real = globalThis.document;
  globalThis.document = {
    createElement: (tag) => ({
      tag,
      style: {},
      children: [],
      appendChild(child) {
        this.children.push(child);
      },
    }),
  };
  try {
    return fn();
  } finally {
    globalThis.document = real;
  }
}

function fakeTbody() {
  return {
    replaceChildren(...rows) {
      this.rows = rows;
    },
  };
}

describe("fillTable", () => {
  // Each row becomes a tr of tds holding the text; with a swatch, the first
  // cell is painted in the probe's curve colour instead of showing its hex.
  it("writes rows with an optional colour swatch", () => {
    withFakeDocument(() => {
      const tbody = fakeTbody();
      fillTable(tbody, [["#d9401a", "tea", "80.0 °C"]], true);
      const [tr] = tbody.rows;
      assert.equal(tr.tag, "tr");
      assert.equal(tr.children[0].className, "swatch");
      assert.equal(tr.children[0].style.background, "#d9401a");
      assert.equal(tr.children[0].textContent, undefined);
      assert.deepEqual(tr.children.slice(1).map((td) => td.textContent), ["tea", "80.0 °C"]);
    });
  });

  // Without a swatch every cell, the first included, is plain text.
  it("writes plain text when there is no swatch", () => {
    withFakeDocument(() => {
      const tbody = fakeTbody();
      fillTable(tbody, [["out in draughts", "4.0 W"]]);
      assert.deepEqual(tbody.rows[0].children.map((td) => td.textContent), ["out in draughts", "4.0 W"]);
      assert.equal(tbody.rows[0].children[0].className, undefined);
    });
  });

  // No rows empties the table rather than leaving stale rows behind.
  it("empties the table for no rows", () => {
    withFakeDocument(() => {
      const tbody = fakeTbody();
      fillTable(tbody, []);
      assert.deepEqual(tbody.rows, []);
    });
  });
});
