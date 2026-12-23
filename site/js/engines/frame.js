// frame.js — the browser API for simbiguity's shared 3D frame-encoder module.
//
//   const frameHost = await loadFrameHost("./simbiguity_frame_wasm.wasm");
//   const handle = frameHost.create();
//   frameHost.apply(handle, wireBytes);
//   const words = frameHost.encode(handle, width, height);
//
// Pure copy-only bridge: all scene mirroring and command-buffer encoding live
// in Rust (`simbiguity-frame-wasm`).

import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./frame.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "frame";

/** The browser API version this module speaks (`frame_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the shared frame-encoder bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 * @param {{ simd?: boolean }} [options]
 */
export async function loadFrameHost(source, options) {
  return frameHostApi(await loadBridge(source, SPEC, options));
}

/** The same API over exports you instantiated yourself. */
export function frameHostFromExports(exports) {
  return frameHostApi(bridgeFromExports(exports, SPEC));
}

function frameHostApi(bridge) {
  const w = bridge.exports;
  return {
    bridge,
    /** Allocates a host-side scene mirror and frame encoder handle. */
    create() {
      const handle = w.frame_new();
      if (handle === 0) throw new Error(bridge.lastError());
      return handle;
    },
    /** Copies `bytes` (scene wire frame) into frame-module memory and applies it. */
    apply(handle, bytes) {
      const len = bytes.byteLength;
      const ptr = w.frame_input_ptr(handle, len);
      if (ptr === 0 && len > 0) throw new Error(bridge.lastError());
      if (len > 0) {
        new Uint8Array(w.memory.buffer, ptr, len).set(bytes);
      }
      return bridge.check(w.frame_apply(handle, len));
    },
    /** Encodes one frame at `width × height` and returns copied draw-command words. */
    encode(handle, width, height) {
      const words = bridge.check(w.frame_encode(handle, width, height));
      return new Uint32Array(w.memory.buffer, w.frame_commands_ptr(handle), words).slice();
    },
    /** Releases a handle created by `create()`. */
    free(handle) {
      if (handle) w.frame_free(handle);
    },
  };
}
