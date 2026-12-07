// audio.js — the browser API for simbiguity's room-acoustics bridge.
//
//   import { loadAudio } from "./engines/audio.js";
//   const { acoustics } = await loadAudio("./simbiguity_audio_wasm.wasm");
//
// The `AcousticsBridge` class lives in ../simbiguity-audio.js; this module
// loads and checks the bridge (crates/simbiguity-audio-wasm) and hands it out.

import { AcousticsBridge } from "../simbiguity-audio.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "audio";

/** The browser API version this module speaks (`audio_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_audio_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "audio_abi_version", "audio_contact_drop", "audio_contact_latch", "audio_contact_roll",
  "audio_contact_roll_end", "audio_contact_slide",
  "audio_hear", "audio_heard_ptr", "audio_image_height", "audio_image_ptr",
  "audio_image_width", "audio_impact", "audio_impulse", "audio_last_error_len",
  "audio_last_error_ptr", "audio_material_count", "audio_material_id_len", "audio_material_id_ptr",
  "audio_render_plan", "audio_render_rt60", "audio_reset", "audio_rt60", "audio_sample_rate",
  "audio_samples_ptr", "audio_set_door", "audio_set_listener", "audio_set_room",
  "audio_set_source",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the audio bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadAudio(source) {
  return audioApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function audioFromExports(exports) {
  return audioApi(bridgeFromExports(exports, SPEC));
}

function audioApi(bridge) {
  return { bridge, acoustics: new AcousticsBridge(bridge.exports) };
}
