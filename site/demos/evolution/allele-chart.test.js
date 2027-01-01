import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { drawAlleleChart } from "./allele-chart.js";

function makeMockCanvas() {
  const ops = [];
  const ctx = {
    strokeStyle: "",
    fillStyle: "",
    lineWidth: 1,
    globalAlpha: 1,
    font: "",
    textAlign: "left",
    clearRect: (...a) => ops.push(["clearRect", ...a]),
    fillRect: (...a) => ops.push(["fillRect", ...a]),
    beginPath: () => ops.push(["beginPath"]),
    moveTo: (...a) => ops.push(["moveTo", ...a]),
    lineTo: (...a) => ops.push(["lineTo", ...a]),
    closePath: () => ops.push(["closePath"]),
    stroke: () => ops.push(["stroke"]),
    fill: () => ops.push(["fill"]),
    arc: (...a) => ops.push(["arc", ...a]),
    setLineDash: (d) => ops.push(["setLineDash", d]),
    fillText: (t) => ops.push(["fillText", t]),
  };
  return {
    ops,
    canvas: { width: 316, height: 200, getContext: () => ctx },
  };
}

describe("drawAlleleChart", () => {
  // Draws moth history curves with Manchester reference markers without error.
  it("renders peppered moth history with soot backdrop and reference diamonds", () => {
    const { canvas, ops } = makeMockCanvas();
    drawAlleleChart(canvas, {
      preset: "industrial-1895",
      history: [
        [1848, 0, 0.005, 0.01, 0.1],
        [1895, 47, 0.85, 0.98, 0.96],
      ],
      markers: [
        { year: 1848, melanic: 0.01 },
        { year: 1895, melanic: 0.98 },
      ],
    });
    assert.ok(ops.some((o) => o[0] === "stroke"));
    assert.ok(ops.some((o) => o[0] === "fillText" && o[1] === "1895"));
  });

  // Draws Wright-Fisher drift traces and 4N fixation-time histogram for drift-lab.
  it("renders Wright-Fisher drift trajectories and 4N fixation histogram", () => {
    const { canvas, ops } = makeMockCanvas();
    drawAlleleChart(canvas, {
      preset: "drift-lab",
      n: 50,
      neutralFixTime: 200,
      driftHistMaxGen: 400,
      driftTraces: [
        [0.5, 0.6, 0.8],
        [0.5, 0.4, 0.2],
      ],
      driftHist: [0, 3, 8, 5, 2],
    });
    assert.ok(ops.some((o) => o[0] === "fillText" && String(o[1]).includes("4N = 200")));
  });

  // Draws spatial stepping-stone cline S-curve across city and countryside demes.
  it("renders spatial stepping-stone cline curve and deme dots", () => {
    const { canvas, ops } = makeMockCanvas();
    drawAlleleChart(canvas, {
      preset: "cline",
      clineWidth: 6.2,
      cline: [0.95, 0.9, 0.7, 0.3, 0.1, 0.05],
    });
    assert.ok(ops.some((o) => o[0] === "arc"));
    assert.ok(ops.some((o) => o[0] === "fillText" && String(o[1]).includes("6.2 demes")));
  });

  // Overlays the dashed Nagylaki closed-form profile and theory width label in cline mode.
  it("overlays dashed Nagylaki closed-form curve and theory width label", () => {
    const { canvas, ops } = makeMockCanvas();
    drawAlleleChart(canvas, {
      preset: "cline",
      clineWidth: 13.87,
      clineTheoryWidth: 13.856406,
      cline: [0.95, 0.85, 0.54, 0.46, 0.15, 0.05],
      clineTheory: [0.96, 0.86, 0.535, 0.465, 0.14, 0.04],
    });
    assert.ok(
      ops.some(
        (o) =>
          o[0] === "fillText" &&
          String(o[1]) === "width 13.9 demes (theory √(3m/s) = 13.86)",
      ),
    );
    assert.ok(
      ops.some((o) => o[0] === "setLineDash" && Array.isArray(o[1]) && o[1][0] === 4 && o[1][1] === 3),
    );
  });
});
