// load-physics.js — how the box-drop page loads its physics bridge.
//
// Normally that is just `loadPhysics(url)`. The page also accepts
// `?expect=N` to show what happens when a physics.js from one release meets
// a .wasm from another: it runs the same version check, but as if this
// physics.js spoke version N, so the load is refused with a readable message.

import { checkBridge, instantiate } from "../../js/engines/bridge.js";
import * as physicsModule from "../../js/engines/physics.js";

/**
 * Reads the `expect` query parameter: the browser API version to pretend
 * this page's physics.js speaks. Returns `null` when it is absent or is not
 * a positive whole number, which means "use the real version".
 *
 * @param {string} search a query string such as `location.search` ("?expect=2")
 * @returns {number | null}
 */
export function expectedVersionFromQuery(search) {
  const raw = new URLSearchParams(search).get("expect");
  if (raw === null || raw.trim() === "") return null;
  const n = Number(raw);
  return Number.isInteger(n) && n > 0 ? n : null;
}

/**
 * Loads the physics bridge from `url`. When `search` asks for a version
 * other than the real one, the version check is run against that version
 * first, so a mismatch throws the same `BridgeVersionError` a real
 * mixed-release page would see.
 *
 * @param {string | URL} url where simbiguity_physics_wasm.wasm lives
 * @param {string} search the page's query string
 */
export async function loadPhysicsForPage(url, search) {
  const expect = expectedVersionFromQuery(search);
  if (expect !== null && expect !== physicsModule.ABI_VERSION) {
    const instance = await instantiate(url);
    checkBridge(instance.exports, {
      engine: physicsModule.ENGINE,
      abiVersion: expect,
      exports: physicsModule.EXPORTS,
    });
  }
  return physicsModule.loadPhysics(url);
}
