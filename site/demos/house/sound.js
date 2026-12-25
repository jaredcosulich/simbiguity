// sound.js — Lazy, gesture-gated soundscape controller for the ten-room house demo.

import { loadAudio } from "../../js/engines/audio.js";
import { createSoundscape } from "../../js/simbiguity-soundscape.js";

/**
 * Wires the house demo's Sound button, door-portal synchronisation, and
 * animation-frame audio pump. Does not fetch `simbiguity_audio_wasm.wasm`
 * until `toggle()` is clicked.
 */
export function createHouseSoundController({
  getView,
  getState,
  doc = document,
}) {
  const sound = createSoundscape({
    loadAudio,
    // preload:lazy — fetched only when the user clicks Sound
    audioWasmUrl: new URL("../../pkg/simbiguity_audio_wasm.wasm", import.meta.url),
    getLayout: () => getView().acousticLayout(),
    seed: getState().seed,
    doc,
  });
  let rafId = 0;

  function syncDoors() {
    const view = getView();
    const closed = getState().closed;
    const count = view.doorCount();
    for (let i = 0; i < count; i++) {
      sound.setPortal(i, closed.includes(i) ? 0 : 1);
    }
  }

  function step() {
    if (!sound.isEnabled()) {
      rafId = 0;
      return;
    }
    const p = getView().pose();
    sound.frame({ x: p.x, y: 1.6, z: p.z, yawDeg: p.yaw, grounded: true });
    rafId = requestAnimationFrame(step);
  }

  async function toggle() {
    const active = await sound.toggle();
    if (active) {
      syncDoors();
      if (!rafId) rafId = requestAnimationFrame(step);
    }
    return active;
  }

  function refreshLayout() {
    sound.setLayout(getView().acousticLayout());
  }

  return { toggle, syncDoors, refreshLayout, sound };
}
