import { describe, it, beforeEach } from "node:test";
import assert from "node:assert/strict";

import { DEFAULTS } from "../state.js";
import { showStartError } from "./start-error.js";
import { RangeControl } from "./range-control.js";
import { MaterialSelect } from "./material-select.js";
import { RoomFieldset } from "./room-fieldset.js";
import { HeardReadouts } from "./heard-readouts.js";
import { WalkPanel } from "./walk-panel.js";
import { Rt60Summary } from "./rt60-summary.js";
import { BandTable } from "./band-table.js";
import { SoundPlayer, REVERB_SEEDS } from "./sound-player.js";
import { ContactPanel, DROP_HEIGHT, GRAIN_SEED, SLIDE_SPEED, panFor, restingPlace } from "./contact-panel.js";

/** One fake element: just the properties and methods the components touch. */
function fakeElement(tag = "div") {
  return {
    tag,
    value: "",
    max: "",
    textContent: "",
    hidden: true,
    options: [],
    children: [],
    add(option) { this.options.push(option); },
    append(child) { this.children.push(child); },
    replaceChildren(...kids) { this.children = kids; },
  };
}

/** A fake document: every id gets its own element on first lookup. */
function fakeDocument() {
  const ids = {};
  return {
    ids,
    getElementById: (id) => (ids[id] ??= fakeElement()),
    createElement: (tag) => fakeElement(tag),
  };
}

/** The bridge's answer for a listener in the library room 3 with the doors shut. */
const HEARD = { room: 3, broadbandDb: 21.63, direct: 0.256, pan: -0.5, cutoffHz: 707.1, levels: [30, 28, 25, 20, 15, 10] };

/** A fake bridge that records what is asked of it. */
function fakeAudio() {
  const log = [];
  return {
    log,
    materials: () => ["brick", "wool-carpet"],
    roomCount: () => 10,
    rt60: (room, band, eyring = false) => (room === 0 ? 4.5 : 1.56) - band * 0.1 - (eyring ? 0.2 : 0),
    renderRt60: (canvas) => { log.push(["renderRt60", canvas]); return 5; },
    sampleRate: () => 44100,
    impulse: (room, seed) => { log.push(["impulse", room, seed]); return new Float32Array(2); },
    impact: (room, mass, height) => { log.push(["impact", room, mass, height]); return new Float32Array(2); },
  };
}

let doc;
beforeEach(() => {
  doc = fakeDocument();
  globalThis.document = doc;
  globalThis.Option = function (text, value) { return { text, value }; };
});

describe("showStartError", () => {
  // If the engine cannot load, the hidden box at the top says why.
  it("reveals the start-error box with the reason", () => {
    showStartError(new Error("fetch failed"));
    assert.equal(doc.ids["start-error"].hidden, false);
    assert.match(doc.ids["start-error"].textContent, /could not start: fetch failed/);
  });
});

describe("RangeControl", () => {
  // The slider starts at its value with the readout written beside it, and
  // moving it rewrites the readout and reports the new number.
  it("writes its readout and reports changes", () => {
    const seen = [];
    new RangeControl("hallLength", 10, (v) => `${v} m`, (v) => seen.push(v));
    assert.equal(doc.ids.hallLength.value, "10");
    assert.equal(doc.ids["hallLength-out"].textContent, "10 m");
    doc.ids.hallLength.oninput({ target: { value: "12.5" } });
    assert.deepEqual(seen, [12.5]);
    assert.equal(doc.ids["hallLength-out"].textContent, "12.5 m");
  });
});

describe("MaterialSelect", () => {
  // The picker lists every material with readable labels, shows the
  // starting one, and reports the id picked.
  it("lists materials and reports the pick", () => {
    const seen = [];
    new MaterialSelect("libFloor", ["brick", "wool-carpet"], "wool-carpet", (id) => seen.push(id));
    assert.deepEqual(doc.ids.libFloor.options, [{ text: "brick", value: "brick" }, { text: "wool carpet", value: "wool-carpet" }]);
    assert.equal(doc.ids.libFloor.value, "wool-carpet");
    doc.ids.libFloor.onchange({ target: { value: "brick" } });
    assert.deepEqual(seen, ["brick"]);
  });
});

