import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, showReadouts, syncPause } from "./controls.js";

/** A fake panel: the five action buttons, the pause switch and the readouts. */
function fakePanel({ pause = true } = {}) {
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
  return {
    acts,
    readouts,
    pause: pauseButton,
    querySelectorAll: (sel) => (sel === "[data-act]" ? acts : sel === "[data-readout]" ? readouts : []),
    querySelector: (sel) => {
      if (sel === "#pause") return pauseButton;
      if (sel === '[data-act="lock"]') return acts[1];
      if (sel === '[data-act="release-pawl"]') return acts[5];
      return null;
    },
  };
}

describe("bindControls", () => {
  // Each action button reports its name; the pause switch reports itself.
  it("reports which button was pressed", () => {
    const p = fakePanel();
    const pressed = [];
    bindControls(p, { onAct: (a) => pressed.push(a), onPause: () => pressed.push("pause") });
    p.acts[0].click();
    p.pause.click();
    p.acts[4].click();
    assert.deepEqual(pressed, ["door", "pause", "lamp"]);
  });

  // A panel without a pause switch still binds its action buttons.
  it("tolerates a missing pause switch", () => {
    const p = fakePanel({ pause: false });
    const pressed = [];
    bindControls(p, { onAct: (a) => pressed.push(a), onPause: () => {} });
    p.acts[2].click();
    assert.deepEqual(pressed, ["drawer"]);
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
