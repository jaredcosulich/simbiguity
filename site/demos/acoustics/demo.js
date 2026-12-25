// The acoustics demo: a stone hall and a carpeted library joined by a door.
// Walk between them, open the door, drop a book, listen to the clock. Every
// number on the page and every sound parameter comes from the Rust engine;
// this file only wires the components in ./components/ together.

import { loadAudio } from "../../js/engines/audio.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import { stateFromHash, hashFromState } from "./state.js";
import { CLOCK_DB, PREFIX, clockPosition, listenerPosition, roomSpec, walkMax } from "./layout.js";
import { showStartError } from "./components/start-error.js";
import { WalkPanel } from "./components/walk-panel.js";
import { HeardReadouts } from "./components/heard-readouts.js";
import { Rt60Summary } from "./components/rt60-summary.js";
import { BandTable } from "./components/band-table.js";
import { RoomFieldset } from "./components/room-fieldset.js";
import { SoundPlayer } from "./components/sound-player.js";
import { ContactPanel } from "./components/contact-panel.js";

async function main() {
  const { acoustics: audio } = await loadAudio(new URL("../../pkg/simbiguity_audio_wasm.wasm", import.meta.url));
  const state = stateFromHash(location.hash);
  const plan = document.getElementById("plan");
  const sound = new SoundPlayer(audio);
  let heard = null;

  const update = () => {
    state.x = Math.min(state.x, walkMax(state));
    audio.setDoor(state.door === "open" ? 1 : 0);
    audio.setSource(...clockPosition(state), CLOCK_DB);
    audio.setListener(...listenerPosition(state), 0);
    heard = audio.hear();
    audio.renderPlan(plan);
    walk.show(state);
    readouts.show(heard, state.door);
    summary.show();
    table.show(heard);
    history.replaceState(null, "", hashFromState(state) || location.pathname);
  };
  const roomsChanged = () => {
    PREFIX.forEach((p, i) => audio.setRoom(i, roomSpec(state, p)));
    sound.roomsChanged();
    update();
  };

  const walk = new WalkPanel({
    onWalk: (x) => { state.x = x; update(); },
    onDoor: () => { state.door = state.door === "open" ? "closed" : "open"; update(); },
    onClock: () => walk.showTicking(sound.toggleClock(() => heard)),
    onDrop: () => sound.drop(heard),
  });
  const readouts = new HeardReadouts();
  const summary = new Rt60Summary(audio);
  const table = new BandTable(audio);
  for (const p of PREFIX) new RoomFieldset(p, audio.materials(), state, roomsChanged);
  new ContactPanel(audio, (samples, pan) => sound.dry(samples, pan));

  roomsChanged();
  if (document.body?.dataset) document.body.dataset.ready = "true";
  markReadyAfterFirstFrame();
}

main().catch(showStartError);
