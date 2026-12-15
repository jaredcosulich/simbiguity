import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  DEFAULT_PRESET,
  PRESET_INFO,
  formatHour,
  hashFromState,
  stateFromHash,
} from "./state.js";

describe("stateFromHash", () => {
  // Verifies empty and unknown preset hashes fall back to plunging defaults
  test("falls back to default plunging preset on empty or unknown hash", () => {
    const empty = stateFromHash("");
    assert.equal(empty.preset, DEFAULT_PRESET);
    assert.equal(empty.height, PRESET_INFO.plunging.height);
    assert.equal(empty.period, PRESET_INFO.plunging.period);
    assert.equal(empty.still, false);
    assert.equal(empty.fixedTime, null);

    const unknown = stateFromHash("#preset=bogus&height=nan&yaw=bad");
    assert.equal(unknown.preset, DEFAULT_PRESET);
    assert.equal(unknown.height, PRESET_INFO.plunging.height);
    assert.equal(unknown.yaw, null);
  });

  // Verifies hash query parameters are parsed, clamped to physical ranges, and decode still and camera fields
  test("parses and clamps physical parameters, dye, still flag, and camera coordinates", () => {
    const st = stateFromHash(
      "#preset=rip&height=9.0&period=2.0&angle=-90&slope=0.9&hour=22&dye=0&t=3.5&yaw=0.5&pitch=2.5&dist=2",
    );
    assert.equal(st.preset, "rip");
    assert.equal(st.height, 3.0);
    assert.equal(st.period, 4.0);
    assert.equal(st.angle, -35);
    assert.equal(st.slope, 0.22);
    assert.equal(st.hour, 18.8);
    assert.equal(st.dye, false);
    assert.equal(st.fixedTime, 3.5);
    assert.equal(st.still, true);
    assert.equal(st.yaw, 0.5);
    assert.equal(st.pitch, 1.42);
    assert.equal(st.dist, 8.0);
  });
});

describe("hashFromState", () => {
  // Verifies hashFromState omits default values and round-trips non-default overrides
  test("serializes compact hash omitting preset defaults and round-tripping overrides", () => {
    const base = stateFromHash("#preset=spilling");
    assert.equal(hashFromState(base), "#preset=spilling");

    const custom = {
      ...base,
      height: 2.1,
      period: 11.5,
      angle: 20,
      slope: 0.11,
      hour: 17.5,
      dye: true,
      still: true,
    };
    const serialized = hashFromState(custom);
    assert.ok(serialized.includes("preset=spilling"));
    assert.ok(serialized.includes("height=2.10"));
    assert.ok(serialized.includes("dye=1"));
    assert.ok(serialized.includes("still=1"));

    const parsed = stateFromHash(serialized);
    assert.equal(parsed.preset, "spilling");
    assert.equal(parsed.height, 2.1);
    assert.equal(parsed.period, 11.5);
    assert.equal(parsed.angle, 20);
    assert.equal(parsed.slope, 0.11);
    assert.equal(parsed.dye, true);
    assert.equal(parsed.still, true);
  });
});

describe("formatHour", () => {
  // Verifies formatHour renders decimal solar hours as zero-padded HH:MM strings including minute rollover
  test("formats decimal hours with padding, clamping, and sixty-minute rollover", () => {
    assert.equal(formatHour(17.55), "17:33");
    assert.equal(formatHour(6.5), "06:30");
    assert.equal(formatHour(9.999), "10:00");
    assert.equal(formatHour(-3), "00:00");
    assert.equal(formatHour(Number.NaN), "00:00");
  });
});
