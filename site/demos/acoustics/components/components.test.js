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

/** The bridge's answer for a listener in the library with the door shut. */
const HEARD = { room: 1, broadbandDb: 21.63, direct: 0.256, pan: -0.5, cutoffHz: 707.1, levels: [30, 28, 25, 20, 15, 10] };

/** A fake bridge that records what is asked of it. */
function fakeAudio() {
  const log = [];
  return {
    log,
    materials: () => ["brick", "wool-carpet"],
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
    assert.equal(doc.ids["libHeight-out"].textContent, "3 m");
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
  // door and the muffling exactly as the bridge reported them.
  it("writes what the listener hears", () => {
    new HeardReadouts().show(HEARD, "closed");
    assert.equal(doc.ids.where.textContent, "the library");
    assert.equal(doc.ids.level.textContent, "21.6 dB");
    assert.equal(doc.ids.direct.textContent, "26%");
    assert.equal(doc.ids["door-state"].textContent, "closed");
    assert.equal(doc.ids.muffle.textContent, "muffled above 707 Hz");
  });
});

describe("WalkPanel", () => {
  // The slider spans the whole house and the door button offers the
  // opposite of the door's state; each control calls its handler.
  it("fits the slider and routes each control", () => {
    const calls = [];
    const panel = new WalkPanel({
      onWalk: (x) => calls.push(["walk", x]),
      onDoor: () => calls.push(["door"]),
      onClock: () => calls.push(["clock"]),
      onDrop: () => calls.push(["drop"]),
    });
    panel.show({ ...DEFAULTS, x: 13, door: "open" });
    assert.equal(doc.ids.walk.value, "13");
    assert.equal(Number(doc.ids.walk.max), 17.7);
    assert.equal(doc.ids.door.textContent, "Close the door");
    doc.ids.walk.oninput({ target: { value: "2" } });
    doc.ids.door.onclick();
    doc.ids.clock.onclick();
    doc.ids.drop.onclick();
    assert.deepEqual(calls, [["walk", 2], ["door"], ["clock"], ["drop"]]);
  });

  // The clock button says what pressing it will do next.
  it("labels the clock button", () => {
    const panel = new WalkPanel({ onWalk() {}, onDoor() {}, onClock() {}, onDrop() {} });
    panel.showTicking(true);
    assert.equal(doc.ids.clock.textContent, "Stop the clock");
    panel.showTicking(false);
    assert.equal(doc.ids.clock.textContent, "Start the clock");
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

  // No sound is made (and no reverb built) until the first click asks for
  // it; then both rooms' reverbs are built from their fixed seeds.
  it("starts audio lazily with both rooms' reverbs", () => {
    const { audio, sound } = player();
    sound.roomsChanged();
    assert.equal(audio.log.length, 0);
    sound.ensure();
    assert.deepEqual(audio.log.filter((l) => l[0] === "impulse"), REVERB_SEEDS.map((s, r) => ["impulse", r, s]));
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
  it("drops a book in the listener's room", () => {
    const { audio, sound } = player();
    sound.drop(HEARD);
    assert.deepEqual(audio.log.find((l) => l[0] === "impact"), ["impact", 1, 1, 1]);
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
