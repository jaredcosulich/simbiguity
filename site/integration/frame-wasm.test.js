import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import zlib from "node:zlib";

import { loadFrameHost } from "../js/engines/frame.js";
import { loadGlaciers } from "../js/engines/glaciers.js";
import { withChromiumLock } from "../../scripts/browser-bench/chromium-lock.js";

// Native golden 6-frame `grow` command-buffer FNV-1a fingerprint verified by
// `crates/simbiguity-glaciers-wasm/src/tests.rs::glaciers_grow_six_frame_command_fingerprint_matches_repeat`
// (including the 54-word `Look::realistic()` GPU luminance-reduction pass).
const GOLDEN_GROW_6FRAME_CMD_FP = 16282786431343426992n;

// Golden stateless determinism probe digest from `crates/simbiguity-frame-wasm/determinism.toml`.
const GOLDEN_FRAME_DET_PROBE = 12057643250092185413n;

function mixFnv1aU32(acc, v) {
  return BigInt.asUintN(64, (acc ^ BigInt(v >>> 0)) * 0x00000100000001b3n);
}

describe("frame_wasm_pairing", () => {
  // Real compiled simbiguity_glaciers_wasm.wasm paired with simbiguity_frame_wasm.wasm matches
  // the native golden 6-frame grow command-buffer fingerprint bit-for-bit.
  it("glaciers_wasm_pair_matches_native_fingerprint", async () => {
    await withChromiumLock("shared", async () => {
      const glaciersBytes = fs.readFileSync(
        new URL("../pkg/simbiguity_glaciers_wasm.wasm", import.meta.url),
      );
      const frameBytes = fs.readFileSync(
        new URL("../pkg/simbiguity_frame_wasm.wasm", import.meta.url),
      );
      const [glaciers, frameHost] = await Promise.all([
        loadGlaciers(glaciersBytes),
        loadFrameHost(frameBytes),
      ]);

      const det = BigInt.asUintN(64, frameHost.bridge.exports.frame_det_probe(0, 1, 4));
      assert.equal(det, GOLDEN_FRAME_DET_PROBE);
      const replay = BigInt.asUintN(64, frameHost.bridge.exports.frame_det_replay(0, 1, 4, 2));
      assert.equal(replay, BigInt.asUintN(64, frameHost.bridge.exports.frame_det_probe(0, 1, 6)));

      const scene = glaciers.scene("grow", frameHost);
      let h = 0xcbf29ce484222325n;
      for (let frame = 0; frame < 6; frame++) {
        if (frame === 2 || frame === 4) {
          scene.advance(10.0);
        } else if (frame > 0) {
          scene.orbit(0.12, -0.02);
        }
        const words = scene.frame(640, 480);
        assert.ok(words.length > 10, `frame ${frame} produced empty command buffer`);
        h = mixFnv1aU32(h, words.length);
        for (let i = 0; i < words.length; i++) {
          h = mixFnv1aU32(h, words[i]);
        }
      }
      scene.free();

      assert.equal(h, GOLDEN_GROW_6FRAME_CMD_FP);
    });
  });

  // Shipped SIMD frame-host module stays within the 60 KB gzip-9 target budget.
  it("frame_host_simd_gz_bytes", () => {
    const simdBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_frame_wasm.simd.wasm", import.meta.url),
    );
    const gzBytes = zlib.gzipSync(simdBytes, { level: 9 }).byteLength;
    assert.ok(
      gzBytes <= 60_000,
      `simbiguity_frame_wasm.simd.wasm gzip-9 was ${gzBytes} B (target <= 60000 B)`,
    );
  });
});
