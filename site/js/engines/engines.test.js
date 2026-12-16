// Tests that every engine module wraps its bridge the same way. Each module
// is handed fake exports (plain functions over an ArrayBuffer), or a real but
// empty .wasm module, so these run in node without building any engine.

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { BridgeVersionError, instantiate, loadBridge } from "./bridge.js";
import * as audio from "./audio.js";
import * as circuits from "./circuits.js";
import * as circuitsView from "./circuits-view.js";
import * as house from "./house.js";
import * as physics from "./physics.js";
import * as render from "./render.js";
import * as thermal from "./thermal.js";
import * as waves from "./waves.js";
import * as walk from "./walk.js";
import * as fluids from "./fluids.js";
import * as chemistry from "./chemistry.js";
import * as colour from "./colour.js";
import * as flocks from "./flocks.js";
import * as terrain from "./terrain.js";
import * as plants from "./plants.js";
import * as snow from "./snow.js";
import * as hemodynamics from "./hemodynamics.js";
import * as neurons from "./neurons.js";
import * as turbid from "./turbid.js";
import * as optics from "./optics.js";
import * as rivers from "./rivers.js";
import * as weather from "./weather.js";
import * as locomotion from "./locomotion.js";
import { circuitClass } from "../simbiguity.js";
import { viewClasses } from "../simbiguity-render.js";

/** Each module with its loader and its from-exports constructor. */
const MODULES = [
  { mod: audio, load: audio.loadAudio, fromExports: audio.audioFromExports },
  { mod: circuits, load: circuits.loadCircuits, fromExports: circuits.circuitsFromExports },
  { mod: circuitsView, load: circuitsView.loadCircuitsView, fromExports: circuitsView.circuitsViewFromExports },
  { mod: house, load: house.loadHouse, fromExports: house.houseFromExports },
  { mod: physics, load: physics.loadPhysics, fromExports: physics.physicsFromExports },
  { mod: render, load: render.loadRender, fromExports: render.renderFromExports },
  { mod: thermal, load: thermal.loadThermal, fromExports: thermal.thermalFromExports },
  { mod: waves, load: waves.loadWaves, fromExports: waves.wavesFromExports },
  { mod: walk, load: walk.loadWalk, fromExports: walk.walkFromExports },
  { mod: fluids, load: fluids.loadFluids, fromExports: fluids.fluidsFromExports },
  { mod: chemistry, load: chemistry.loadChemistry, fromExports: chemistry.chemistryFromExports },
  { mod: colour, load: colour.loadColour, fromExports: colour.colourFromExports },
  { mod: flocks, load: flocks.loadFlocks, fromExports: flocks.flocksFromExports },
  { mod: terrain, load: terrain.loadTerrain, fromExports: terrain.terrainFromExports },
  { mod: plants, load: plants.loadPlants, fromExports: plants.plantsFromExports },
  { mod: snow, load: snow.loadSnow, fromExports: snow.snowFromExports },
  { mod: hemodynamics, load: hemodynamics.loadHemodynamics, fromExports: hemodynamics.hemodynamicsFromExports },
  { mod: neurons, load: neurons.loadNeurons, fromExports: neurons.neuronsFromExports },
  { mod: turbid, load: turbid.loadTurbid, fromExports: turbid.turbidFromExports },
  { mod: optics, load: optics.loadOptics, fromExports: optics.opticsFromExports },
  { mod: rivers, load: rivers.loadRivers, fromExports: rivers.riversFromExports },
  { mod: weather, load: weather.loadWeather, fromExports: weather.weatherFromExports },
  { mod: locomotion, load: locomotion.loadLocomotion, fromExports: locomotion.locomotionFromExports },
];

/** Fake exports for `mod` that report `version` and have every export. */
function fakeExports(mod, version, overrides = {}) {
  const w = { memory: { buffer: new ArrayBuffer(1024) } };
  for (const name of mod.EXPORTS) w[name] = () => 0;
  w[`${mod.ENGINE}_abi_version`] = () => version;
  return Object.assign(w, overrides);
}

/** The smallest valid WebAssembly module: the magic number and version 1, nothing else. */
const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

// every_engine_module_accepts_its_own_version: each module, handed exports
// that speak its own browser API version, returns an API whose bridge reports
// that version — the happy path every page relies on.
test("every_engine_module_accepts_its_own_version", () => {
  for (const { mod, fromExports } of MODULES) {
    const api = fromExports(fakeExports(mod, mod.ABI_VERSION));
    assert.equal(api.bridge.abiVersion, mod.ABI_VERSION, mod.ENGINE);
    assert.equal(api.bridge.engine, mod.ENGINE);
  }
});

// every_engine_module_refuses_another_version: the same check
// wrapper_refuses_an_unsupported_version makes for physics, made for every
// engine: a .wasm from another release is refused before any call.
test("every_engine_module_refuses_another_version", () => {
  for (const { mod, fromExports } of MODULES) {
    assert.throws(() => fromExports(fakeExports(mod, mod.ABI_VERSION + 1)), BridgeVersionError, mod.ENGINE);
  }
});

// every_engine_module_lists_its_version_export: the version export is the
// first thing checked, so each module's export list must name it.
test("every_engine_module_lists_its_version_export", () => {
  for (const { mod } of MODULES) {
    assert.ok(mod.EXPORTS.includes(`${mod.ENGINE}_abi_version`), mod.ENGINE);
  }
});

