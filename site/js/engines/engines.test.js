// Tests that every engine module wraps its bridge the same way. Each module
// is handed fake exports (plain functions over an ArrayBuffer), or a real but
// empty .wasm module, so these run in node without building any engine.

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

import { BridgeVersionError, instantiate, loadBridge } from "./bridge.js";
import * as audio from "./audio.js";
import * as chemistry from "./chemistry.js";
import * as circuits from "./circuits.js";
import * as circuitsView from "./circuits-view.js";
import * as waves from "./waves.js";
import { circuitClass } from "../simbiguity.js";
import { viewClasses } from "../simbiguity-render.js";

/** Dynamically discovers every engine module paired with a generated *.exports.js file. */
const ENGINES_DIR = path.dirname(fileURLToPath(import.meta.url));
const ENGINE_STEMS = fs
  .readdirSync(ENGINES_DIR)
  .filter((f) => f.endsWith(".exports.js"))
  .map((f) => f.slice(0, -".exports.js".length))
  .sort();

const MODULES = await Promise.all(
  ENGINE_STEMS.map(async (stem) => {
    const mod = await import(pathToFileURL(path.join(ENGINES_DIR, `${stem}.js`)).href);
    const loadKey = Object.keys(mod).find((k) => k.startsWith("load") && typeof mod[k] === "function");
    const fromKey = Object.keys(mod).find((k) => k.endsWith("FromExports") && typeof mod[k] === "function");
    return { stem, mod, loadKey, fromKey, load: mod[loadKey], fromExports: mod[fromKey] };
  }),
);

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

// every_engine_module_exports_standard_contract: every generated engine module
// under site/js/engines/ exposes ENGINE, ABI_VERSION, EXPORTS, load*, and
// *FromExports so external callers and demos see one uniform interface.
test("every_engine_module_exports_standard_contract", () => {
  assert.ok(MODULES.length >= 52, `expected at least 52 engine modules, found ${MODULES.length}`);
  for (const { stem, mod, loadKey, fromKey } of MODULES) {
    assert.equal(typeof mod.ENGINE, "string", `${stem} must export ENGINE`);
    assert.equal(typeof mod.ABI_VERSION, "number", `${stem} must export ABI_VERSION`);
    assert.ok(Array.isArray(mod.EXPORTS), `${stem} must export EXPORTS`);
    assert.ok(loadKey, `${stem} must export a load* function`);
    assert.ok(fromKey, `${stem} must export a *FromExports function`);
  }
});

// upgraded_engine_wrappers_reexport_companion_symbols: demos migrating off
// legacy bridge files import errors and constants straight from site/js/engines/.
test("upgraded_engine_wrappers_reexport_companion_symbols", () => {
  assert.equal(typeof circuits.IssueKind, "object");
  assert.equal(typeof circuits.SimbiguityError, "function");
  assert.equal(typeof circuitsView.Pick, "object");
  assert.equal(typeof circuitsView.READOUT_COUNT, "number");
  assert.equal(typeof circuitsView.readoutsFromArray, "function");
  assert.ok(Array.isArray(audio.BANDS_HZ));
  assert.equal(typeof audio.AudioBridgeError, "function");
  assert.equal(typeof chemistry.CHARTS, "object");
  assert.equal(typeof chemistry.FLAME_CHARTS, "object");
  assert.equal(typeof waves.play, "function");
  assert.equal(typeof waves.WavesError, "function");
});

// retired_legacy_loaders_are_removed: loadCircuits on simbiguity.js,
// loadCircuit3D on simbiguity-render.js, and loadPhysics on demos/physics/physics.js
// are retired so demos cannot accidentally bypass version checks.
test("retired_legacy_loaders_are_removed", async () => {
  const simbiguity = await import("../simbiguity.js");
  const simbiguityRender = await import("../simbiguity-render.js");
  const physicsDemo = await import("../../demos/physics/physics.js");
  assert.equal(simbiguity.loadCircuits, undefined);
  assert.equal(simbiguityRender.loadCircuit3D, undefined);
  assert.equal(physicsDemo.loadPhysics, undefined);
});

function findLegacyDemoLoaders(demosDir) {
  const offenders = [];
  const walkDir = (dir) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) {
        walkDir(full);
      } else if (entry.name.endsWith(".js") && !entry.name.endsWith(".test.js")) {
        const src = fs.readFileSync(full, "utf8");
        if (/\bWebAssembly\.instantiate/.test(src)) {
          offenders.push(`${path.relative(demosDir, full)}: raw WebAssembly.instantiate`);
        }
        const legacyLoaderImport =
          /import\s*\{[^}]*\bload[A-Z]\w*[^}]*\}\s*from\s*["'][^"']*(?:simbiguity(?:-[\w-]+)?|-bridge)\.js["']/;
        if (legacyLoaderImport.test(src)) {
          offenders.push(`${path.relative(demosDir, full)}: legacy bridge loader import`);
        }
      }
    }
  };
  walkDir(demosDir);
  return offenders;
}

// zero_demos_use_legacy_loaders_or_raw_wasm_instantiate: every demo source file
// under site/demos/ loads bridges via site/js/engines/*.js instead of legacy
// unversioned loaders or raw WebAssembly.instantiate calls.
test("zero_demos_use_legacy_loaders_or_raw_wasm_instantiate", () => {
  const demosDir = path.resolve(ENGINES_DIR, "../../demos");
  assert.deepEqual(findLegacyDemoLoaders(demosDir), []);
});
