import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { drawSectionChart } from "./section-chart.js";

function makeCanvas() {
  const ops = [];
  const ctx = {
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    font: "",
    clearRect: (...a) => ops.push(["clearRect", ...a]),
    fillRect: (...a) => ops.push(["fillRect", ...a]),
    beginPath: () => ops.push(["beginPath"]),
    moveTo: (...a) => ops.push(["moveTo", ...a]),
    lineTo: (...a) => ops.push(["lineTo", ...a]),
    closePath: () => ops.push(["closePath"]),
    fill: () => ops.push(["fill"]),
    stroke: () => ops.push(["stroke"]),
    setLineDash: (d) => ops.push(["setLineDash", d]),
    fillText: (t) => ops.push(["fillText", t]),
  };
  return { width: 300, height: 190, ops, getContext: () => ctx };
}

describe("drawSectionChart", () => {
  // Draws hillside, well, karst, and chamber charts and safely ignores missing canvas or short data.
  it("renders hillside well karst and chamber charts without error", () => {
    drawSectionChart(null, null);

    const cHill = makeCanvas();
    drawSectionChart(cHill, {
      preset: "hillside",
      surface: [46, 36, 24, 14],
      waterTable: [32, 26, 20, 12],
      apertureMm: [0.2, 0.2, 0.2, 0.2],
    });
    assert.ok(cHill.ops.some(([op, text]) => op === "fillText" && text.includes("Hill-foot")));

    const cWell = makeCanvas();
    drawSectionChart(cWell, {
      preset: "well",
      surface: [34, 32, 30, 28],
      waterTable: [28, 25, 22, 26],
      apertureMm: [0, 0, 0, 0],
    });
    assert.ok(cWell.ops.some(([op, d]) => op === "setLineDash" && d.length === 2));

    const cKarst = makeCanvas();
    drawSectionChart(cKarst, {
      preset: "karst",
      surface: [46, 36, 24, 14],
      waterTable: [32, 26, 20, 12],
      apertureMm: [0.3, 4.0, 25.0, 180.0],
    });
    assert.ok(cKarst.ops.filter(([op]) => op === "fillRect").length >= 5);

    const cChamber = makeCanvas();
    drawSectionChart(cChamber, {
      preset: "chamber",
      soilCaMmolL: 2.1,
      caveCaMmolL: 0.6,
      stalactiteCm: 42.0,
      stalagmiteCm: 35.0,
      speleothemRateMmYr: 0.0,
    });
    assert.ok(
      cChamber.ops.some(
        ([op, text]) => op === "fillText" && text.includes("Equilibrium matched"),
      ),
    );
  });
});
