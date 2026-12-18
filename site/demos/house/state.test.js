import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DEFAULT_SEED, doorButtonLabel, FEATURE_DOOR, focusReadoutText, frameTimeText, hashFromState, moveFor, pushSample, readoutTexts, START,
  stateFromHash, toggleDoor, WALK_SPEED,
} from "./state.js";

describe("stateFromHash", () => {
  // An empty hash is the default view: room 1, looking down the row, every door open, walk view, no head-bob, no shallow AF, default seed.
  it("defaults to the start of the walk", () => {
    assert.deepEqual(stateFromHash(""), { at: { ...START }, map: false, closed: [], bob: false, af: false, seed: DEFAULT_SEED });
  });

  // Every option the page offers can be read back from a shared link.
  it("reads position, map, closed doors, head-bob, autofocus and room seed", () => {
    assert.deepEqual(stateFromHash("#at=9,-2,-90,10&map&closed=5,1&bob&af&seed=202"), {
      at: { x: 9, z: -2, yaw: -90, pitch: 10 },
      map: true,
      closed: [1, 5],
      bob: true,
      af: true,
      seed: 202,
    });
  });

  // Nonsense falls back instead of breaking the view: bad numbers become the defaults, pitch is held within 85 degrees, impossible doors are dropped and repeats removed.
  it("falls back on bad values", () => {
    const s = stateFromHash("#at=abc,-2,x,400&closed=-1,2,2,x,99&seed=0");
    assert.deepEqual(s.at, { x: START.x, z: -2, yaw: START.yaw, pitch: 85 });
    assert.deepEqual(s.closed, [2]);
    assert.equal(s.seed, DEFAULT_SEED);
  });
});

describe("hashFromState", () => {
  // Defaults are left out, so the plain page URL has no hash at all.
  it("omits defaults", () => {
    assert.equal(hashFromState({ at: { ...START }, map: false, closed: [], bob: false, seed: DEFAULT_SEED }), "");
  });

  // Positions are rounded to centimetres so links stay short.
  it("rounds the position", () => {
    assert.equal(hashFromState({ at: { x: 1.23456, z: -2, yaw: -90, pitch: 0 } }), "#at=1.23,-2,-90,0");
  });

  // Writing a state and reading it back gives the same state, so links round-trip.
  it("round-trips through stateFromHash", () => {
    const s = { at: { x: 6.5, z: -6, yaw: 45, pitch: -10 }, map: true, closed: [0, 1], bob: true, af: true, seed: 303 };
    assert.deepEqual(stateFromHash(hashFromState(s)), s);
  });
});

describe("moveFor", () => {
  // Holding W for half a second walks forward half a second at strolling speed, with no strafe and no turn.
  it("walks forward at walking speed", () => {
    assert.deepEqual(moveFor(["KeyW"], 0.5), [WALK_SPEED * 0.5, 0, 0]);
  });

  // Holding W and D together goes diagonally, but no faster than straight: each part is speed divided by root two.
  it("does not walk faster diagonally", () => {
    const [f, s] = moveFor(["KeyW", "KeyD"], 1);
    assert.ok(Math.abs(Math.hypot(f, s) - WALK_SPEED) < 1e-12);
    assert.ok(Math.abs(f - s) < 1e-12);
  });

  // Arrow keys turn: left is positive yaw, 90 degrees per second; opposite keys cancel; unknown keys do nothing.
  it("turns with the arrow keys", () => {
    assert.deepEqual(moveFor(["ArrowLeft"], 0.5), [0, 0, 45]);
    assert.deepEqual(moveFor(["KeyW", "KeyS", "KeyQ"], 1), [0, 0, 0]);
  });
});

describe("toggleDoor", () => {
  // Closing a door adds it to the list, kept in order.
  it("closes an open door", () => {
    assert.deepEqual(toggleDoor([0, 5], 1), [0, 1, 5]);
  });

  // Toggling a closed door opens it, and toggling twice gives back the original list.
  it("opens a closed door and round-trips", () => {
    assert.deepEqual(toggleDoor([0, 1, 5], 1), [0, 5]);
    assert.deepEqual(toggleDoor(toggleDoor([3], FEATURE_DOOR), FEATURE_DOOR), [3]);
  });

  // The input list is not changed, so page state stays immutable.
  it("does not modify its input", () => {
    const closed = [2];
    toggleDoor(closed, 1);
    assert.deepEqual(closed, [2]);
  });
});

describe("doorButtonLabel", () => {
  // The door button names what it will do next: close the door to room 3 while it is open, open it while closed.
  it("says what pressing it will do", () => {
    assert.equal(doorButtonLabel([]), "Close the door to room 3");
    assert.equal(doorButtonLabel([FEATURE_DOOR]), "Open the door to room 3");
  });
});

describe("pushSample", () => {
  // New frame times go on the end.
  it("appends", () => {
    assert.deepEqual(pushSample([1, 2], 3), [1, 2, 3]);
  });

  // Only the latest samples are kept, so the average follows the walk rather than the whole visit.
  it("keeps only the latest cap samples", () => {
    assert.deepEqual(pushSample([1, 2, 3], 4, 3), [2, 3, 4]);
  });
});

describe("frameTimeText", () => {
  // The average of 1, 1.5 and 2 ms is 1.5 ms, shown to two decimals.
  it("shows the average to two decimals", () => {
    assert.equal(frameTimeText([1, 1.5, 2]), "1.50 ms");
  });

  // Browsers round timers to 0.1 ms, so tiny averages, and no samples yet, say so instead of claiming zero.
  it("says under 0.1 ms below the timer's resolution", () => {
    assert.equal(frameTimeText([0, 0, 0.1]), "under 0.1 ms");
    assert.equal(frameTimeText([]), "under 0.1 ms");
  });
});

describe("readoutTexts", () => {
  const r = {
    roomsDrawn: 3, rooms: 10, objectsDrawn: 40, objects: 200, portals: 2, lightsInFrame: 3, lights: 10,
    room: 2, lightsHere: 2, doorsClosed: 0, reducedDetail: 4, lodObjects: 30,
    ev100: 4.6, adaptationLuminance: 2.15,
  };

  // Each readout is written as a part of the whole, so the saving from culling is plain to see.
  it("fills every panel line", () => {
    assert.deepEqual(readoutTexts(r, [2]), {
      "r-rooms": "3 of 10",
      "r-objects": "40 of 200",
      "r-portals": "2",
      "r-lights": "3 of 10",
      "r-room": "room 2",
      "r-here": "2",
      "r-lod": "4 of 30",
      "r-ms": "2.00 ms",
      "r-ev": "EV 4.6",
      "r-adapt": "2.15 cd/m²",
    });
  });

  // Non-finite EV and luminance readouts display en-dashes rather than NaN.
  it("dashes missing exposure readouts", () => {
    const out = readoutTexts({ ...r, ev100: Number.NaN, adaptationLuminance: 0 }, []);
    assert.equal(out["r-ev"], "–");
    assert.equal(out["r-adapt"], "–");
  });

  // Room 0 means the player is in no room at all.
  it("says outside when in no room", () => {
    assert.equal(readoutTexts({ ...r, room: 0 }, [])["r-room"], "outside");
  });
});

describe("focusReadoutText", () => {
  // Formats finite focus distances with the active aperture and shows a dash for non-finite values.
  it("formats finite distances with aperture and dashes non-finite values", () => {
    assert.equal(focusReadoutText(3.42, true), "3.4 m (f/1.8)");
    assert.equal(focusReadoutText(3.42, false), "3.4 m (f/8)");
    assert.equal(focusReadoutText(Number.NaN, true), "–");
  });
});
