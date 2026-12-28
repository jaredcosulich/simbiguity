import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  SOUND_HTML,
  SoundControl,
  bindSoundControl,
  soundButtonLabel,
  soundCaptionText,
} from "./sound-control.js";

function fakeSoundSlot() {
  const attrs = {};
  const btn = {
    textContent: "",
    onclick: null,
    setAttribute: (k, v) => { attrs[k] = v; },
    getAttribute: (k) => attrs[k],
  };
  const caption = { textContent: "" };
  return {
    btn,
    caption,
    querySelector: (sel) => (sel === "#sound-btn" ? btn : sel === "#sound-caption" ? caption : null),
  };
}

describe("soundButtonLabel", () => {
  // Shows Sound when off and Sound: On when enabled.
  it("formats button text for off and on states", () => {
    assert.equal(soundButtonLabel(false), "Sound");
    assert.equal(soundButtonLabel(true), "Sound: On");
  });
});

describe("soundCaptionText", () => {
  // Names steel balls on an oak floor in both off and on captions.
  it("names steel balls on an oak floor for both states", () => {
    assert.match(soundCaptionText(false), /Steel balls on an oak floor/);
    assert.match(soundCaptionText(false), /off/i);
    assert.match(soundCaptionText(true), /Steel balls on an oak floor/);
    assert.match(soundCaptionText(true), /on/i);
  });
});

describe("bindSoundControl", () => {
  // Markup contains the Sound button and material caption ids.
  it("markup carries the sound button and caption ids", () => {
    assert.match(SOUND_HTML, /id="sound-btn"/);
    assert.match(SOUND_HTML, /id="sound-caption"/);
  });

  // Starts off, wires click callback, and updates aria-pressed label and caption on sync.
  it("starts off wires click handler and toggles attributes via sync", () => {
    const slot = fakeSoundSlot();
    let clicks = 0;
    const { sync } = bindSoundControl(slot, () => { clicks++; });

    assert.equal(slot.btn.getAttribute("aria-pressed"), "false");
    assert.equal(slot.btn.textContent, "Sound");
    assert.match(slot.caption.textContent, /sound off/);

    slot.btn.onclick();
    assert.equal(clicks, 1);

    sync(true);
    assert.equal(slot.btn.getAttribute("aria-pressed"), "true");
    assert.equal(slot.btn.textContent, "Sound: On");
    assert.match(slot.caption.textContent, /sound on/);

    sync(false);
    assert.equal(slot.btn.getAttribute("aria-pressed"), "false");
    assert.equal(slot.btn.textContent, "Sound");
  });
});

describe("SoundControl", () => {
  // Creates a sound-control container element, injects SOUND_HTML, and returns container and sync.
  it("builds a DOM container and wires SoundControl sync and click", () => {
    const slot = fakeSoundSlot();
    const fakeEl = {
      className: "",
      innerHTML: "",
      querySelector: slot.querySelector,
    };
    const prevDoc = globalThis.document;
    globalThis.document = { createElement: () => fakeEl };
    try {
      let clicks = 0;
      const ctrl = SoundControl(() => { clicks++; });
      assert.equal(ctrl.container, fakeEl);
      assert.equal(fakeEl.className, "sound-control");
      assert.equal(fakeEl.innerHTML, SOUND_HTML);
      slot.btn.onclick();
      assert.equal(clicks, 1);
      ctrl.sync(true);
      assert.equal(slot.btn.getAttribute("aria-pressed"), "true");
      assert.equal(slot.btn.textContent, "Sound: On");
    } finally {
      globalThis.document = prevDoc;
    }
  });
});