describe("RoomFieldset", () => {
  // A room's six controls write straight into the shared settings and say
  // something changed, so the page can re-ask the engine.
  it("writes size and material changes into the state", () => {
    const state = { ...DEFAULTS };
    let changes = 0;
    new RoomFieldset("lib", ["oak", "wool-carpet"], state, () => changes++);
    assert.equal(doc.ids["libHeight-out"].textContent, "2.6 m");
    doc.ids.libHeight.oninput({ target: { value: "4" } });
    doc.ids.libWalls.onchange({ target: { value: "wool-carpet" } });
    assert.equal(state.libHeight, 4);
    assert.equal(state.libWalls, "wool-carpet");
    assert.equal(changes, 2);
  });

  // show() puts every control back in step after the state changes elsewhere.
  it("shows a changed state", () => {
    const state = { ...DEFAULTS };
    const room = new RoomFieldset("hall", ["oak"], state, () => {});
    room.show({ ...state, hallWidth: 12, hallFloor: "oak" });
    assert.equal(doc.ids.hallWidth.value, "12");
    assert.equal(doc.ids.hallFloor.value, "oak");
  });
});

describe("HeardReadouts", () => {
  // The readouts name the room and write the level, the direct share, the
  // doors, muffling, and converted house plan summary counts.
  it("writes what the listener hears", () => {
    new HeardReadouts().show(HEARD, "closed", { rooms: 10, portals: 11 });
    assert.equal(doc.ids.where.textContent, "the library (room 4)");
    assert.equal(doc.ids.level.textContent, "21.6 dB");
    assert.equal(doc.ids.direct.textContent, "26%");
    assert.equal(doc.ids["door-state"].textContent, "closed");
    assert.equal(doc.ids.muffle.textContent, "muffled above 707 Hz");
    assert.equal(doc.ids["plan-summary"].textContent, "10 rooms · 11 doorways");
  });

  // Simulation source and rigid-body book drop readouts update their dedicated spans.
  it("writes simulation source and rigid-body drop readouts", () => {
    const readouts = new HeardReadouts();
    readouts.showSimSource("Guitar string 110 Hz · 110.0 Hz");
    readouts.showSimDrop("2 rigid-body impacts · peak 4.20 N·s");
    assert.equal(doc.ids["sim-source-info"].textContent, "Guitar string 110 Hz · 110.0 Hz");
    assert.equal(doc.ids["sim-drop-info"].textContent, "2 rigid-body impacts · peak 4.20 N·s");
  });
});

