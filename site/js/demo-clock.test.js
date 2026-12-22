import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { MAX_FRAME, frameAdvance, preRunSlices } from "./demo-clock.js";
import { FramePacer, startFrameLoop } from "./frame-pacer.js";
import { frameAdvance as thermalFrameAdvance } from "../demos/thermal/state.js";
import { formatReadouts } from "../demos/circuit-lab/readouts.js";

describe("frameAdvance", () => {
  // A live page runs the frame's real time times its speed: a 50 ms frame
  // at a minute a second is 3 simulated seconds.
  it("scales real time by the speed", () => {
    assert.equal(frameAdvance({ t: null, speed: 60 }, 0.05), 3);
  });

  // A long pause (a hidden tab) counts as at most MAX_FRAME, so the scene
  // does not leap ahead on return.
  it("caps a long frame at MAX_FRAME", () => {
    assert.equal(frameAdvance({ t: null, speed: 10 }, 5), MAX_FRAME * 10);
  });

  // A linked moment is held still: nothing to run.
  it("runs nothing while a linked moment is held", () => {
    assert.equal(frameAdvance({ t: 30, speed: 60 }, 0.05), null);
  });

  // Negative or non-finite frame intervals clamp to zero instead of throwing in WASM.
  it("clamps negative and non-finite frame intervals to zero", () => {
    assert.equal(frameAdvance({ t: null, speed: 60 }, -0.05), 0);
    assert.equal(frameAdvance({ t: null, speed: 60 }, Number.NaN), 0);
    assert.equal(frameAdvance({ t: null, speed: 60 }, Number.POSITIVE_INFINITY), 0);
  });
});

describe("demo_page_errors_total", () => {
  // Regression sweep verifying all fixed demo error sources produce zero errors.
  it("demo_page_errors_total", () => {
    let errors = 0;
    const state = { t: null, speed: 60 };
    for (const dt of [-1, -0.001, Number.NaN, 0, 0.016, 10]) {
      const chemSec = frameAdvance(state, dt);
      const thermSec = thermalFrameAdvance(state, dt);
      if (!Number.isFinite(chemSec) || chemSec < 0) errors += 1;
      if (!Number.isFinite(thermSec) || thermSec < 0) errors += 1;
    }
    try {
      let queued = null;
      const loop = startFrameLoop(() => {}, new FramePacer(), {
        raf: (fn) => { queued = fn; },
        now: () => 16,
        gpuTimer: { busy: () => false },
      });
      queued?.();
      loop.stop();
    } catch {
      errors += 1;
    }
    const readouts = formatReadouts({ "Current (A)": 0.02, "Vf (V)": 1.8 });
    if (readouts.includes("[object Object]")) errors += 1;
    const ico = fs.readFileSync(new URL("../favicon.ico", import.meta.url));
    if (ico.length < 22 || ico[0] !== 0 || ico[1] !== 0 || ico[2] !== 1 || ico[3] !== 0) {
      errors += 1;
    }
    assert.equal(errors, 0);
  });
});

describe("preRunSlices", () => {
  // 9000 s in hour slices is two whole hours and the half hour left.
  it("cuts a pre-run into slices with the remainder last", () => {
    assert.deepEqual(preRunSlices(9000, 3600), [3600, 3600, 1800]);
  });

  // No moment, or a zero one, needs no pre-run.
  it("returns nothing for a null or zero time", () => {
    assert.deepEqual(preRunSlices(null, 10), []);
    assert.deepEqual(preRunSlices(0, 10), []);
  });

  // A pre-run shorter than one slice is a single slice of itself.
  it("keeps a short pre-run whole", () => {
    assert.deepEqual(preRunSlices(4, 10), [4]);
  });
});
