// Unit tests for site/js/engines/materials.js: finish code resolution, JSON
// buffer reading, catalog index resolution, API methods, and version checks.

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { BridgeError, BridgeVersionError, bridgeFromExports } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  FINISH,
  loadMaterials,
  materialsFromExports,
  readCatalogJson,
  resolveFinishCode,
  resolveMaterialIndex,
} from "./materials.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
const encoder = new TextEncoder();

function makeFakeMaterialsExports(overrides = {}) {
  const mem = new ArrayBuffer(8192);
  const bytes = new Uint8Array(mem);
  const TEXT_PTR = 64;
  const ERR_PTR = 4096;
  let errLen = 0;

  const writeText = (obj) => {
    const encoded = encoder.encode(JSON.stringify(obj));
    bytes.set(encoded, TEXT_PTR);
    return encoded.length;
  };

  const writeError = (msg, code = -2) => {
    const encoded = encoder.encode(msg);
    bytes.set(encoded, ERR_PTR);
    errLen = encoded.length;
    return code;
  };

  const catalog = [
    { index: 0, id: "oak", name: "Oak", phase: "solid", metal: false },
    { index: 1, id: "concrete", name: "Concrete", phase: "solid", metal: false },
  ];

  const bibliography = [
    { key: "et-density", title: "Engineering ToolBox — Densities", locator: "https://example.test/density" },
    { key: "estimate", title: "Author estimate", locator: "internal" },
  ];

  const w = { memory: { buffer: mem } };
  for (const name of EXPORTS) w[name] = () => 0;
  w.materials_abi_version = () => ABI_VERSION;
  w.materials_text_ptr = () => TEXT_PTR;
  w.materials_last_error_ptr = () => ERR_PTR;
  w.materials_last_error_len = () => errLen;
  w.materials_count = () => catalog.length;
  w.materials_list = () => writeText(catalog);
  w.materials_sources = () => writeText(bibliography);
  w.materials_entry = (idx) => {
    if (idx === 0) return writeText({ id: "oak", name: "Oak", mechanics: { density: 700 } });
    if (idx === 1) return writeText({ id: "concrete", name: "Concrete", mechanics: { density: 2300 } });
    return writeError("material index out of range", -2);
  };
  w.materials_entry_sources = (idx) => {
    if (idx === 0) return writeText({ id: "oak", density: "et-density", albedo: "estimate" });
    if (idx === 1) return writeText({ id: "concrete", density: "et-density", albedo: null });
    return writeError("material index out of range", -2);
  };
  w.materials_friction = (a, b) => {
    if (a < 0 || a > 1 || b < 0 || b > 1) return writeError("material index out of range", -2);
    return writeText({ a: catalog[a].id, b: catalog[b].id, static: 0.61, kinetic: 0.46, measured: true });
  };
  w.materials_surface = (idx, finish, wetness) => {
    if (idx < 0 || idx > 1) return writeError("material index out of range", -2);
    if (wetness < 0 || wetness > 1) return writeError("invalid parameter: wetness", -3);
    return writeText({ id: catalog[idx].id, finish, wetness, roughness: 0.35 });
  };

  return { exports: Object.assign(w, overrides), writeText, writeError };
}

describe("resolveFinishCode", () => {
  // Resolves every named finish and default raw to its numeric code, passes numbers through, and rejects unknown names.
  it("resolves known finishes and rejects unknown names", () => {
    assert.equal(resolveFinishCode(), FINISH.raw);
    assert.equal(resolveFinishCode("raw"), 0);
    assert.equal(resolveFinishCode("polished"), 1);
    assert.equal(resolveFinishCode("worn"), 2);
    assert.equal(resolveFinishCode("varnished"), 3);
    assert.equal(resolveFinishCode(2), 2);
    assert.throws(() => resolveFinishCode("matte"), /unknown finish "matte"/);
  });
});