describe("WalkPanel", () => {
  // The slider spans the whole 20 m house, the door and row buttons offer the
  // opposite states, and clicking the plan canvas walks to that room and row.
  it("fits the slider and routes each control including row and canvas click", () => {
    const state = { ...DEFAULTS, x: 13, row: 0, door: "open" };
    let clockClicks = 0;
    let dropClicks = 0;
    doc.getElementById("plan").getBoundingClientRect = () => ({ left: 0, top: 0, width: 200, height: 100 });
    const panel = new WalkPanel({
      onWalk: (x, row) => {
        state.x = x;
        if (row === 0 || row === 1) state.row = row;
      },
      onRow: () => { state.row = state.row === 1 ? 0 : 1; },
      onDoor: () => { state.door = state.door === "open" ? "closed" : "open"; },
      onClock: () => { clockClicks += 1; },
      onDrop: () => { dropClicks += 1; },
    });
    panel.show(state);
    assert.equal(doc.ids.walk.value, "13");
    assert.equal(Number(doc.ids.walk.max), 19.7);
    assert.equal(doc.ids.door.textContent, "Close the doors");
    assert.equal(doc.ids.row.textContent, "Walk back row (6–10)");

    doc.ids.walk.oninput({ target: { value: "2" } });
    assert.equal(state.x, 2);
    doc.ids.row.onclick();
    assert.equal(state.row, 1);
    doc.ids.door.onclick();
    assert.equal(state.door, "closed");
    panel.show(state);
    assert.equal(doc.ids.door.textContent, "Open the doors");
    assert.equal(doc.ids.row.textContent, "Walk front row (1–5)");

    doc.ids.clock.onclick();
    doc.ids.drop.onclick();
    assert.equal(clockClicks, 1);
    assert.equal(dropClicks, 1);

    doc.ids.plan.onclick({ clientX: 140, clientY: 80 });
    assert.equal(state.x, 14);
    assert.equal(state.row, 1);
    doc.ids.plan.onclick({ clientX: 60, clientY: 20 });
    assert.equal(state.x, 6);
    assert.equal(state.row, 0);
  });

  // The clock button says what pressing it will do next.
  it("labels the clock button", () => {
    const panel = new WalkPanel({ onWalk() {}, onRow() {}, onDoor() {}, onClock() {}, onDrop() {} });
    panel.showTicking(true);
    assert.equal(doc.ids.clock.textContent, "Stop the clock");
    panel.showTicking(false);
    assert.equal(doc.ids.clock.textContent, "Start the clock");
  });

  // Switching the source selector normalizes the selection and updates the primary action label.
  it("routes source selector changes and labels waves source actions", () => {
    const state = { ...DEFAULTS };
    const panel = new WalkPanel({
      onWalk() {},
      onRow() {},
      onDoor() {},
      onClock() {},
      onDrop() {},
      onSource: (id) => { state.source = id; },
    });
    doc.ids.source.onchange({ target: { value: "open-pipe" } });
    assert.equal(state.source, "open-pipe");
    doc.ids.source.onchange({ target: { value: "invalid-source" } });
    assert.equal(state.source, "clock");

    panel.show({ ...DEFAULTS, source: "string" }, false);
    assert.equal(doc.ids.source.value, "string");
    assert.equal(doc.ids.clock.textContent, "Pluck the string");
  });
});

describe("Rt60Summary", () => {
  // The chart is drawn by the bridge; the readouts quote each room's T60 at
  // 500 Hz by Sabine and by Eyring, and the chart's top.
  it("draws the chart and quotes 500 Hz", () => {
    const audio = fakeAudio();
    new Rt60Summary(audio).show();
    assert.equal(audio.log[0][0], "renderRt60");
    assert.equal(doc.ids["chart-top"].textContent, "5 s");
    assert.equal(doc.ids["hall-rt60"].textContent, "4.30 s");
    assert.equal(doc.ids["hall-eyring"].textContent, "4.10 s");
    assert.equal(doc.ids["lib-rt60"].textContent, "1.36 s");
  });
});

describe("BandTable", () => {
  // One row per octave band: its label, both rooms' T60 and the clock's
  // level there, built from elements rather than HTML strings.
  it("builds a row for every band", () => {
    new BandTable(fakeAudio()).show(HEARD);
    const rows = doc.ids["band-rows"].children;
    assert.equal(rows.length, 6);
    assert.deepEqual(rows[3].children.map((td) => td.textContent), ["1 k", "4.20", "1.26", "20"]);
  });
});

