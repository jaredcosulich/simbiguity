import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { drawChart, fitCanvas, makeChart } from "./chart-canvas.js";

describe("makeChart", () => {
  // A chart is the plot area named by id, the canvas inside it, and an
  // executor built on that canvas's WebGL2 context with the picture kept
  // after it is shown (a held moment is drawn only once).
  it("finds the plot and canvas and builds an executor on them", async () => {
    const asked = [];
    const canvas = {
      getContext: (kind, options) => {
        asked.push([kind, options]);
        return "gl";
      },
    };
    const plot = { querySelector: (sel) => (sel === "canvas" ? canvas : null) };
    const real = globalThis.document;
    globalThis.document = { getElementById: (id) => (id === "condition-plot" ? plot : null) };
    try {
      const chart = await makeChart("condition-plot", async (gl) => ({ gl }));
      assert.equal(chart.plot, plot);
      assert.equal(chart.canvas, canvas);
      assert.deepEqual(chart.exec, { gl: "gl" });
      assert.deepEqual(asked, [["webgl2", { preserveDrawingBuffer: true }]]);
    } finally {
      globalThis.document = real;
    }
  });

  // Secondary chart executors must not overwrite globalThis.__simbiguityLastExecutor
  // when a primary 3D executor is already active on the page.
  it("preserves an existing primary executor reference", async () => {
    const canvas = { getContext: () => "gl" };
    const plot = { querySelector: (sel) => (sel === "canvas" ? canvas : null) };
    const realDoc = globalThis.document;
    const prevExec = globalThis.__simbiguityLastExecutor;
    const primary = { backend: "webgpu", tag: "primary" };
    globalThis.document = { getElementById: () => plot };
    globalThis.__simbiguityLastExecutor = primary;
    try {
      await makeChart("condition-plot", async () => {
        const secondary = { backend: "webgl2", tag: "chart" };
        globalThis.__simbiguityLastExecutor = secondary;
        return secondary;
      });
      assert.equal(globalThis.__simbiguityLastExecutor, primary);
    } finally {
      globalThis.document = realDoc;
      if (prevExec === undefined) delete globalThis.__simbiguityLastExecutor;
      else globalThis.__simbiguityLastExecutor = prevExec;
    }
  });
});

describe("fitCanvas", () => {
  // The canvas takes the plot's size so the chart is drawn one pixel per
  // pixel, not stretched.
  it("resizes the canvas to the plot", () => {
    const canvas = { width: 300, height: 150 };
    assert.equal(fitCanvas(canvas, 640, 320), true);
    assert.deepEqual(canvas, { width: 640, height: 320 });
  });

  // Setting a canvas's size clears it, so a canvas already the right size
  // is left untouched.
  it("leaves a canvas of the right size alone", () => {
    let writes = 0;
    const canvas = {
      get width() {
        return 640;
      },
      set width(_) {
        writes++;
      },
      height: 320,
    };
    assert.equal(fitCanvas(canvas, 640, 320), true);
    assert.equal(writes, 0);
  });

  // A hidden or not-yet-laid-out plot has no area: nothing to draw.
  it("reports a plot with no area", () => {
    const canvas = { width: 300, height: 150 };
    assert.equal(fitCanvas(canvas, 0, 320), false);
    assert.equal(fitCanvas(canvas, 640, -1), false);
    assert.deepEqual(canvas, { width: 300, height: 150 });
  });
});

describe("drawChart", () => {
  function fakeChart(width, height) {
    const calls = [];
    const overlay = { innerHTML: "x", appendChild: () => {} };
    return {
      calls,
      chart: {
        plot: { clientWidth: width, clientHeight: height, querySelector: () => overlay },
        canvas: { width: 0, height: 0 },
        exec: {
          uploadMesh: (i, v, ix) => calls.push(["mesh", i, v, ix]),
          execute: (c) => calls.push(["execute", c]),
        },
      },
    };
  }

  // The chart is built at the plot's size, every mesh uploaded in order,
  // then the commands replayed.
  it("builds at the plot's size and replays the result", () => {
    const { chart, calls } = fakeChart(400, 200);
    const sizes = [];
    drawChart(chart, (w, h) => {
      sizes.push([w, h]);
      return { meshes: [{ vertices: [1], indices: [0] }], commands: [7], labels: [] };
    });
    assert.deepEqual(sizes, [[400, 200]]);
    assert.deepEqual(calls, [
      ["mesh", 0, [1], [0]],
      ["execute", [7]],
    ]);
    assert.deepEqual([chart.canvas.width, chart.canvas.height], [400, 200]);
  });

  // With no area the bridge is not even asked to build a chart.
  it("builds nothing for a plot with no area", () => {
    const { chart, calls } = fakeChart(0, 0);
    let built = false;
    drawChart(chart, () => {
      built = true;
    });
    assert.equal(built, false);
    assert.deepEqual(calls, []);
  });
});
