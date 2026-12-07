// Tests for how the box-drop page reads its `?expect=N` override.

import assert from "node:assert/strict";
import { test } from "node:test";

import { BridgeVersionError } from "../../js/engines/bridge.js";
import { expectedVersionFromQuery, loadPhysicsForPage } from "./load-physics.js";

/** The smallest valid WebAssembly module: no exports at all. */
const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

// load_physics_for_page_refuses_a_wasm_that_is_not_a_bridge: through the real
// instantiate path, a .wasm with no physics_abi_version is refused at load,
// with or without the ?expect override.
test("load_physics_for_page_refuses_a_wasm_that_is_not_a_bridge", async () => {
  await assert.rejects(loadPhysicsForPage(EMPTY_WASM, ""), BridgeVersionError);
  await assert.rejects(loadPhysicsForPage(EMPTY_WASM, "?expect=2"), BridgeVersionError);
});

// expect_query_reads_the_version: `?expect=2` asks the page to act as if its
// physics.js spoke version 2, which forces the mismatch the example shows.
test("expect_query_reads_the_version", () => {
  assert.equal(expectedVersionFromQuery("?expect=2"), 2);
});

// expect_query_absent_means_real_version: a plain page load uses the real
// version, signalled by null.
test("expect_query_absent_means_real_version", () => {
  assert.equal(expectedVersionFromQuery(""), null);
  assert.equal(expectedVersionFromQuery("?other=1"), null);
});

// expect_query_ignores_nonsense: a version must be a positive whole number;
// anything else is ignored rather than turned into a confusing check.
test("expect_query_ignores_nonsense", () => {
  for (const q of ["?expect=", "?expect=abc", "?expect=0", "?expect=-1", "?expect=1.5"]) {
    assert.equal(expectedVersionFromQuery(q), null, q);
  }
});

// expect_query_works_beside_other_parameters: other parameters do not hide it.
test("expect_query_works_beside_other_parameters", () => {
  assert.equal(expectedVersionFromQuery("?debug=1&expect=7"), 7);
});
