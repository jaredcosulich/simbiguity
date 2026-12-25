// fluids.js — the browser API for simbiguity's fluids engine bridge.
//
//   const { fluids } = await loadFluids("./simbiguity_fluids_wasm.wasm");
//
// (loadFluids is exported below; site/demos/fluids/demo.js imports it.)
//
// The `Fluids` class (smoke rooms and the stir tank) lives in
// ../simbiguity-fluids.js; this module loads and checks the bridge
// (crates/simbiguity-fluids-wasm) and hands it out.

import { Fluids } from "../simbiguity-fluids.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./fluids.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "fluids";

/** The browser API version this module speaks (`fluids_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the fluids bridge. When `options.worker` is
 * true and Web Workers are supported, spawns a dedicated `fluids` simulation
 * worker off the main thread while preserving the main-thread fallback.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 * @param {{ simd?: boolean, worker?: boolean, workerInstance?: object }} [options]
 */
export async function loadFluids(source, options = {}) {
  const bridge = await loadBridge(source, SPEC, {
    ...options,
    adapter: options?.worker ? "fluids" : undefined,
  });
  if (bridge.isWorker) {
    return {
      bridge,
      fluids: null,
      isWorker: true,
      worker: bridge.client,
      threads: bridge.threads ?? 1,
      isThreaded: Boolean(bridge.isThreaded),
      mtReason: bridge.mtReason ?? null,
    };
  }
  return {
    ...fluidsApi(bridge),
    isWorker: false,
    worker: null,
    threads: 1,
    isThreaded: false,
    mtReason: null,
  };
}

/** The same API over exports you instantiated yourself. */
export function fluidsFromExports(exports) {
  return fluidsApi(bridgeFromExports(exports, SPEC));
}

function fluidsApi(bridge) {
  return { bridge, fluids: new Fluids(bridge.exports) };
}
