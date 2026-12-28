import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { Readouts, computeChartColumns, fitScoreColor } from "./readouts.js";

function makeFakeElement(tag = "div") {
  return {
    tagName: tag.toUpperCase(),
    className: "",
    textContent: "",
    innerHTML: "",
    style: {},
    children: [],
    appendChild(child) {
      this.children.push(child);
      return child;
    },
  };
}

function makeFakeDocument() {
  const ids = [
    "error-msg",
    "stat-letters",
    "stat-ioc",
    "stat-est-len",
    "freq-chart",
    "col-fits-container",
    "break-result",
    "recovered-key",
  ];
  const byId = new Map(ids.map((id) => [id, makeFakeElement()]));
  return {
    byId,
    getElementById(id) {
      return byId.get(id);
    },
    createElement(tag) {
      return makeFakeElement(tag);
    },
  };
}

describe("computeChartColumns", () => {
  // Produces 26 A-Z columns scaled against the maximum value across both English and text frequency arrays.
  it("scales 26 columns against the larger of English and text maxima", () => {
    const eng = new Array(26).fill(0);
    const txt = new Array(26).fill(0);
    eng[4] = 0.12; // E
    txt[0] = 0.24; // A is the global max (2x English E)

    const cols = computeChartColumns(eng, txt);
    assert.equal(cols.length, 26);
    assert.equal(cols[0].letter, "A");
    assert.equal(cols[25].letter, "Z");
    assert.equal(cols[0].txtHeightPct, 100);
    assert.equal(cols[0].engHeightPct, 0);
    assert.equal(cols[4].engHeightPct, 50);
    assert.equal(cols[4].txtHeightPct, 0);
  });

  // Uses the English maximum when no text frequency exceeds it.
  it("scales against English peak when text frequencies are lower", () => {
    const eng = new Array(26).fill(0);
    const txt = new Array(26).fill(0);
    eng[4] = 0.125;
    txt[7] = 0.0625;

    const cols = computeChartColumns(eng, txt);
    assert.equal(cols[4].engHeightPct, 100);
    assert.equal(cols[7].txtHeightPct, 50);
  });

  // Returns zero heights without NaN when both frequency arrays are all zeros.
  it("returns zero heights when all frequencies are zero", () => {
    const zeros = new Array(26).fill(0);
    const cols = computeChartColumns(zeros, zeros);
    assert.equal(cols.length, 26);
    for (const col of cols) {
      assert.equal(col.engHeightPct, 0);
      assert.equal(col.txtHeightPct, 0);
    }
  });
});

describe("fitScoreColor", () => {
  // Maps boundary and out-of-range fit scores to clamped red-to-green RGB strings.
  it("maps 0 to red 1 to green and clamps out-of-range values", () => {
    assert.equal(fitScoreColor(0), "rgb(244,67,54)");
    assert.equal(fitScoreColor(1), "rgb(76,175,80)");
    assert.equal(fitScoreColor(-0.5), "rgb(244,67,54)");
    assert.equal(fitScoreColor(1.5), "rgb(76,175,80)");
  });
});

describe("Readouts", () => {
  // Updates numeric statistics and renders 26 A-Z bar columns into the chart element.
  it("updates stats and renders 26 bar columns from engine frequencies", () => {
    const doc = makeFakeDocument();
    const readouts = new Readouts(doc);
    const eng = new Array(26).fill(0.01);
    const txt = new Array(26).fill(0.02);
    eng[4] = 0.12702;
    txt[0] = 0.25404;

    readouts.updateStats(652, 0.04681, 5, eng, txt);

    assert.equal(doc.byId.get("stat-letters").textContent, "652");
    assert.equal(doc.byId.get("stat-ioc").textContent, "0.0468");
    assert.equal(doc.byId.get("stat-est-len").textContent, "5");

    const chart = doc.byId.get("freq-chart");
    assert.equal(chart.children.length, 26);
    assert.equal(chart.children[0].children[1].textContent, "A");
    assert.equal(chart.children[0].children[0].children[1].style.height, "100%");
    assert.equal(chart.children[4].children[0].children[0].style.height, "50%");
    assert.equal(chart.children[25].children[1].textContent, "Z");
  });

  // Resets stats, clears chart and column fits, and hides the recovered-key banner on empty text.
  it("resets stats chart column fits and recovered key banner", () => {
    const doc = makeFakeDocument();
    const readouts = new Readouts(doc);

    readouts.showRecoveredKey("FLAME");
    assert.equal(doc.byId.get("break-result").style.display, "block");
    assert.equal(doc.byId.get("recovered-key").textContent, "FLAME");

    readouts.resetStats();
    assert.equal(doc.byId.get("stat-letters").textContent, "0");
    assert.equal(doc.byId.get("stat-ioc").textContent, "0.0000");
    assert.equal(doc.byId.get("stat-est-len").textContent, "-");
    assert.equal(doc.byId.get("freq-chart").innerHTML, "");
    assert.equal(doc.byId.get("break-result").style.display, "none");
    assert.match(doc.byId.get("col-fits-container").innerHTML, /Enter a test key/);
  });

  // Renders one colored column-fit box per key letter and toggles error visibility.
  it("renders column fit boxes and toggles error banner visibility", () => {
    const doc = makeFakeDocument();
    const readouts = new Readouts(doc);

    readouts.updateColFits("flamb", [0.93, 0.92, 0.92, 0.91, 0.1]);
    const boxes = doc.byId.get("col-fits-container").children;
    assert.equal(boxes.length, 5);
    assert.equal(boxes[0].children[0].textContent, "0.93");
    assert.equal(boxes[0].children[1].textContent, "F");
    assert.equal(boxes[4].children[0].textContent, "0.10");
    assert.equal(boxes[4].children[1].textContent, "B");
    assert.equal(boxes[4].children[0].style.backgroundColor, fitScoreColor(0.1));

    readouts.showError("bad key");
    assert.equal(doc.byId.get("error-msg").textContent, "bad key");
    assert.equal(doc.byId.get("error-msg").style.display, "block");
    readouts.hideError();
    assert.equal(doc.byId.get("error-msg").style.display, "none");
  });
});
