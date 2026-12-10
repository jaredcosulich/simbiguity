import assert from "node:assert/strict";
import { test } from "node:test";
import { loadCiphers } from "./ciphers.js";

test("loadCiphers is defined", () => {
  assert.equal(typeof loadCiphers, "function");
});
