// The box-drop example: what an outside game does with a simbiguity release.
//
// Only release files are used: the engine modules under js/engines/, the
// WebGL2 executor and the .wasm files under pkg/. Open the page with
// `?expect=2` to see what happens when a module and a .wasm come from
// different releases: the load is refused with a readable message.

import { isSoftwareExecutor } from "../../js/engines/bridge.js";
import { loadMaterials } from "../../js/engines/materials.js";
import { loadRender } from "../../js/engines/render.js";
import { flushAndAwaitFence } from "../../js/gl-pace.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { drawFrame, drawFramePaced } from "./draw-frame.js";
import { showLoadError } from "./error-panel.js";
import { loadPhysicsForPage } from "./load-physics.js";
import { bridgesLabel, contactFrictionLabel, materialLabel, readoutText } from "./readouts.js";

const PKG = new URL("../../pkg/", import.meta.url);
const DT = 1 / 60; // one fixed step per animation frame, in seconds
const BOX_MATERIAL = "oak";
const FLOOR_MATERIAL = "concrete";

const $ = (id) => document.getElementById(id);

function createWorld(physics, contact) {
  const world = physics.World.create("box_drop");
  if (typeof contact.kinetic === "number") {
    world.setFriction(contact.kinetic);
  }
  return world;
}

async function main() {
  const [physics, render, materials] = await Promise.all([
    loadPhysicsForPage(new URL("simbiguity_physics_wasm.wasm", PKG), location.search),
    loadRender(new URL("simbiguity_render_wasm.wasm", PKG)),
    loadMaterials(new URL("simbiguity_materials_wasm.wasm", PKG)),
  ]);
  const box = materials.get(BOX_MATERIAL);
  const floor = materials.get(FLOOR_MATERIAL);
  const contact = materials.friction(BOX_MATERIAL, FLOOR_MATERIAL);

  $("bridges").textContent = bridgesLabel({ physics, render, materials });
  $("material").textContent = materialLabel(box);
  $("friction").textContent = contactFrictionLabel(box, floor, contact);

  let world = createWorld(physics, contact);
  // Starting over is freeing the old world and building a new one.
  $("again").addEventListener("click", () => {
    world.free();
    world = createWorld(physics, contact);
  });
  const canvas = $("view");
  const gpu = await WebGL2Executor.create(canvas.getContext("webgl2"));
  const soft = isSoftwareExecutor(gpu);
  const yieldTurn = () => new Promise((r) => setTimeout(r, 0));
  let ready = false;

  async function frame() {
    try {
      world.step(DT);
      if (soft && ready) {
        await yieldTurn();
        await drawFramePaced(world, gpu, canvas);
      } else {
        drawFrame(world, gpu, canvas);
      }
      const text = readoutText(world.time, DT);
      $("time").textContent = text.time;
      $("steps").textContent = text.steps;
      if (!ready) {
        ready = true;
        document.body.dataset.ready = "true";
      }
      if (soft && gpu.gl) {
        await flushAndAwaitFence(gpu.gl);
        await yieldTurn();
      }
      requestAnimationFrame(() => { void frame(); });
    } catch (err) {
      showLoadError($, err);
    }
  }
  void frame();
}

main().catch((err) => showLoadError($, err));
