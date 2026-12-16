// High-level WASM size & symbol analyzer composing parse.js and symbols.js.

import fs from "node:fs";
import { parseWasmSections } from "./parse.js";
import {
  classifyCategory,
  classifyCrate,
  demangleRustSymbol,
  groupGenericStems,
} from "./symbols.js";

/** Analyze raw WASM bytes into sections, crates, functions, categories, and generic duplicates. */
export function analyzeWasmBytes(bytes) {
  const { totalBytes, sections, importedFunctions, names, bodies } =
    parseWasmSections(bytes);

  const functions = [];
  const crateTotals = new Map();
  const categories = {
    fmt: 0,
    float_fmt: 0,
    panic: 0,
    alloc: 0,
    render: 0,
    materials: 0,
    other: 0,
  };
  let totalBodySize = 0;
  let namedCount = 0;

  for (let i = 0; i < bodies.length; i++) {
    const size = bodies[i][1] - bodies[i][0];
    totalBodySize += size;
    const rawName = names.get(i + importedFunctions);
    let name;
    if (rawName) {
      namedCount++;
      name = demangleRustSymbol(rawName);
    } else {
      name = `<unknown_${i}>`;
    }
    const crate = classifyCrate(name);
    const category = classifyCategory(name);

    functions.push({ index: i + importedFunctions, name, rawName: rawName || null, crate, category, size });
    crateTotals.set(crate, (crateTotals.get(crate) || 0) + size);
    categories[category] = (categories[category] || 0) + size;
  }

  functions.sort((a, b) => b.size - a.size);
  const crates = Array.from(crateTotals.entries())
    .map(([crate, bytes]) => ({ crate, bytes }))
    .sort((a, b) => b.bytes - a.bytes);
  const genericDuplicates = groupGenericStems(functions);
  const genericExtraBytes = genericDuplicates.reduce((sum, g) => sum + g.extraBytes, 0);

  return {
    totalBytes,
    sections,
    totalBodySize,
    bodyCount: bodies.length,
    namedCount,
    crates,
    functions,
    categories,
    genericDuplicates,
    genericExtraBytes,
  };
}

/** Read a WASM file from disk and run `analyzeWasmBytes`. */
export function analyzeWasmFile(filePath) {
  const bytes = fs.readFileSync(filePath);
  return analyzeWasmBytes(bytes);
}

/**
 * Inspect an analyzed WASM module and return human-readable flags for code
 * that the bridge's demo likely does not need (unused renderer passes, fmt/panic
 * machinery, heavy generic duplication, large data tables).
 */
export function detectUnusedCodeFlags(fileName, analysis) {
  const flags = [];
  const crateMap = new Map(analysis.crates.map((c) => [c.crate, c.bytes]));
  const fnNames = analysis.functions.map((f) => f.name);

  const is2DPlotOnly =
    fileName.includes("_circuits_wasm") ||
    fileName.includes("_thermal_wasm") ||
    fileName.includes("_chemistry_wasm") ||
    fileName.includes("_colour_wasm") ||
    fileName.includes("_audio_wasm") ||
    fileName.includes("_life_wasm") ||
    fileName.includes("_bioelectric_wasm") ||
    fileName.includes("_hemodynamics_wasm") ||
    fileName.includes("_signals_wasm") ||
    fileName.includes("_neurons_wasm") ||
    fileName.includes("_perception_wasm") ||
    fileName.includes("_rhythms_wasm") ||
    fileName.includes("_learn_wasm") ||
    fileName.includes("_turbid_wasm") ||
    fileName.includes("_sky_wasm") ||
    fileName.includes("_ciphers_wasm");

  const renderBytes = crateMap.get("simbiguity_render") || 0;
  if (is2DPlotOnly && renderBytes > 0) {
    flags.push(`2D/plot bridge links simbiguity_render (${renderBytes} B)`);
  }

  // Flag 3D bridges that link unused render passes (clouds, clipmap terrain, GI probes, SSS)
  if (!is2DPlotOnly && renderBytes > 20000) {
    const unusedPasses = [];
    if (
      !fileName.includes("_render_wasm") &&
      fnNames.some((n) => n.includes("clouds") || n.includes("Cloud"))
    ) {
      unusedPasses.push("volumetric clouds");
    }
    if (
      !fileName.includes("_render_wasm") &&
      !fileName.includes("_terrain_wasm") &&
      fnNames.some((n) => n.includes("clipmap") || n.includes("impostor"))
    ) {
      unusedPasses.push("outdoor clipmap/impostors");
    }
    if (
      !fileName.includes("_render_wasm") &&
      fnNames.some((n) => n.includes("irradiance") || n.includes("probe"))
    ) {
      unusedPasses.push("GI irradiance probes");
    }
    if (unusedPasses.length > 0) {
      flags.push(`links shared render passes (${unusedPasses.join(", ")})`);
    }
  }

  const fmtAndPanic =
    (analysis.categories.fmt || 0) +
    (analysis.categories.float_fmt || 0) +
    (analysis.categories.panic || 0);
  if (fmtAndPanic >= 4000) {
    flags.push(
      `core::fmt/float/panic machinery (${fmtAndPanic} B: fmt=${analysis.categories.fmt}, float=${analysis.categories.float_fmt}, panic=${analysis.categories.panic})`,
    );
  }

  if (analysis.genericExtraBytes >= 8000) {
    flags.push(`repeated generic monomorphizations (~${analysis.genericExtraBytes} B extra)`);
  }

  const dataBytes = analysis.sections.data || 0;
  if (dataBytes >= 25000) {
    flags.push(`large static data section (${dataBytes} B)`);
  }

  return flags;
}
