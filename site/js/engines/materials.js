// materials.js — the browser API for simbiguity's cited material catalog.
//
//   const materials = await loadMaterials("./simbiguity_materials_wasm.wasm");
//   const oak = materials.get("oak");
//   const contact = materials.friction("oak", "concrete");
//
// Every value comes from Rust (`crates/simbiguity-materials` through
// `crates/simbiguity-materials-wasm`) as JSON; this module checks the bridge's
// ABI version and wraps lookups by stable material id or catalog index.

import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./materials.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "materials";

/** The browser API version this module speaks (`materials_abi_version`). */
export const ABI_VERSION = 1;

/** Surface finish codes accepted by `materials_surface` and `surface()`. */
export const FINISH = Object.freeze({
  raw: 0,
  polished: 1,
  worn: 2,
  varnished: 3,
});

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the material catalog bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 * @param {{ simd?: boolean }} [options]
 */
export async function loadMaterials(source, options) {
  return materialsApi(await loadBridge(source, SPEC, options));
}

/** The same API over exports you instantiated yourself. */
export function materialsFromExports(exports) {
  return materialsApi(bridgeFromExports(exports, SPEC));
}

/** Resolves a finish name (`FINISH`) or numeric code to its WASM finish code. */
export function resolveFinishCode(finish = "raw") {
  if (typeof finish === "number") return finish;
  const code = FINISH[finish];
  if (code === undefined) {
    throw new Error(`unknown finish "${finish}"; try one of: ${Object.keys(FINISH).join(", ")}`);
  }
  return code;
}

/**
 * Checks a bridge text-producing call's byte length and parses its UTF-8 JSON
 * payload from `materials_text_ptr()`.
 */
export function readCatalogJson(bridge, len) {
  const n = bridge.check(len);
  return JSON.parse(bridge.string(bridge.exports.materials_text_ptr(), n));
}

/**
 * Resolves a numeric catalog index directly, or looks up a stable string id
 * in `idMap`, throwing a clear error if no entry matches.
 */
export function resolveMaterialIndex(idOrIndex, idMap) {
  if (typeof idOrIndex === "number") return idOrIndex;
  const idx = idMap.get(idOrIndex);
  if (idx === undefined) {
    throw new Error(`unknown material "${idOrIndex}"`);
  }
  return idx;
}

function materialsApi(bridge) {
  const w = bridge.exports;

  let indexCache = null;
  let idMap = null;
  let sourcesCache = null;

  const ensureIndex = () => {
    if (indexCache !== null) return indexCache;
    const raw = readCatalogJson(bridge, w.materials_list());
    indexCache = Array.isArray(raw) ? raw : [];
    idMap = new Map(indexCache.map((item) => [item.id, item.index]));
    return indexCache;
  };

  const ensureSources = () => {
    if (sourcesCache !== null) return sourcesCache;
    const raw = readCatalogJson(bridge, w.materials_sources());
    sourcesCache = Array.isArray(raw) ? raw : [];
    return sourcesCache;
  };

  const indexOf = (idOrIndex) => {
    if (typeof idOrIndex === "number") return idOrIndex;
    ensureIndex();
    return resolveMaterialIndex(idOrIndex, idMap);
  };

  return {
    bridge,

    /** Number of entries in the material catalog. */
    get count() {
      return w.materials_count();
    },

    /** Summary list of every catalog material (`{ index, id, name, phase, metal }`). */
    list() {
      return ensureIndex().slice();
    },

    /** Full citation bibliography (`{ key, title, locator }`) referenced by the catalog. */
    sources() {
      return ensureSources().slice();
    },

    /** Full catalog properties (look, mechanics, heat, sound) for a material id or index. */
    get(idOrIndex) {
      return readCatalogJson(bridge, w.materials_entry(indexOf(idOrIndex)));
    },

    /** Per-property citation source keys for a material id or index. */
    entrySources(idOrIndex) {
      return readCatalogJson(bridge, w.materials_entry_sources(indexOf(idOrIndex)));
    },

    /** Dry static and kinetic friction between two catalog materials (ids or indices). */
    friction(a, b) {
      return readCatalogJson(bridge, w.materials_friction(indexOf(a), indexOf(b)));
    },

    /**
     * Evaluates a material's surface with a `finish` (`"raw" | "polished" |
     * "worn" | "varnished"`) and `wetness` (`0..=1`).
     */
    surface(idOrIndex, { finish = "raw", wetness = 0 } = {}) {
      return readCatalogJson(
        bridge,
        w.materials_surface(indexOf(idOrIndex), resolveFinishCode(finish), wetness),
      );
    },
  };
}
