import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DEFAULTS } from "./state.js";
import { clockPosition, doorY, listenerPosition, roomSpec, walkMax, CLOCK_DB, PREFIX, ROOM_NAMES } from "./layout.js";

describe("doorY", () => {
  // The door is centred on the narrower room: an 8 m hall and a 6 m library
  // put it 3 m up.
  it("centres the door on the narrower room", () => {
    assert.equal(doorY(DEFAULTS), 4);
    assert.equal(doorY({ ...DEFAULTS, libWidth: 6 }), 3);
  });
});

describe("walkMax", () => {
  // A 10 m hall and an 8 m library give 18 m of house; the listener stops
  // 0.3 m short of the far wall.
  it("ends just short of the library's far wall", () => {
    assert.ok(Math.abs(walkMax(DEFAULTS) - 17.7) < 1e-12);
  });
});

describe("clockPosition and listenerPosition", () => {
  // The clock is 1.5 m in and 1.5 m above the door line; the listener is
  // 0.6 m below it, at their walk position.
  it("places the clock and the listener around the door line", () => {
    assert.deepEqual(clockPosition(DEFAULTS), [1.5, 5.5]);
    assert.deepEqual(listenerPosition({ ...DEFAULTS, x: 13 }), [13, 3.4]);
  });

  // A walk position past the end of the house is pulled back inside it.
  it("keeps the listener inside the house", () => {
    const [x] = listenerPosition({ ...DEFAULTS, x: 40 });
    assert.equal(x, walkMax(DEFAULTS));
  });
});

describe("roomSpec", () => {
  // The library's settings come out in the shape the bridge's setRoom takes.
  it("collects one room's settings for the bridge", () => {
    assert.deepEqual(roomSpec(DEFAULTS, "lib"), {
      length: 8, width: 8, height: 3, floor: "wool-carpet", walls: "oak", ceiling: "lime-plaster",
    });
  });

  // The hall is room 0 and the library room 1, matching the bridge; the
  // clock is the 60 dB source the readouts describe.
  it("orders the rooms as the bridge does", () => {
    assert.deepEqual(PREFIX, ["hall", "lib"]);
    assert.equal(ROOM_NAMES[1], "the library");
    assert.equal(CLOCK_DB, 60);
  });
});