// every_loader_refuses_a_wasm_that_is_not_a_bridge: a real (empty) .wasm
// module goes through the real instantiate path, and each loader refuses it
// because it has no version export — what happens if a page points a loader
// at the wrong file.
test("every_loader_refuses_a_wasm_that_is_not_a_bridge", async () => {
  for (const { mod, load } of MODULES) {
    await assert.rejects(load(EMPTY_WASM), BridgeVersionError, mod.ENGINE);
  }
});

// instantiate_accepts_bytes_and_compiled_modules: a bridge can be handed over
// as raw bytes or as an already compiled module (a worker receives one).
test("instantiate_accepts_bytes_and_compiled_modules", async () => {
  const fromBytes = await instantiate(EMPTY_WASM);
  const fromModule = await instantiate(new WebAssembly.Module(EMPTY_WASM));
  assert.ok(fromBytes instanceof WebAssembly.Instance);
  assert.ok(fromModule instanceof WebAssembly.Instance);
});

// load_bridge_names_the_file_it_expected: the refusal says which file was
// expected and which export was missing, so the reader knows what to fix.
test("load_bridge_names_the_file_it_expected", async () => {
  await assert.rejects(
    loadBridge(EMPTY_WASM, { engine: "waves", abiVersion: 1, exports: [] }),
    /simbiguity_waves_wasm\.wasm is not a simbiguity waves bridge.*waves_abi_version/,
  );
});

// circuits_module_builds_circuits_through_the_renamed_exports: a Circuit made
// by the circuits module starts by calling circuits_new, the renamed export.
test("circuits_module_builds_circuits_through_the_renamed_exports", () => {
  const { Circuit } = circuits.circuitsFromExports(fakeExports(circuits, 1, { circuits_new: () => 42 }));
  assert.equal(new Circuit().handle, 42);
});

// circuit_class_binds_circuits_to_the_given_exports: circuitClass returns a
// Circuit class whose instances call the exports they were bound to, so two
// circuits bridges on one page never share state.
test("circuit_class_binds_circuits_to_the_given_exports", () => {
  const a = circuitClass(fakeExports(circuits, 1, { circuits_new: () => 7 }));
  const b = circuitClass(fakeExports(circuits, 1, { circuits_new: () => 9 }));
  assert.equal(new a().handle, 7);
  assert.equal(new b().handle, 9);
});

// view_classes_reads_errors_from_the_bridge_it_was_given: viewClasses works
// over either the render or the circuits-view bridge; each names its
// last-error exports after its own engine, and a failed call must surface
// that bridge's message.
test("view_classes_reads_errors_from_the_bridge_it_was_given", () => {
  const message = new TextEncoder().encode("no such circuit");
  const w = fakeExports(circuitsView, 1, {
    circuits_view_new: () => 3,
    circuits_view_mesh_count: () => -2,
    circuits_view_last_error_ptr: () => 16,
    circuits_view_last_error_len: () => message.length,
  });
  new Uint8Array(w.memory.buffer, 16, message.length).set(message);
  const { Circuit3D } = viewClasses(w);
  assert.throws(() => new Circuit3D().meshes(), /no such circuit/);
});

// circuits_view_module_offers_the_3d_circuit_class: the circuits-view module
// hands back the Circuit3D class built over its own exports.
test("circuits_view_module_offers_the_3d_circuit_class", () => {
  const api = circuitsView.circuitsViewFromExports(fakeExports(circuitsView, 1));
  assert.equal(typeof api.Circuit3D, "function");
});

// every_engine_module_imports_its_generated_exports_file: every engine wrapper
// under site/js/engines/ imports EXPORTS from its sibling generated
// <engine>.exports.js file rather than maintaining a hand-sorted copy, and each
// generated exports file carries the xtask header and frozen EXPORTS array.
test("every_engine_module_imports_its_generated_exports_file", () => {
  const enginesDir = path.dirname(fileURLToPath(import.meta.url));
  const files = fs.readdirSync(enginesDir);
  const exportsFiles = files.filter((f) => f.endsWith(".exports.js")).sort();
  assert.ok(exportsFiles.length > 0, "expected generated *.exports.js files");

  for (const exportsFile of exportsFiles) {
    const stem = exportsFile.slice(0, -".exports.js".length);
    const exportsSrc = fs.readFileSync(path.join(enginesDir, exportsFile), "utf8");
    assert.ok(
      exportsSrc.includes("Generated by `cargo run -p xtask -- exports`"),
      `${exportsFile} must carry the generated xtask exports header`,
    );
    assert.ok(
      exportsSrc.includes("export const EXPORTS = Object.freeze(["),
      `${exportsFile} must export a frozen EXPORTS array`,
    );

    const engineFile = `${stem}.js`;
    const engineSrc = fs.readFileSync(path.join(enginesDir, engineFile), "utf8");
    assert.ok(
      engineSrc.includes(`./${exportsFile}`),
      `${engineFile} must import EXPORTS from ./${exportsFile}`,
    );
    assert.ok(
      !engineSrc.includes("export const EXPORTS = Object.freeze(["),
      `${engineFile} must not inline a hand-kept EXPORTS array`,
    );
  }
});
