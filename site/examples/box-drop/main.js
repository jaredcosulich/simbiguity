// The box-drop example: what an outside game does with a simbiguity release.
//
// Only release files are used: the engine modules under js/engines/, the
// WebGL2 executor and the .wasm files under pkg/. Open the page with
// `?expect=2` to see what happens when a module and a .wasm come from
// different releases: the load is refused with a readable message.

import { loadRender } from "../../js/engines/render.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { drawFrame } from "./draw-frame.js";
import { showLoadError } from "./error-panel.js";
import { loadPhysicsForPage } from "./load-physics.js";
import { bridgesLabel, readoutText } from "./readouts.js";

const PKG = new URL("../../pkg/", import.meta.url);
const DT = 1 / 60; // one fixed step per animation frame, in seconds

const $ = (id) => document.getElementById(id);

async function main() {
  const [physics, render] = await Promise.all([
    loadPhysicsForPage(new URL("simbiguity_physics_wasm.wasm", PKG), location.search),
    loadRender(new URL("simbiguity_render_wasm.wasm", PKG)),
  ]);
  $("bridges").textContent = bridgesLabel({ physics, render });

  let world = physics.World.create("box_drop");
  // Starting over is freeing the old world and building a new one.
  $("again").addEventListener("click", () => {
    world.free();
    world = physics.World.create("box_drop");
  });
  const canvas = $("view");
  const gpu = await WebGL2Executor.create(canvas.getContext("webgl2"));

  function frame() {
    world.step(DT);
    drawFrame(world, gpu, canvas);
    const text = readoutText(world.time, DT);
    $("time").textContent = text.time;
    $("steps").textContent = text.steps;
    requestAnimationFrame(frame);
  }
  frame();
}

main().catch((err) => showLoadError($, err));
