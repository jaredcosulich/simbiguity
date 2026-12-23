import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { afterSteps, fillPlaces, frameIntent, inputFor, isWalkKey, NO_AUTO, placeHash, PUSH_KEY } from "./controls.js";

describe("inputFor", () => {
  // No keys held: standing still and not turning.
  it("is still with no keys", () => {
    assert.deepEqual(inputFor([]), { forward: 0, strafe: 0, turn: 0 });
  });

  // W and D together walk forward and to the right at once.
  it("combines walking keys", () => {
    assert.deepEqual(inputFor(["KeyW", "KeyD"]), { forward: 1, strafe: 1, turn: 0 });
  });

  // W and the up arrow both mean forward; holding both is not double speed.
  it("clamps doubled keys to full speed", () => {
    assert.equal(inputFor(["KeyW", "ArrowUp"]).forward, 1);
  });

  // Opposite keys cancel, and the arrows turn at 90 degrees a second.
  it("cancels opposites and turns with arrows", () => {
    assert.equal(inputFor(["KeyW", "KeyS"]).forward, 0);
    assert.equal(inputFor(["ArrowLeft"]).turn, 90);
    assert.equal(inputFor(["ArrowRight"]).turn, -90);
  });
});

describe("isWalkKey", () => {
  // Only the walking and turning keys are taken from the page; others, like
  // Tab, still do their usual job.
  it("knows the demo keys", () => {
    assert.ok(isWalkKey("KeyA"));
    assert.ok(isWalkKey("ArrowLeft"));
    assert.ok(!isWalkKey("Tab"));
  });

  // E pushes what you look at. It is a one-shot key, not a held walking
  // key, so it is not one of the walk keys.
  it("keeps the push key apart from walking", () => {
    assert.equal(PUSH_KEY, "KeyE");
    assert.ok(!isWalkKey(PUSH_KEY));
  });
});

describe("frameIntent", () => {
  // While a place's walk is playing, the walker goes forward by itself.
  it("plays a place walk", () => {
    const i = frameIntent(new Set(), { forward: 1, steps: 30 });
    assert.equal(i.forward, 1);
    assert.deepEqual(i.auto, { forward: 1, steps: 30 });
  });

  // Pressing any key takes over: the playing walk is cancelled.
  it("cancels the walk when a key is held", () => {
    const i = frameIntent(new Set(["KeyS"]), { forward: 1, steps: 30 });
    assert.equal(i.forward, -1);
    assert.equal(i.auto, NO_AUTO);
  });

  // A finished walk no longer pushes forward.
  it("stops when the walk has run out", () => {
    assert.equal(frameIntent(new Set(), { forward: 1, steps: 0 }).forward, 0);
  });

  // Analog touch stick movement cancels auto-walk and sums clamped with held keys.
  it("merges analog touch vector with held keys and cancels auto walk", () => {
    const touchOnly = frameIntent(new Set(), { forward: 1, steps: 20 }, { forward: 0.6, strafe: -0.4 });
    assert.equal(touchOnly.forward, 0.6);
    assert.equal(touchOnly.strafe, -0.4);
    assert.equal(touchOnly.auto, NO_AUTO);

    const combined = frameIntent(new Set(["KeyW", "KeyD"]), NO_AUTO, { forward: 0.8, strafe: 0.5 });
    assert.equal(combined.forward, 1);
    assert.equal(combined.strafe, 1);
  });
});

describe("afterSteps", () => {
  // Each frame takes away the fixed steps that actually ran.
  it("counts down the steps that ran", () => {
    assert.deepEqual(afterSteps({ forward: 1, steps: 10 }, 3), { forward: 1, steps: 7 });
  });
});

describe("placeHash", () => {
  // A place's button writes a link that replays its walk.
  it("writes the place link", () => {
    const place = { at: { x: -6, y: 0, z: 3.5, yaw: 0, pitch: -10 }, walk: 1, steps: 300 };
    assert.equal(placeHash(place), "#at=-6,0,3.5,0,-10&walk=1&steps=300");
  });
});

describe("fillPlaces", () => {
  // One button per place, labelled, and clicking it picks that place.
  it("makes a button per place", () => {
    const made = [];
    const doc = {
      createElement: () => {
        const b = { listeners: {}, addEventListener: (t, f) => { b.listeners[t] = f; } };
        made.push(b);
        return b;
      },
    };
    const container = { children: [], append: (b) => container.children.push(b) };
    const picked = [];
    fillPlaces(doc, container, [{ label: "A" }, { label: "B" }], (p) => picked.push(p.label));
    assert.deepEqual(container.children.map((b) => [b.type, b.textContent]), [["button", "A"], ["button", "B"]]);
    made[1].listeners.click();
    assert.deepEqual(picked, ["B"]);
  });
});
