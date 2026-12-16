import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createGardenRenderer } from "./render.js";
import { defaultSceneState } from "./state.js";

function makeRenderHarness(initial = defaultSceneState("autumn-fall")) {
  let state = { ...initial };
  let sim = null;
  const log = [];
  const hintEl = { textContent: "" };
  const trajCanvas = { id: "fall-trajectory" };
  const doc = {
    body: { dataset: {} },
    getElementById: (id) => {
      if (id === "scene-hint") return hintEl;
      if (id === "fall-trajectory") return trajCanvas;
      return null;
    },
  };
  const canvas = { clientWidth: 640, clientHeight: 400, width: 0, height: 0 };
  const exec = {
    uploadMesh: (id) => log.push(["uploadMesh", id]),
    execute: (cmds) => log.push(["execute", cmds.length]),
    executePaced: async (cmds) => log.push(["executePaced", cmds.length]),
  };
  const makeSim = (sceneName) => ({
    sceneName,
    version: 1,
    meshVersion() { return this.version; },
    meshes: () => [{ id: 0, vertices: new Float32Array(3), indices: new Uint32Array(3) }],
    frame: (w, h) => { log.push(["frame", w, h]); return new Uint32Array([1, 2]); },
    chart: (w, h) => { log.push(["chart", w, h]); return { meshes: [], commands: [], labels: [] }; },
    readouts: () => ({ scene: sceneName }),
    fallTrajectory: () => new Float32Array([0, 4, 0.4, 0]),
    setCompetition: () => {},
    setSeason: () => {},
    setSunHour: () => {},
    setWind: () => {},
    stepWind: () => {},
    setFallMode: (m) => log.push(["setFallMode", m]),
    dropSingle: (k) => log.push(["dropSingle", k]),
    free: () => log.push(["free"]),
  });
  const plants = {
    scene: (name, opts) => {
      log.push(["plants.scene", name, opts.species, opts.age]);
      return makeSim(name);
    },
  };
  const windLoop = {
    stop: () => log.push(["windLoop.stop"]),
    ensure: () => log.push(["windLoop.ensure"]),
  };

  const renderer = createGardenRenderer({
    canvas,
    exec,
    chart: { id: "spectrum" },
    doc,
    plants,
    getState: () => state,
    getSim: () => sim,
    setSim: (next) => { sim = next; },
    windLoop,
    sync: (g) => log.push(["sync", g]),
    getStopGrow: () => () => log.push(["stopGrow"]),
    getDevicePixelRatio: () => 1,
    yieldFn: async () => { log.push(["yield"]); },
    drawChartFn: (_c, fn) => { fn(300, 140); log.push(["drawChart"]); },
    writeReadoutsFn: (_d, r) => log.push(["writeReadouts", r.scene]),
    drawTrajectoryFn: (el, flat) => log.push(["drawTrajectory", el?.id, flat.length]),
  });

  return {
    renderer,
    log,
    canvas,
    doc,
    hintEl,
    getState: () => state,
    setState: (s) => { state = s; },
    getSim: () => sim,
  };
}

describe("createGardenRenderer", () => {
  // Rebuilds a fall scene with paced execution, mesh upload caching, trajectory drawing, and ready flag.
  it("rebuilds fall scene with paced frame draw and sets ready flag", async () => {
    const h = makeRenderHarness(defaultSceneState("autumn-fall"));
    await h.renderer.rebuild();

    assert.equal(h.doc.body.dataset.ready, "true");
    assert.ok(h.log.some(([k]) => k === "uploadMesh"));
    assert.ok(h.log.some(([k]) => k === "executePaced"));
    assert.ok(h.log.some(([k]) => k === "drawChart"));
    assert.ok(h.log.some(([k, id, len]) => k === "drawTrajectory" && id === "fall-trajectory" && len === 4));
    assert.ok(h.log.some(([k]) => k === "windLoop.ensure"));

    // Subsequent draw skips redundant mesh upload while version is unchanged.
    h.log.length = 0;
    h.renderer.draw();
    assert.ok(!h.log.some(([k]) => k === "uploadMesh"));
    assert.ok(h.log.some(([k]) => k === "execute"));
    assert.ok(h.log.some(([k]) => k === "drawTrajectory"));
  });

  // Redraws probe readouts and trajectory without executing a 3D WebGL2 frame.
  it("updates probe trajectory and readouts without triggering 3d draw", async () => {
    const h = makeRenderHarness(defaultSceneState("autumn-fall"));
    await h.renderer.rebuild();
    h.log.length = 0;

    h.renderer.drawProbe();
    assert.deepEqual(h.log, [
      ["writeReadouts", "autumn-fall"],
      ["drawTrajectory", "fall-trajectory", 4],
    ]);
  });

  // Skips trajectory drawing on non-fall scenes and triggers redraw only when canvas dimensions change.
  it("skips trajectory on non-fall scenes and redraws only on actual resize", async () => {
    const h = makeRenderHarness(defaultSceneState("field-oak"));
    await h.renderer.rebuild();
    assert.ok(!h.log.some(([k]) => k === "drawTrajectory"));

    h.log.length = 0;
    h.renderer.onResize();
    assert.equal(h.log.length, 0);

    h.canvas.clientWidth = 800;
    h.renderer.onResize();
    assert.ok(h.log.some(([k, w, height]) => k === "frame" && w === 800 && height === 400));
  });

  // Ignores draw and mesh sync safely before a simulation handle exists.
  it("no-ops safely when sim handle is null", async () => {
    const h = makeRenderHarness(defaultSceneState("field-oak"));
    h.renderer.syncMeshes();
    h.renderer.drawFrameOnly();
    await h.renderer.drawFramePaced();
    h.renderer.drawProbe();
    h.renderer.draw();
    assert.equal(h.log.length, 0);
  });
});