describe("SoundPlayer", () => {
  /** A player with a fake audio context and a fake timer. */
  function player() {
    const audio = fakeAudio();
    const played = [];
    const timers = [];
    const ctx = {
      sampleRate: 48000,
      destination: {},
      createBuffer: () => ({ copyToChannel() {} }),
      createBufferSource: () => ({ connect: (n) => n, start() { played.push("start"); } }),
    };
    const node = function () { return { connect: (n) => n }; };
    Object.assign(globalThis, { GainNode: node, BiquadFilterNode: node, StereoPannerNode: node, ConvolverNode: node });
    const sound = new SoundPlayer(audio, {
      makeContext: () => ctx,
      every: (fn, ms) => { timers.push([fn, ms]); return timers.length; },
      stop: (id) => timers.splice(id - 1, 1),
    });
    return { audio, sound, played, timers };
  }

  // No sound is made and no reverb built until the first click asks for it;
  // then every converted house room gets a deterministic seeded reverb.
  it("starts audio lazily with reverbs for all rooms", () => {
    const { audio, sound } = player();
    sound.roomsChanged();
    assert.equal(audio.log.length, 0);
    sound.ensure();
    const impulses = audio.log.filter((l) => l[0] === "impulse");
    assert.equal(impulses.length, 10);
    assert.deepEqual(impulses.slice(0, 2), REVERB_SEEDS.map((s, r) => ["impulse", r, s]));
    assert.deepEqual(impulses[9], ["impulse", 9, 16]);
  });

  // Starting the clock ticks at once and every second after; pressing again
  // stops it.
  it("ticks every second until stopped", () => {
    const { sound, played, timers } = player();
    assert.equal(sound.toggleClock(() => HEARD), true);
    assert.equal(played.length, 1);
    assert.equal(timers[0][1], 1000);
    timers[0][0]();
    assert.equal(played.length, 2);
    assert.equal(sound.toggleClock(() => HEARD), false);
    assert.equal(timers.length, 0);
  });

  // A dropped book is a 1 kg book from 1 m onto the floor of the room you
  // are standing in.
  it("drops a book in the listener room", () => {
    const { audio, sound } = player();
    sound.drop(HEARD);
    assert.deepEqual(audio.log.find((l) => l[0] === "impact"), ["impact", 3, 1, 1]);
  });

  // A dropped book with rigid-body physics events synthesizes each bounce through impactImpulse.
  it("plays rigid-body book drop impulses when provided", () => {
    const { audio, sound, played } = player();
    audio.impactImpulse = (room, mass, impulse) => {
      audio.log.push(["impactImpulse", room, mass, impulse]);
      return new Float32Array(2);
    };
    const n = sound.drop(HEARD, {
      massKg: 1.0,
      events: [
        { time: 0.4, impulse: 4.4 },
        { time: 0.8, impulse: 1.6 },
      ],
    });
    assert.equal(n, 2);
    assert.equal(played.length, 2);
    assert.deepEqual(
      audio.log.filter((l) => l[0] === "impactImpulse"),
      [["impactImpulse", 3, 1.0, 4.4], ["impactImpulse", 3, 1.0, 1.6]],
    );
  });

  // playSpatial routes dry waves buffers through the listener's room acoustics and gain scaling.
  it("routes dry simulation samples through playSpatial", () => {
    const { sound } = player();
    const mixer = sound.ensure();
    let captured = null;
    mixer.play = (samples, opts) => { captured = { len: samples.length, opts }; };
    sound.playSpatial(new Float32Array(8), HEARD, 1.4, 2.5);
    assert.equal(captured.len, 8);
    assert.equal(captured.opts.room, HEARD.room);
    assert.equal(captured.opts.cutoffHz, HEARD.cutoffHz);
    assert.equal(captured.opts.when, 2.5);
  });

  // togglePhysicsClock drives ticks from the physics pendulum escapement and frees it on stop.
  it("drives ticks from the physics pendulum escapement until stopped", async () => {
    const { audio, sound, played, timers } = player();
    audio.contactTick = () => {
      audio.log.push(["contactTick"]);
      return new Float32Array(2);
    };
    let freed = 0;
    let calls = 0;
    let lastTickTotal = 0;
    let updateCount = 0;
    const simSources = {
      createClock: async () => ({
        step: () => {
          calls += 1;
          const deltaTicks = calls === 2 || calls === 3 ? 1 : 0;
          return { deltaTicks, totalTicks: calls >= 3 ? 2 : 1, intervalS: 1.0, lengthM: 0.994 };
        },
        free: () => { freed += 1; },
      }),
    };
    assert.equal(sound.isClockRunning(), false);
    const started = await sound.togglePhysicsClock(() => HEARD, simSources, (st) => {
      lastTickTotal = st.totalTicks;
      updateCount += 1;
    });
    assert.equal(started, true);
    assert.equal(sound.isClockRunning(), true);
    assert.equal(played.length, 1);
    assert.equal(updateCount, 1);
    assert.equal(lastTickTotal, 1);
    assert.equal(audio.log.filter((l) => l[0] === "contactTick").length, 1);

    timers[0][0]();
    assert.equal(played.length, 2);
    assert.equal(updateCount, 2);
    assert.equal(lastTickTotal, 2);

    const stopped = await sound.togglePhysicsClock(() => HEARD, simSources);
    assert.equal(stopped, false);
    assert.equal(sound.isClockRunning(), false);
    assert.equal(freed, 1);
    assert.equal(timers.length, 0);
  });

  // A contact sound is played close up: full gain, all direct sound, no
  // room reverb and no muffling, panned where it is asked to be.
  it("plays contact sounds dry and panned", () => {
    const { sound, played } = player();
    const seen = [];
    sound.ensure().play = (samples, opts) => seen.push([samples.length, opts]);
    sound.dry(new Float32Array(4), -0.5);
    assert.deepEqual(seen, [[4, { gain: 1, direct: 1, pan: -0.5, cutoffHz: 20000, room: 0 }]]);
    assert.equal(played.length, 0);
  });
});

