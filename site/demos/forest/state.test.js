import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  CAMERA_PRESETS,
  hashFromState,
  PRESET_DEFAULTS,
  SEASON_PRESETS,
  seasonSlugForDoy,
  stateFromHash,
  temperatureForDoy,
  VALID_CAMS,
  VALID_PRESETS,
  VALID_TOOLS,
} from "./state.js";

describe("temperatureForDoy and seasonSlugForDoy", () => {
  // Produces warmer summer temperatures than winter across the annual cycle.
  it("estimates warmer temperatures in summer than winter", () => {
    const summer = temperatureForDoy(185);
    const winter = temperatureForDoy(350);
    assert.ok(summer > 18);
    assert.ok(winter < 6);
  });

  // Maps named seasonal days of year to their preset slugs and falls back to custom.
  it("classifies spring summer autumn winter and custom days of year", () => {
    assert.equal(seasonSlugForDoy(120), "spring");
    assert.equal(seasonSlugForDoy(185), "summer");
    assert.equal(seasonSlugForDoy(288), "autumn");
    assert.equal(seasonSlugForDoy(350), "winter");
    assert.equal(seasonSlugForDoy(15), "winter");
    assert.equal(seasonSlugForDoy(240), "custom");
  });
});

describe("stateFromHash", () => {
  // Returns succession preset defaults when given an empty or missing hash.
  it("returns default succession state for empty hash", () => {
    const s = stateFromHash("");
    assert.deepEqual(s, {
      preset: "succession",
      year: PRESET_DEFAULTS.succession.year,
      seed: 42,
      doy: 185,
      tempC: 22,
      sunHour: 16.3,
      tool: "orbit",
      cam: "canopy",
      hillside: false,
    });
    assert.deepEqual(stateFromHash(null), s);
  });

  // Parses preset, year, seed, named season, tool, camera, and hillside parameters cleanly.
  it("parses valid preset year seed season tool and camera parameters", () => {
    const s = stateFromHash("#preset=storm-gap&year=240&seed=99&season=autumn&tool=fell&cam=floor");
    assert.deepEqual(s, {
      preset: "storm-gap",
      year: 240,
      seed: 99,
      doy: SEASON_PRESETS.autumn.doy,
      tempC: SEASON_PRESETS.autumn.tempC,
      sunHour: SEASON_PRESETS.autumn.sunHour,
      tool: "fell",
      cam: "floor",
      hillside: false,
    });
    const hill = stateFromHash("#preset=succession&season=autumn&cam=hillside");
    assert.equal(hill.hillside, true);
    assert.equal(hill.cam, "hillside");
    const explicitOff = stateFromHash("#preset=succession&cam=hillside&hillside=0");
    assert.equal(explicitOff.hillside, false);
  });

  // Clamps out-of-range years/days and rejects unknown presets, tools, cameras, and negative seeds.
  it("clamps out of range values and ignores invalid preset tool or camera", () => {
    const s = stateFromHash("#preset=unknown&year=9999&seed=-5&doy=999&tool=axe&cam=drone");
    assert.equal(s.preset, "succession");
    assert.equal(s.year, 500);
    assert.equal(s.seed, 42);
    assert.equal(s.doy, 365);
    assert.equal(s.tool, "orbit");
    assert.equal(s.cam, "canopy");

    const low = stateFromHash("#preset=plantation&year=-12");
    assert.equal(low.preset, "plantation");
    assert.equal(low.year, 0);
  });
});

describe("hashFromState", () => {
  // Serializes state cleanly while omitting default summer doy, canopy cam, orbit tool, and seed 42.
  it("omits default doy camera tool and seed when serializing", () => {
    assert.equal(
      hashFromState({ preset: "succession", year: 300, seed: 42, doy: 185, cam: "canopy", tool: "orbit" }),
      "#preset=succession&year=300",
    );
  });

  // Round-trips non-default doy, camera, hillside, tool, and seed through hashFromState and stateFromHash.
  it("round trips non default doy camera tool and seed cleanly", () => {
    const hash = hashFromState({
      preset: "plantation",
      year: 90,
      seed: 777,
      doy: 288,
      cam: "overview",
      hillside: true,
      tool: "storm",
    });
    assert.equal(hash, "#preset=plantation&year=90&doy=288&cam=overview&hillside=1&tool=storm&seed=777");
    const parsed = stateFromHash(hash);
    assert.equal(parsed.preset, "plantation");
    assert.equal(parsed.year, 90);
    assert.equal(parsed.seed, 777);
    assert.equal(parsed.doy, 288);
    assert.equal(parsed.cam, "overview");
    assert.equal(parsed.hillside, true);
    assert.equal(parsed.tool, "storm");
    assert.equal(VALID_PRESETS.length, 3);
    assert.equal(VALID_TOOLS.length, 3);
    assert.equal(VALID_CAMS.length, 6);
    assert.ok(CAMERA_PRESETS.backlit.pitch < 0);
    assert.ok(CAMERA_PRESETS.floor.pitch > 0);
  });
});
