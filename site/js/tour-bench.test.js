// Unit tests for scripts/browser-bench/tour-helpers.js, tour.js, and --tour CLI flag.

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { parseCliArgs } from "../../scripts/browser-bench/args.js";
import {
  buildTourProbeInitScript,
  buildTourUrl,
  loadBakedTour,
  measureTour,
  splitIntervalsByStops,
} from "../../scripts/browser-bench/tour.js";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");

describe("loadBakedTour", () => {
  // Loads all five baked tour.json files and verifies schema and <= 64 KiB size.
  it("loads baked tours for all five 3D demos with poses and stops", () => {
    for (const slug of ["flagship-room", "house", "walk", "forest", "caustics"]) {
      const tour = loadBakedTour(REPO_ROOT, slug);
      assert.equal(tour.version, 1);
      assert.equal(tour.slug, slug);
      assert.equal(tour.hz, 60);
      assert.ok(Array.isArray(tour.poses) && tour.poses.length >= 600);
      assert.ok(Array.isArray(tour.stops) && tour.stops.length >= 2);
    }
    assert.throws(() => loadBakedTour(REPO_ROOT, "does-not-exist"));
  });
});

describe("buildTourUrl", () => {
  // Builds deterministic frame-clock and time-clock URLs while merging extra query parameters and hash.
  it("builds tour URLs with frame clock extra query and normalized hash", () => {
    assert.equal(
      buildTourUrl(4123, "flagship-room", { hash: "preset=noon" }),
      "http://127.0.0.1:4123/site/demos/flagship-room/index.html?tour=main&tourClock=frame#preset=noon",
    );
    assert.equal(
      buildTourUrl(4123, "caustics", {
        tourName: "orbit",
        clock: "time",
        hash: "#preset=ripples",
        extraQuery: "?webgpu=1&tour=ignored",
      }),
      "http://127.0.0.1:4123/site/demos/caustics/index.html?tour=orbit&tourClock=time&webgpu=1#preset=ripples",
    );
  });
});

describe("splitIntervalsByStops", () => {
  // Splits frame-tagged rAF intervals into travel and stop buckets with summary statistics.
  it("splits rAF samples into per-segment travel and stop stats", () => {
    const stops = [
      { name: "noon-entry", firstFrame: 0, lastFrame: 10 },
      { name: "window-light", firstFrame: 20, lastFrame: 30 },
    ];
    const samples = [
      { frame: 2, intervalMs: 16.0 },
      { frame: 8, intervalMs: 17.0 },
      { frame: 15, intervalMs: 20.0 },
      { frame: 25, intervalMs: 15.0 },
      { frame: 40, intervalMs: 22.0 },
      { frame: 41, intervalMs: -1 },
    ];
    const segs = splitIntervalsByStops(samples, stops);
    assert.deepEqual(
      segs.map((s) => [s.name, s.kind, s.stats.count]),
      [
        ["noon-entry", "stop", 2],
        ["to-window-light", "travel", 1],
        ["window-light", "stop", 1],
        ["after-window-light", "travel", 1],
      ],
    );
    assert.equal(segs[0].stats.p50, 16.5);

    const noStops = splitIntervalsByStops([{ frame: 0, intervalMs: 16.7 }], []);
    assert.equal(noStops.length, 1);
    assert.equal(noStops[0].name, "tour");
  });
});

describe("buildTourProbeInitScript and CLI --tour", () => {
  // Generates syntactically valid init script and parses --tour boolean CLI flag.
  it("builds valid probe init script and parses --tour CLI flag", () => {
    const src = buildTourProbeInitScript();
    assert.match(src, /__simbiguityTourProbe/);
    assert.doesNotThrow(() => new Function(src));
    assert.equal(parseCliArgs([]).tour, false);
    assert.equal(parseCliArgs(["--walk", "5", "--tour"]).tour, true);
  });
});

describe("measureTour", () => {
  // Refuses software adapters unless allowSoftwareWalk is explicitly enabled.
  it("refuses software adapter measurements without allowSoftwareWalk", async () => {
    let closed = false;
    const fakePage = {
      addInitScript: async () => {},
      goto: async () => {},
      waitForFunction: async () => {},
      evaluate: async () => ({
        renderer: "webgpu",
        rendererLabel: "SwiftShader",
        rendererDetail: "Google SwiftShader",
        isFallback: true,
        marks: {},
      }),
      close: async () => {
        closed = true;
      },
    };
    const fakeBrowser = { newPage: async () => fakePage };
    await assert.rejects(
      () => measureTour(fakeBrowser, 4000, "flagship-room", { rootDir: REPO_ROOT }),
      /Refusing to report flagship-room tour usability numbers from software adapter/,
    );
    assert.equal(closed, true);
  });
});
