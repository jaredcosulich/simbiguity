import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, showReadouts, syncPause, syncSound } from "./controls.js";

/** A fake panel: the action buttons, the pause and sound switches, and the readouts. */
function fakePanel({ pause = true, sound = true } = {}) {
  const el = (dataset = {}) => {
    const e = { dataset, attrs: {}, listeners: [], textContent: "" };
    e.setAttribute = (k, v) => { e.attrs[k] = v; };
    e.addEventListener = (type, f) => e.listeners.push([type, f]);
    e.click = () => e.listeners.forEach(([t, f]) => t === "click" && f());
    return e;
  };
  const acts = ["door", "lock", "drawer", "lever", "lamp", "release-pawl"].map((a) => el({ act: a }));
  const readouts = ["time", "door", "locked", "drawer", "lever", "lamp", "sleeping"].map((r) => el({ readout: r }));
  const pauseButton = pause ? el() : null;
  const soundButton = sound ? el() : null;
  const pressed = [];
  return {
    acts,
    readouts,
    pause: pauseButton,
    sound: soundButton,
    pressed,
    record: (name) => pressed.push(name),
    querySelectorAll: (sel) => (sel === "[data-act]" ? acts : sel === "[data-readout]" ? readouts : []),
    querySelector: (sel) => {
      if (sel === "#pause") return pauseButton;
      if (sel === "#sound") return soundButton;
      if (sel === '[data-act="lock"]') return acts[1];
      if (sel === '[data-act="release-pawl"]') return acts[5];
      return null;
    },
  };
}

describe("bindControls", () => {
  // Each action button reports its name; the pause and sound switches report themselves.
  it("reports which button was pressed", () => {
    const p = fakePanel();
    bindControls(p, {
      onAct: (a) => p.record(a),
      onPause: () => p.record("pause"),
      onSound: () => p.record("sound"),
    });
    assert.equal(p.pause.listeners.length, 1);
    assert.equal(p.sound.listeners.length, 1);
    p.acts[0].click();
    p.pause.click();
    p.sound.click();
    p.acts[4].click();
    assert.deepEqual(p.pressed, ["door", "pause", "sound", "lamp"]);
  });

  // A panel without pause or sound switches still binds its action buttons.
  it("tolerates a missing pause switch", () => {
    const p = fakePanel({ pause: false, sound: false });
    bindControls(p, { onAct: (a) => p.record(a), onPause: () => {}, onSound: () => {} });
    assert.equal(p.acts[2].listeners.length, 1);
    p.acts[2].click();
    assert.deepEqual(p.pressed, ["drawer"]);
  });
});

describe("syncPause", () => {
  // The switch shows its state as aria-pressed, for screen readers and
  // for the page's CSS.
  it("shows whether time is paused", () => {
    const p = fakePanel();
    syncPause(p, true);
    assert.equal(p.pause.attrs["aria-pressed"], "true");
    syncPause(p, false);
    assert.equal(p.pause.attrs["aria-pressed"], "false");
  });
});

describe("syncSound", () => {
  // The sound switch reflects enabled state via aria-pressed and ignores a missing button.
  it("shows whether clockwork sound is enabled", () => {
    const p = fakePanel();
    syncSound(p, true);
    assert.equal(p.sound.attrs["aria-pressed"], "true");
    syncSound(p, false);
    assert.equal(p.sound.attrs["aria-pressed"], "false");
    const without = fakePanel({ sound: false });
    syncSound(without, true);
  });
});

describe("showReadouts", () => {
  // Every readout cell gets its formatted number, and the lock and pawl
  // buttons are relabelled for what pressing them will do next.
  it("fills the readouts and relabels the lock button", () => {
    const p = fakePanel();
    showReadouts(p, {
      time: 2,
      door: 0,
      locked: 1,
      drawer: 0,
      lever: 40,
      lamp: 0,
      sleeping: 4,
      ratchetPawl: 0,
    });
    assert.deepEqual(p.readouts.map((e) => e.textContent), [
      "2.00 s", "0.0°", "locked", "0.0 cm", "40.0°", "0.0°", "4 of 11",
    ]);
    assert.equal(p.acts[1].textContent, "Solve the puzzle (unlock)");
    assert.equal(p.acts[5].textContent, "Pawl lifted");
  });
});
