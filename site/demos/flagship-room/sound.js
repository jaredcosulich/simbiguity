// sound.js — Lazy, gesture-gated soundscape controller for the flagship room demo.

import { loadAudio } from "../../js/engines/audio.js";
import { createSoundscape } from "../../js/simbiguity-soundscape.js";

/**
 * Wires the flagship room's Sound button and animation-frame audio pump.
 * Does not fetch `simbiguity_audio_wasm.wasm` until `toggle()` is clicked.
 */
export function createFlagshipSoundController({
  getView,
  getSeed,
  isBreezeActive,
  doc = document,
}) {
  const sound = createSoundscape({
    loadAudio,
    // preload:lazy — fetched only when the user clicks Sound
    audioWasmUrl: new URL("../../pkg/simbiguity_audio_wasm.wasm", import.meta.url),
    getLayout: () => getView().acousticLayout(),
    seed: getSeed(),
    doc,
  });
  let rafId = 0;

  function step() {
    if (!sound.isEnabled()) {
      rafId = 0;
      return;
    }
    const r = getView().readouts?.();
    if (r?.eye) {
      sound.frame({
        x: r.eye.x,
        y: r.eye.y,
        z: r.eye.z,
        yawDeg: r.yawDeg,
        grounded: true,
        curtainSpeed: isBreezeActive() ? (r.curtainSpeed ?? 0) : 0,
      });
    }
    rafId = requestAnimationFrame(step);
  }

  async function toggle() {
    const active = await sound.toggle();
    if (active && !rafId) rafId = requestAnimationFrame(step);
    return active;
  }

  function refreshLayout() {
    const layout = getView()?.acousticLayout?.();
    if (layout) sound.setLayout(layout);
  }

  return { toggle, refreshLayout, sound };
}
