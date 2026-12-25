// sound.js — Lazy, gesture-gated soundscape controller for the walk demo.

import { loadAudio } from "../../js/engines/audio.js";
import { createSoundscape } from "../../js/simbiguity-soundscape.js";

/**
 * Wires the walk demo's Sound button and returns the `onSoundFrame` callback
 * passed into `createWalkLoop`. Does not fetch `simbiguity_audio_wasm.wasm`
 * until the Sound button is clicked.
 */
export function bindWalkSound({ walk, doc = document, canvas }) {
  const sound = createSoundscape({
    loadAudio,
    // preload:lazy — fetched only when the user clicks Sound
    audioWasmUrl: new URL("../../pkg/simbiguity_audio_wasm.wasm", import.meta.url),
    getLayout: () => walk.acousticLayout(),
    seed: 1,
    doc,
  });
  const soundBtn = doc.getElementById("sound");
  soundBtn?.addEventListener("click", () => {
    void sound.toggle().then((active) => {
      soundBtn.setAttribute("aria-pressed", String(active));
    });
    canvas?.focus?.();
  });

  function onSoundFrame(r, dt) {
    if (sound.isEnabled()) {
      sound.frame({ x: r.x, y: r.y + 1.6, z: r.z, yawDeg: r.yaw, grounded: r.grounded }, dt);
    }
  }

  return { sound, onSoundFrame };
}