describe("readCatalogJson", () => {
  // Parses JSON written at materials_text_ptr and throws BridgeError on negative status codes.
  it("decodes JSON from the text pointer and raises BridgeError on failure", () => {
    const { exports, writeText, writeError } = makeFakeMaterialsExports();
    const bridge = bridgeFromExports(exports, { engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });
    const len = writeText({ id: "oak", roughness: 0.55 });
    assert.deepEqual(readCatalogJson(bridge, len), { id: "oak", roughness: 0.55 });

    const errCode = writeError("bad material", -2);
    assert.throws(() => readCatalogJson(bridge, errCode), (err) => {
      assert.ok(err instanceof BridgeError);
      assert.match(err.message, /bad material/);
      return true;
    });
  });
});

describe("resolveMaterialIndex", () => {
  // Passes numeric indices directly, resolves string ids from the map, and throws on unknown ids.
  it("resolves numbers and mapped string ids while rejecting unknown ids", () => {
    const map = new Map([
      ["oak", 0],
      ["concrete", 1],
    ]);
    assert.equal(resolveMaterialIndex(1, map), 1);
    assert.equal(resolveMaterialIndex("oak", map), 0);
    assert.throws(() => resolveMaterialIndex("unobtanium", map), /unknown material "unobtanium"/);
  });
});

describe("materialsFromExports and loadMaterials", () => {
  // Caches the catalog list, returns defensive copies, and resolves entries and friction by id or index.
  it("lists, looks up entries, friction, and surfaces by id or index", () => {
    let listCalls = 0;
    const { exports } = makeFakeMaterialsExports();
    const origList = exports.materials_list;
    exports.materials_list = () => {
      listCalls += 1;
      return origList();
    };

    const api = materialsFromExports(exports);
    assert.equal(api.count, 2);

    const first = api.list();
    first.push({ id: "mutated" });
    const second = api.list();
    assert.equal(second.length, 2);
    assert.equal(listCalls, 1);

    assert.equal(api.get("oak").name, "Oak");
    assert.equal(api.get(1).name, "Concrete");
    assert.deepEqual(api.friction("oak", "concrete"), {
      a: "oak",
      b: "concrete",
      static: 0.61,
      kinetic: 0.46,
      measured: true,
    });
    assert.deepEqual(api.surface("oak"), { id: "oak", finish: 0, wetness: 0, roughness: 0.35 });
    assert.deepEqual(api.surface(0, { finish: "varnished", wetness: 0.5 }), {
      id: "oak",
      finish: 3,
      wetness: 0.5,
      roughness: 0.35,
    });
  });

  // Caches bibliography sources with defensive copies and resolves entrySources by id or index.
  it("caches sources and resolves entrySources by id or index", () => {
    let sourceCalls = 0;
    const { exports } = makeFakeMaterialsExports();
    const origSources = exports.materials_sources;
    exports.materials_sources = () => {
      sourceCalls += 1;
      return origSources();
    };

    const api = materialsFromExports(exports);
    const first = api.sources();
    first.push({ key: "mutated" });
    const second = api.sources();
    assert.equal(second.length, 2);
    assert.equal(sourceCalls, 1);

    assert.deepEqual(api.entrySources("oak"), { id: "oak", density: "et-density", albedo: "estimate" });
    assert.deepEqual(api.entrySources(1), { id: "concrete", density: "et-density", albedo: null });
    assert.throws(() => api.entrySources("missing"), /unknown material "missing"/);
    assert.throws(() => api.entrySources(99), BridgeError);
  });

  // Surfaces unknown material ids, invalid finish names, out-of-range indices, and bad wetness cleanly.
  it("throws on unknown ids, bad finishes, and WASM error codes", () => {
    const { exports } = makeFakeMaterialsExports();
    const api = materialsFromExports(exports);
    assert.throws(() => api.get("missing"), /unknown material "missing"/);
    assert.throws(() => api.surface("oak", { finish: "waxed" }), /unknown finish "waxed"/);
    assert.throws(() => api.get(99), BridgeError);
    assert.throws(() => api.surface("oak", { wetness: 2 }), BridgeError);
  });

  // Refuses a mismatched ABI version or a non-bridge WASM module before running any catalog query.
  it("rejects mismatched ABI versions and empty WASM modules", async () => {
    const { exports } = makeFakeMaterialsExports({ materials_abi_version: () => ABI_VERSION + 1 });
    assert.throws(() => materialsFromExports(exports), BridgeVersionError);
    await assert.rejects(loadMaterials(EMPTY_WASM), BridgeVersionError);
  });
});
