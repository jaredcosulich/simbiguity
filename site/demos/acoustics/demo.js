// The acoustics demo: ten rooms and eleven doorways converted directly from
// the whole-house plan (simbiguity-house-wasm). Walk between rooms, open or
// shut the doors, listen to real simulation sources (pendulum clock escapement
// from simbiguity-physics, plucked strings and organ pipes from simbiguity-waves,
// and rigid-body book drops from simbiguity-physics) routed through the house's
// room acoustics. Every number on the page and every sound parameter comes from
// the Rust engines; this file only wires the components together.

import { loadAudio } from "../../js/engines/audio.js";
import { loadHouse } from "../../js/engines/house.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import { stateFromHash, hashFromState } from "./state.js";
import {
  FEATURED_ROOMS,
  PREFIX,
  clockPosition,
  listenerPosition,
  loadHousePlan,
  roomSpec,
  walkMax,
} from "./layout.js";
import { materialLabel } from "./format.js";
import { createSimSources } from "./sim-sources.js";
import {
  SOURCE_PRESETS,
  formatClockReadout,
  formatDropReadout,
  formatWaveReadout,
} from "./source-presets.js";
import { showStartError } from "./components/start-error.js";
import { WalkPanel } from "./components/walk-panel.js";
import { HeardReadouts } from "./components/heard-readouts.js";
import { Rt60Summary } from "./components/rt60-summary.js";
import { BandTable } from "./components/band-table.js";
import { RoomFieldset } from "./components/room-fieldset.js";
import { SoundPlayer } from "./components/sound-player.js";
import { ContactPanel } from "./components/contact-panel.js";

function listenerFloorLabel(state, roomIndex) {
  if (roomIndex === FEATURED_ROOMS[0]) return materialLabel(state.hallFloor);
  if (roomIndex === FEATURED_ROOMS[1]) return materialLabel(state.libFloor);
  return "oak";
}

async function main() {
  const [{ acoustics: audio }, { House }] = await Promise.all([
    loadAudio(new URL("../../pkg/simbiguity_audio_wasm.wasm", import.meta.url)),
    loadHouse(new URL("../../pkg/simbiguity_house_wasm.wasm", import.meta.url)),
  ]);
  const planCounts = loadHousePlan(audio, House);

  const state = stateFromHash(location.hash);
  const plan = document.getElementById("plan");
  const sound = new SoundPlayer(audio);
  const simSources = createSimSources();
  let heard = null;

  const update = () => {
    const preset = SOURCE_PRESETS[state.source] ?? SOURCE_PRESETS.clock;
    state.x = Math.min(state.x, walkMax(state));
    audio.setDoor(state.door === "open" ? 1 : 0);
    audio.setSource(...clockPosition(state), preset.powerDb);
    audio.setListener(...listenerPosition(state), 0);
    heard = audio.hear();
    audio.renderPlan(plan);
    walk.show(state, sound.isClockRunning());
    readouts.show(heard, state.door, planCounts);
    summary.show();
    table.show(heard);
    history.replaceState(null, "", hashFromState(state) || location.pathname);
  };
  const roomsChanged = () => {
    PREFIX.forEach((p, i) => audio.setRoom(FEATURED_ROOMS[i], roomSpec(state, p)));
    sound.roomsChanged();
    update();
  };

  const prepareActiveSource = async (playAudio = false) => {
    const preset = SOURCE_PRESETS[state.source] ?? SOURCE_PRESETS.clock;
    if (preset.id === "clock") {
      if (playAudio) {
        const running = await sound.togglePhysicsClock(
          () => heard,
          simSources,
          (clockState) => readouts.showSimSource(formatClockReadout(clockState)),
        );
        walk.showTicking(running);
      } else if (state.clock) {
        const clockState = await simSources.probeClock();
        readouts.showSimSource(formatClockReadout(clockState));
      } else {
        readouts.showSimSource("Pendulum escapement (simbiguity-physics · click Start to run)");
      }
      return;
    }
    sound.stopClock();
    walk.showTicking(false);
    const wave = await simSources.synthesizeWave(preset.id);
    readouts.showSimSource(formatWaveReadout(wave));
    if (playAudio) {
      sound.playSpatial(wave.samples, heard, preset.gainScale);
    }
  };

  const triggerBookDrop = async (playAudio = true) => {
    const dropResult = await simSources.simulateDrop();
    readouts.showSimDrop(formatDropReadout(dropResult, listenerFloorLabel(state, heard.room)));
    if (playAudio) {
      sound.drop(heard, dropResult);
    }
  };

  const walk = new WalkPanel({
    onWalk: (x, row) => {
      state.x = x;
      if (row === 0 || row === 1) state.row = row;
      update();
    },
    onRow: () => {
      state.row = state.row === 1 ? 0 : 1;
      update();
    },
    onDoor: () => { state.door = state.door === "open" ? "closed" : "open"; update(); },
    onSource: (source) => {
      state.source = source;
      if (source !== "clock") sound.stopClock();
      update();
      void prepareActiveSource(false).catch(showStartError);
    },
    onClock: () => { void prepareActiveSource(true).catch(showStartError); },
    onDrop: () => { void triggerBookDrop(true).catch(showStartError); },
  });
  const readouts = new HeardReadouts();
  const summary = new Rt60Summary(audio);
  const table = new BandTable(audio);
  for (const p of PREFIX) new RoomFieldset(p, audio.materials(), state, roomsChanged);
  new ContactPanel(audio, (samples, pan) => sound.dry(samples, pan));

  roomsChanged();
  readouts.showSimDrop("Click Drop a book to run rigid-body contact impulses (simbiguity-physics)");
  await prepareActiveSource(false);
  if (state.drop) {
    await triggerBookDrop(false);
  }
  if (document.body?.dataset) document.body.dataset.ready = "true";
  markReadyAfterFirstFrame();
}

main().catch(showStartError);
