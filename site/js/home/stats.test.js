import assert from "node:assert/strict";
import { before, describe, it } from "node:test";

class FakeNode {}
class FakeText extends FakeNode {
  constructor(text) {
    super();
    this.textContent = text;
  }
}
class FakeElement extends FakeNode {
  constructor(tag) {
    super();
    this.tagName = tag;
    this.className = "";
    this.attributes = {};
    this.children = [];
  }
  setAttribute(k, v) {
    this.attributes[k] = String(v);
  }
  append(child) {
    this.children.push(child);
  }
}

function collectText(node) {
  if (Array.isArray(node)) return node.map(collectText).join("");
  if (node instanceof FakeText) return node.textContent;
  return node.children.map(collectText).join("");
}

let summariseReport;
let renderStatStrip;

before(async () => {
  globalThis.Node = FakeNode;
  globalThis.document = {
    createElement: (tag) => new FakeElement(tag),
    createTextNode: (text) => new FakeText(text),
  };
  ({ summariseReport, renderStatStrip } = await import("./stats.js"));
});

describe("summariseReport", () => {
  // Extracts crate count, passing tests, and zero external dependencies from a full report.
  it("extracts headline numbers from a complete status report", () => {
    const summary = summariseReport({
      crates: [{ name: "a" }, { name: "b" }, { name: "c" }],
      totals: { tests: 420, passed: 420, externalDependencies: 0 },
    });
    assert.deepEqual(summary, { engines: 3, tests: 420, externalDependencies: 0 });
  });

  // Falls back to totals.crates, totals.passed, and report.tests length when primary keys are absent.
  it("falls back to alternative crate and test totals", () => {
    assert.deepEqual(
      summariseReport({ totals: { crates: 24, passed: 512, externalDependencies: 2 } }),
      { engines: 24, tests: 512, externalDependencies: 2 },
    );
    assert.deepEqual(
      summariseReport({ tests: [{ id: 1 }, { id: 2 }] }),
      { engines: null, tests: 2, externalDependencies: 0 },
    );
  });

  // Returns null for missing, non-object, or empty reports lacking both counts.
  it("returns null when report is missing or lacks counts", () => {
    assert.equal(summariseReport(null), null);
    assert.equal(summariseReport(undefined), null);
    assert.equal(summariseReport({}), null);
    assert.equal(summariseReport({ crates: [], totals: { tests: 0 } }), null);
  });
});

describe("renderStatStrip", () => {
  // Returns null when no summary is provided so the strip can stay hidden.
  it("returns null when summary is null", () => {
    assert.equal(renderStatStrip(null), null);
  });

  // Renders formatted values and highlights zero external dependencies with the accent class.
  it("renders three stat items with accent styling for zero external dependencies", () => {
    const strip = renderStatStrip({ engines: 24, tests: 1234, externalDependencies: 0 });
    assert.equal(strip.className, "stat-strip");
    assert.equal(strip.children.length, 3);
    assert.match(collectText(strip.children[0]), /24/);
    assert.match(collectText(strip.children[1]), /1,234/);
    assert.equal(strip.children[2].children[0].className, "stat-value accent");
  });

  // Omits missing engine or test tiles and uses plain styling for non-zero dependencies.
  it("omits null metric tiles and drops accent class for non-zero dependencies", () => {
    const strip = renderStatStrip({ engines: null, tests: 50, externalDependencies: 3 });
    assert.equal(strip.children.length, 2);
    assert.equal(strip.children[1].children[0].className, "stat-value");
  });
});
