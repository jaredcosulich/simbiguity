//! Browser JS wrapper, JS tests, changelog, and WASM budget templates for
//! `cargo xtask new-engine`.

use crate::new_engine::EngineSpec;
use crate::new_engine_templates::render;

/// Renders `site/js/engines/<name>.js`.
pub fn site_engine_js(spec: &EngineSpec) -> String {
    render(SITE_ENGINE_JS, spec, "")
}

/// Renders `site/js/engines/<name>.test.js`.
pub fn site_engine_test_js(spec: &EngineSpec) -> String {
    render(SITE_ENGINE_TEST_JS, spec, "")
}

/// Renders `site/integration/<name>-wasm.test.js`.
pub fn site_integration_test_js(spec: &EngineSpec) -> String {
    render(SITE_INTEGRATION_TEST_JS, spec, "")
}

/// Renders `changelog.d/<name>.md`.
pub fn changelog_fragment(spec: &EngineSpec) -> String {
    render(CHANGELOG_FRAGMENT, spec, "")
}

/// Renders `site/pkg-budget/simbiguity_<name>_wasm.txt`.
pub fn pkg_budget_txt(spec: &EngineSpec) -> String {
    render(PKG_BUDGET_TXT, spec, "")
}

const SITE_ENGINE_JS: &str = r#"// {{name}}.js — the browser API for simbiguity's {{title}} bridge.
//
//   const api = await load{{Name}}("./simbiguity_{{name}}_wasm.wasm");
//   const sim = api.create(42);

import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./{{name}}.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "{{name}}";

/** The browser API version this module speaks (`{{name}}_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });
const DECODER = new TextDecoder();

/**
 * Fetches, instantiates and checks the {{name}} bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function load{{Name}}(source) {
  return {{name}}Api(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function {{name}}FromExports(exports) {
  return {{name}}Api(bridgeFromExports(exports, SPEC));
}

function {{name}}Api(bridge) {
  const w = bridge.exports;
  return {
    bridge,
    /** Creates a new starter simulation instance seeded with `seed`. */
    create(seed = 42) {
      const handle = w.{{name}}_new(seed >>> 0);
      return {
        handle,
        step(steps = 1) {
          return w.{{name}}_step(handle, steps >>> 0);
        },
        fingerprint() {
          return w.{{name}}_fingerprint(handle);
        },
        readouts() {
          const len = w.{{name}}_readouts(handle);
          if (len === 0) return null;
          const ptr = w.{{name}}_text_ptr(handle);
          const bytes = new Uint8Array(w.memory.buffer, ptr, len);
          return JSON.parse(DECODER.decode(bytes));
        },
        free() {
          w.{{name}}_free(handle);
        },
      };
    },
  };
}
"#;

const SITE_ENGINE_TEST_JS: &str = r#"import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  load{{Name}},
  {{name}}FromExports,
} from "./{{name}}.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const w = { memory: { buffer: new ArrayBuffer(1024) } };
  for (const name of EXPORTS) w[name] = () => 0;
  w.{{name}}_abi_version = () => version;
  w.{{name}}_new = (seed) => seed + 1;
  w.{{name}}_fingerprint = () => 12345n;
  return Object.assign(w, overrides);
}

describe("{{name}}FromExports", () => {
  // Validates ABI metadata and handle construction over fake bridge exports.
  it("checks ABI contract and constructs a starter handle", () => {
    assert.equal(ENGINE, "{{name}}");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("{{name}}_abi_version"));
    assert.ok(EXPORTS.includes("{{name}}_fingerprint"));

    const api = {{name}}FromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "{{name}}");
    assert.equal(api.bridge.abiVersion, 1);

    const sim = api.create(42);
    assert.equal(sim.handle, 43);
    assert.equal(sim.fingerprint(), 12345n);
    sim.free();
  });

  // Rejects mismatched ABI version with BridgeVersionError before running exports.
  it("refuses an unsupported {{name}} ABI version", () => {
    assert.throws(() => {{name}}FromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("load{{Name}}", () => {
  // Rejects an empty WebAssembly module lacking {{name}}_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a {{name}} bridge", async () => {
    await assert.rejects(load{{Name}}(EMPTY_WASM), BridgeVersionError);
  });
});
"#;

const SITE_INTEGRATION_TEST_JS: &str = r#"import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { load{{Name}} } from "../js/engines/{{name}}.js";

describe("{{name}}_deterministic", () => {
  // Compiled simbiguity_{{name}}_wasm.wasm produces identical fingerprints for equal seeds.
  it("produces bit-identical fingerprints for equal seeds in WebAssembly", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_{{name}}_wasm.wasm", import.meta.url),
    );
    const api = await load{{Name}}(wasmBytes);
    const a = api.create(42);
    const b = api.create(42);
    assert.equal(a.step(20), 0);
    assert.equal(b.step(20), 0);

    const fpA = a.fingerprint();
    const fpB = b.fingerprint();
    assert.notEqual(fpA, 0n);
    assert.equal(fpA, fpB);

    const ro = a.readouts();
    assert.equal(ro.steps, 20);
    assert.equal(typeof ro.positionM, "number");

    a.free();
    b.free();
  });
});
"#;

const CHANGELOG_FRAGMENT: &str = r#"---
section: added
---
- **{{title}} (`simbiguity-{{name}}`, `simbiguity-{{name}}-wasm`, `{{name}}` feature on `simbiguity`, `site/demos/{{name}}/`).** {{blurb}}
"#;

const PKG_BUDGET_TXT: &str = r#"# reason: starter scalar WASM budget for simbiguity-{{name}}-wasm; tighten after the first build
simbiguity_{{name}}_wasm.wasm 60000
# reason: starter SIMD WASM budget for simbiguity-{{name}}-wasm; tighten after the first build
simbiguity_{{name}}_wasm.simd.wasm 60000
"#;
