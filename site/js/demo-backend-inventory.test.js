import assert from "node:assert/strict";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

import {
  BUCKET_E_WEBGL2_ALLOWLIST,
  discoverDirectWebGl2Demos,
  discoverPickExecutorDemos,
  formatDemoUrl,
  medianOf,
  parseRealismFlipFloors,
} from "../../scripts/shader-parity/wgsl-demo-inventory.js";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

describe("discoverDirectWebGl2Demos and discoverPickExecutorDemos", () => {
  // Ratchet: asserts direct WebGL2 demos equal the 6-demo Bucket-E allowlist and every other 3D demo uses pickExecutor.
  it("every_3d_demo_picks_its_executor", () => {
    const direct = discoverDirectWebGl2Demos(REPO_ROOT);
    assert.deepEqual(
      direct,
      [...BUCKET_E_WEBGL2_ALLOWLIST].sort(),
      `Direct WebGL2 demos diverged from Bucket-E allowlist: got [${direct.join(", ")}]`,
    );
    assert.ok(direct.length <= 6, `expected <= 6 direct WebGL2 demos, got ${direct.length}`);

    const picked = discoverPickExecutorDemos(REPO_ROOT);
    assert.ok(picked.length >= 51, `expected >= 51 pickExecutor demos, got ${picked.length}`);
    for (const slug of direct) {
      assert.ok(!picked.includes(slug), `Bucket-E demo ${slug} unexpectedly also calls pickExecutor`);
    }
  });
});

describe("parseRealismFlipFloors medianOf and formatDemoUrl", () => {
  // Parses realism-floor.txt flip thresholds and computes exact medians and demo URLs.
  it("parses flip floors and formats demo URLs and medians", () => {
    const floors = parseRealismFlipFloors(REPO_ROOT);
    assert.ok(floors.size > 0, "expected non-empty realism-floor.txt flip entries");
    for (const [slug, val] of floors.entries()) {
      assert.ok(typeof slug === "string" && slug.length > 0);
      assert.ok(Number.isFinite(val) && val >= 0 && val <= 1);
    }

    assert.equal(medianOf([]), null);
    assert.equal(medianOf([9, 1, 5]), 5);
    assert.equal(medianOf([10, 2, 6, 4]), 5);

    assert.equal(
      formatDemoUrl("http://127.0.0.1:8080", "aurora", "?embed&webgpu=0", "preset=storm"),
      "http://127.0.0.1:8080/demos/aurora/?embed&webgpu=0#preset=storm",
    );
    assert.equal(
      formatDemoUrl("http://127.0.0.1:8080", "aurora", "?embed", "#preset=storm"),
      "http://127.0.0.1:8080/demos/aurora/?embed#preset=storm",
    );
    assert.equal(
      formatDemoUrl("http://127.0.0.1:8080", "aurora", "?embed", ""),
      "http://127.0.0.1:8080/demos/aurora/?embed",
    );
  });
});
