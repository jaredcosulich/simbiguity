import assert from "node:assert/strict";
import { test } from "node:test";
import { loadCiphers } from "./ciphers.js";

// Verifies loadCiphers is defined as a function export on the ciphers engine wrapper.
test("loadCiphers is defined", () => {
  assert.equal(typeof loadCiphers, "function");
});
