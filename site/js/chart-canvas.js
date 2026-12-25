// A chart on the page: a plot area holding a canvas with its own WebGL2
// executor. The bridge builds the chart's meshes, commands and tick labels;
// this only sizes the canvas and replays what it is given.

import { renderLabels } from "./plot-labels.js";
import { pickExecutor } from "./renderer-select.js";
import { WebGL2Executor } from "./webgl2-executor.js";

// Matches the canvas's pixel size to its plot area. Returns false when the
// plot has no area (hidden or not laid out yet), so there is nothing to draw.
export function fitCanvas(canvas, width, height) {
  if (width <= 0 || height <= 0) return false;
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width;
    canvas.height = height;
  }
  return true;
}

// The plot area with id `id`, its canvas and an executor for it. `create`
// builds the executor from a WebGL2 context (a stand-in can be passed in tests).
// Preserves `globalThis.__simbiguityLastExecutor` when a primary 3D executor
// is already active on the page.
export async function makeChart(id, create = null, options = {}) {
  const plot = document.getElementById(id);
  const canvas = plot.querySelector("canvas");
  const prevLast = typeof globalThis !== "undefined" ? globalThis.__simbiguityLastExecutor : undefined;
  try {
    let exec;
    if (create) {
      // A held moment is drawn once, so keep the picture after it is shown.
      exec = await create(canvas.getContext("webgl2", { preserveDrawingBuffer: true }));
    } else if (options.usePickExecutor) {
      exec = await pickExecutor(canvas, {
        expose: false,
        record: false,
        webglAttributes: { preserveDrawingBuffer: true },
      });
    } else {
      exec = await WebGL2Executor.create(canvas.getContext("webgl2", { preserveDrawingBuffer: true }));
    }
    return { plot, canvas, exec };
  } finally {
    if (prevLast && typeof globalThis !== "undefined") {
      globalThis.__simbiguityLastExecutor = prevLast;
    }
  }
}

// Draws what `build(width, height)` returns ({ meshes, commands, labels })
// at the plot's current size.
export function drawChart({ plot, canvas, exec }, build) {
  const width = plot.clientWidth;
  const height = plot.clientHeight;
  if (!fitCanvas(canvas, width, height)) return;
  const { meshes, commands, labels } = build(width, height);
  meshes.forEach((m, i) => exec.uploadMesh(i, m.vertices, m.indices));
  exec.execute(commands);
  renderLabels(plot, labels);
}