describe("contact panel helpers", () => {
  // The ball's resting place reads as a word: the outer fifth of the box at
  // either side is that end, everything between is the middle.
  it("names where the ball came to rest", () => {
    assert.equal(restingPlace(0.03), "the left end");
    assert.equal(restingPlace(0.5), "the middle");
    assert.equal(restingPlace(0.97), "the right end");
  });

  // A ball at the left end pans to the left (−0.9), at the right end to the
  // right (+0.9) and in the middle to the centre; the pan never leaves −1…1.
  it("pans to the end the ball rests at", () => {
    assert.equal(panFor(0), -0.9);
    assert.equal(panFor(0.5), 0);
    assert.equal(panFor(1), 0.9);
    assert.equal(panFor(5), 1);
  });
});

describe("ContactPanel", () => {
  /** A fake bridge whose contact calls are logged and return two samples. */
  function contactAudio() {
    const log = [];
    const two = () => new Float32Array(2);
    return {
      log,
      contactDrop: (o, s, h) => { log.push(["drop", o, s, h]); return two(); },
      contactLatch: () => { log.push(["latch"]); return two(); },
      contactSlide: (v, seed) => { log.push(["slide", v, seed]); return two(); },
      contactRoll: (tilt, seed) => { log.push(["roll", tilt, seed]); return { samples: two(), end: 0.95 }; },
    };
  }

  // Each button asks the engine for its sound with the picked object,
  // surface and tilt (and the fixed drop height, shove and grain seed),
  // then plays it; the rolled ball's sound is panned to where it stopped.
  it("routes each button to its engine call", () => {
    const audio = contactAudio();
    const played = [];
    new ContactPanel(audio, (s, pan) => played.push([s.length, pan]), doc);
    doc.ids["contact-object"].value = "1";
    doc.ids["contact-surface"].value = "2";
    doc.ids["contact-drop"].onclick();
    doc.ids["contact-latch"].onclick();
    doc.ids["contact-slide"].onclick();
    doc.ids["contact-tilt"].value = "-8";
    doc.ids["contact-roll"].onclick();
    assert.deepEqual(audio.log, [["drop", 1, 2, DROP_HEIGHT], ["latch"], ["slide", SLIDE_SPEED, GRAIN_SEED], ["roll", -8, GRAIN_SEED]]);
    assert.deepEqual(played, [[2, 0], [2, 0], [2, 0], [2, panFor(0.95)]]);
    assert.equal(doc.ids["contact-where"].textContent, "the right end");
  });

  // The tilt readout shows whole degrees and follows the slider.
  it("shows the tilt in degrees", () => {
    doc.getElementById("contact-tilt").value = "8";
    new ContactPanel(contactAudio(), () => {}, doc);
    assert.equal(doc.ids["contact-tilt-out"].textContent, "8°");
    doc.ids["contact-tilt"].value = "-3";
    doc.ids["contact-tilt"].oninput();
    assert.equal(doc.ids["contact-tilt-out"].textContent, "-3°");
  });
});
