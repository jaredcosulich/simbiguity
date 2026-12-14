import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { drawRheologyChart } from "./rheology-chart.js";

function makeFakeCanvas() {
  const ops = [];
  const ctx = {
    clearRect: (...a) => ops.push(["clearRect", ...a]),
    fillRect: (...a) => ops.push(["fillRect", ...a]),
    strokeRect: (...a) => ops.push(["strokeRect", ...a]),
    beginPath: () => ops.push(["beginPath"]),
    moveTo: (...a) => ops.push(["moveTo", ...a]),
    lineTo: (...a) => ops.push(["lineTo", ...a]),
    stroke: () => ops.push(["stroke"]),
    fill: () => ops.push(["fill"]),
    arc: (...a) => ops.push(["arc", ...a]),
    fillText: (text) => ops.push(["fillText", text]),
    save: () => ops.push(["save"]),
    restore: () => ops.push(["restore"]),
    setLineDash: (d) => ops.push(["setLineDash", d]),
  };
  return {
    ops,
    canvas: {
      width: 300,
      height: 185,
      getContext: (kind) => (kind === "2d" ? ctx : null),
    },
  };
}

describe("drawRheologyChart", () => {
  // Safely returns without throwing when canvas, context, or curve payload is missing.
  it("handles missing canvas or curve payload without throwing", () => {
    assert.doesNotThrow(() => drawRheologyChart(null, null));
    assert.doesNotThrow(() => drawRheologyChart({ getContext: () => null }, { curve_t: [1100] }));
  });

  // Renders grid axes, dashed and solid basalt/andesite curves, Core/Front markers, and legend.
  it("plots viscosity curves live core and front markers and legend", () => {
    const { canvas, ops } = makeFakeCanvas();
    drawRheologyChart(canvas, {
      lava: "basalt",
      is_compare: false,
      core_temp_k: 1435,
      mu_core_pa_s: 150,
      front_temp_k: 1220,
      mu_front_pa_s: 45000,
      curve_t: [1100, 1250, 1400],
      curve_log_mu_basalt: [8.5, 4.1, 2.2],
      curve_log_mu_andesite: [9.0, 6.2, 3.8],
    });

    const texts = ops.filter(([op]) => op === "fillText").map(([, t]) => t);
    assert.ok(texts.includes("Core"));
    assert.ok(texts.includes("Front"));
    assert.ok(texts.includes("Basalt"));
    assert.ok(texts.includes("Andesite"));
    assert.ok(ops.some(([op]) => op === "setLineDash"));
    assert.equal(ops.filter(([op]) => op === "arc").length, 2);
  });
});
