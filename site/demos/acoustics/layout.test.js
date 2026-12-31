import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DEFAULTS } from "./state.js";
import {
  CLOCK_DB,
  FEATURED_ROOMS,
  HOUSE_LENGTH,
  PREFIX,
  ROOM_NAMES,
  clockPosition,
  doorY,
  listenerPosition,
  loadHousePlan,
  roomSpec,
  walkMax,
  walkTargetFromCanvas,
} from "./layout.js";

describe("doorY", () => {
  // Front row doorways lie along z = -2 m; back row doorways lie along z = -6 m.
  it("returns front and back doorway row coordinates", () => {
    assert.equal(doorY(DEFAULTS), -2);
    assert.equal(doorY({ ...DEFAULTS, row: 1 }), -6);
  });
});

describe("walkMax", () => {
  // The 20 m ten-room house stops the listener 0.3 m short of the east outer wall.
  it("ends just short of the house east wall", () => {
    assert.equal(HOUSE_LENGTH, 20);
    assert.ok(Math.abs(walkMax(DEFAULTS) - 19.7) < 1e-12);
  });
});

describe("clockPosition and listenerPosition", () => {
  // The clock sits in the stone hall room 0; the listener stands 0.5 m south of their row's doorway line.
  it("places the clock and listener in the converted whole-house coordinates", () => {
    assert.deepEqual(clockPosition(DEFAULTS), [1.5, -1.1]);
    assert.deepEqual(listenerPosition({ ...DEFAULTS, x: 13, row: 0 }), [13, -2.5]);
    assert.deepEqual(listenerPosition({ ...DEFAULTS, x: 14, row: 1 }), [14, -6.5]);
  });

  // Walk positions outside the house bounds are clamped inside the outer walls.
  it("clamps listener x inside the house", () => {
    const [hi] = listenerPosition({ ...DEFAULTS, x: 40 });
    const [lo] = listenerPosition({ ...DEFAULTS, x: -5 });
    assert.equal(hi, walkMax(DEFAULTS));
    assert.equal(lo, 0.3);
  });
});

describe("walkTargetFromCanvas", () => {
  // Top half of the floor plan targets the front row and bottom half targets the back row, clamped to walls.
  it("maps normalized canvas clicks to x and row", () => {
    assert.deepEqual(walkTargetFromCanvas(0.5, 0.2), { x: 10, row: 0 });
    assert.deepEqual(walkTargetFromCanvas(0.7, 0.8), { x: 14, row: 1 });
    assert.deepEqual(walkTargetFromCanvas(-0.5, 0.0), { x: 0.3, row: 0 });
    assert.deepEqual(walkTargetFromCanvas(1.5, 1.0), { x: 19.7, row: 1 });
  });
});

describe("roomSpec", () => {
  // The library's settings come out in the shape the bridge's setRoom takes.
  it("collects one room settings for the bridge", () => {
    assert.deepEqual(roomSpec(DEFAULTS, "lib"), {
      length: 4, width: 4, height: 2.6, floor: "wool-carpet", walls: "oak", ceiling: "lime-plaster",
    });
  });

  // Featured rooms map hall to room 0 and library to room 3 across all ten named house rooms.
  it("maps featured rooms and ten house room names", () => {
    assert.deepEqual(PREFIX, ["hall", "lib"]);
    assert.deepEqual(FEATURED_ROOMS, [0, 3]);
    assert.equal(ROOM_NAMES.length, 10);
    assert.equal(ROOM_NAMES[0], "the stone hall (room 1)");
    assert.equal(ROOM_NAMES[3], "the library (room 4)");
    assert.equal(CLOCK_DB, 60);
  });
});

describe("loadHousePlan", () => {
  // Loads the acoustic layout from House, frees the House instance, selects featured rooms, and returns counts.
  it("converts whole-house layout into audio and frees House", () => {
    const log = [];
    const encoded = new Float64Array([1, 10, 0, 11, 0, 1]);
    class FakeHouse {
      acousticLayout() {
        log.push(["acousticLayout"]);
        return encoded;
      }
      free() {
        log.push(["free"]);
      }
    }
    const audio = {
      loadLayout(buf) { log.push(["loadLayout", buf]); },
      setCompareRooms(a, b) { log.push(["setCompareRooms", a, b]); },
      roomCount: () => 10,
      portalCount: () => 11,
    };
    const counts = loadHousePlan(audio, FakeHouse);
    assert.deepEqual(counts, { rooms: 10, portals: 11 });
    assert.deepEqual(log, [
      ["acousticLayout"],
      ["loadLayout", encoded],
      ["free"],
      ["setCompareRooms", 0, 3],
    ]);
  });

  // Frees the temporary House instance even when audio.loadLayout throws.
  it("frees House even if loadLayout throws", () => {
    let freed = false;
    class FakeHouse {
      acousticLayout() { return new Float64Array(); }
      free() { freed = true; }
    }
    const audio = {
      loadLayout() { throw new Error("bad layout"); },
      setCompareRooms() {},
      roomCount: () => 0,
      portalCount: () => 0,
    };
    assert.throws(() => loadHousePlan(audio, FakeHouse), /bad layout/);
    assert.equal(freed, true);
  });
});
