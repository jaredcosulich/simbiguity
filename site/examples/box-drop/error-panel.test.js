// Tests for the box-drop page's "Could not start" panel, with fake elements.

import assert from "node:assert/strict";
import { test } from "node:test";

import { showLoadError } from "./error-panel.js";

function page() {
  const els = {};
  for (const id of ["error", "error-text", "readouts", "view", "again"]) {
    els[id] = { hidden: id === "error", textContent: "" };
  }
  return els;
}

// error_panel_shows_the_error_name_and_message: a version mismatch arrives as
// a BridgeVersionError; the panel shows its name and its advice verbatim.
test("error_panel_shows_the_error_name_and_message", () => {
  const els = page();
  const err = new Error("download both files from the same release");
  err.name = "BridgeVersionError";
  showLoadError((id) => els[id], err);
  assert.equal(els.error.hidden, false);
  assert.equal(els["error-text"].textContent, "BridgeVersionError: download both files from the same release");
});

// error_panel_hides_the_running_world_parts: with no world there is nothing to
// draw, read out or drop again, so those parts are hidden.
test("error_panel_hides_the_running_world_parts", () => {
  const els = page();
  showLoadError((id) => els[id], new Error("x"));
  assert.equal(els.readouts.hidden, true);
  assert.equal(els.view.hidden, true);
  assert.equal(els.again.hidden, true);
});
