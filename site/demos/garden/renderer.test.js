import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createGardenRenderer } from "./renderer.js";
import { defaultSceneState } from "./state.js";

describe("createGardenRenderer", () => {
  // Executes paced WebGL2 frames during rebuild, guards resize during rebuild, and writes readouts after both canvases paint.
  it("rebuilds with paced execution guards resize and paints soil chart and readouts in order", async () => {
    const order = [];
    let sim = null;
    let state = defaultSceneState("root-taproot");
    const doc = { body: { dataset: {} } };
    const canvas = { width: 0, height: 0, clientWidth: 640, clientHeight: 215 };
    const soilCanvas = { id: "soil-view" };

    const makeSim = () => ({
      meshVersion: () => 1,
      meshes: () => [{ id: 0, vertices: new Float32Array(6), indices: new Uint32Array(3) }],
      frame: (w, h) => { order.push(["frame", w, h]); return new Uint32Array([1, 2]); },
      readouts: () => ({ rootDays: 30, wiltingFraction: 0 }),
      soilGrid: () => ({ nx: 2, ny: 2, moisture: new Float32Array(4) }),
      rootSegments: () => new Float32Array(8),
      chart: () => ({ meshes: [], commands: new Uint32Array(0), labels: [] }),
      free: () => order.push(["free"]),
    });

    const exec = {
      uploadMesh: (id) => order.push(["upload", id]),
      execute: () => order.push(["execute"]),
      executePaced: async () => {
        order.push(["executePaced"]);
        // Resize while rebuilding must be ignored.
        canvas.clientWidth = 700;
        renderer.onResize();
      },
    };

    const renderer = createGardenRenderer({
      doc,
      canvas,
      soilCanvas,
      exec,
      chart: {},
      plants: { scene: () => makeSim() },
      windLoop: {
        stop: () => order.push(["windStop"]),
        ensure: () => order.push(["windEnsure"]),
      },
      getState: () => state,
      getSim: () => sim,
      setSim: (next) => { sim = next; },
      sync: (g) => order.push(["sync", g]),
      stopGrow: () => order.push(["stopGrow"]),
      getDpr: () => 1,
      yieldTask: async () => {},
      renderSoil: () => order.push(["soil"]),
      renderChart: () => order.push(["chart"]),
      renderReadouts: () => order.push(["readouts"]),
    });

    await renderer.rebuild();
    assert.equal(doc.body.dataset.ready, "true");
    assert.ok(order.some(([k]) => k === "executePaced"));
    assert.ok(!order.some(([k]) => k === "execute"));
    const soilIdx = order.findIndex(([k]) => k === "soil");
    const readoutsIdx = order.findIndex(([k]) => k === "readouts");
    assert.ok(soilIdx > 0 && readoutsIdx > soilIdx);

    // Subsequent rebuild clears ready before painting and restores it once complete.
    let readyDuringPaced = "unset";
    const origPaced = exec.executePaced;
    exec.executePaced = async () => {
      readyDuringPaced = doc.body.dataset.ready;
      return origPaced();
    };
    await renderer.rebuild();
    assert.equal(readyDuringPaced, undefined);
    assert.equal(doc.body.dataset.ready, "true");

    // Resize after rebuild triggers a draw.
    order.length = 0;
    canvas.clientWidth = 800;
    renderer.onResize();
    assert.ok(order.some(([k]) => k === "execute"));
    assert.ok(order.some(([k]) => k === "chart"));
  });
});
