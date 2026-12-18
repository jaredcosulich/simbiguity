// audio.js — the browser API for simbiguity's room-acoustics bridge.
//
//   const { acoustics } = await loadAudio("./simbiguity_audio_wasm.wasm");
//
// The `AcousticsBridge` class lives in ../simbiguity-audio.js; this module
// loads and checks the bridge (crates/simbiguity-audio-wasm) and hands it out.

import { AcousticsBridge, AudioBridgeError, BANDS_HZ } from "../simbiguity-audio.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./audio.exports.js";

export { AudioBridgeError, BANDS_HZ, EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "audio";

/** The browser API version this module speaks (`audio_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the audio bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 * @param {{ simd?: boolean }} [options]
 */
export async function loadAudio(source, options) {
  return audioApi(await loadBridge(source, SPEC, options));
}

/** The same API over exports you instantiated yourself. */
export function audioFromExports(exports) {
  return audioApi(bridgeFromExports(exports, SPEC));
}

function audioApi(bridge) {
  return { bridge, acoustics: new AcousticsBridge(bridge.exports) };
}
