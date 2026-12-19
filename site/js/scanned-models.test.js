import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { fetchScannedModels } from "./scanned-models.js";

describe("fetchScannedModels", () => {
  // Resolves string ids against baseUrl and returns non-empty Uint8Array entries in order.
  it("fetches string model ids and returns key byte pairs", async () => {
    const enc = new TextEncoder();
    const dec = new TextDecoder();
    const fakeFetch = async (url) => {
      const payload = enc.encode(String(url));
      return {
        ok: true,
        arrayBuffer: async () => payload.buffer.slice(payload.byteOffset, payload.byteOffset + payload.byteLength),
      };
    };
    const result = await fetchScannedModels(
      ["ceramic_vase", "alarm_clock"],
      "https://example.test/site/models/",
      fakeFetch,
    );
    assert.equal(result.length, 2);
    assert.equal(result[0][0], "ceramic_vase");
    assert.equal(dec.decode(result[0][1]), "https://example.test/site/models/ceramic_vase.sbmesh");
    assert.equal(result[1][0], "alarm_clock");
    assert.equal(dec.decode(result[1][1]), "https://example.test/site/models/alarm_clock.sbmesh");
  });

  // Supports numeric slot pairs and drops HTTP failures, empty buffers, and thrown network errors.
  it("supports custom slot pairs and skips failed or empty fetches", async () => {
    const fakeFetch = async (url) => {
      const s = String(url);
      if (s.endsWith("boulder_01.sbmesh")) {
        return { ok: true, arrayBuffer: async () => Uint8Array.from([1, 2, 3]).buffer };
      }
      if (s.endsWith("boulder_02.sbmesh")) {
        return { ok: false, arrayBuffer: async () => new ArrayBuffer(0) };
      }
      if (s.endsWith("empty.sbmesh")) {
        return { ok: true, arrayBuffer: async () => new ArrayBuffer(0) };
      }
      throw new Error("offline");
    };
    const result = await fetchScannedModels(
      [
        [0, "boulder_01.sbmesh"],
        [1, "boulder_02.sbmesh"],
        [2, "empty.sbmesh"],
        [3, "missing.sbmesh"],
      ],
      "https://example.test/models/",
      fakeFetch,
    );
    assert.equal(result.length, 1);
    assert.equal(result[0][0], 0);
    assert.deepEqual([...result[0][1]], [1, 2, 3]);
  });

  // Returns an empty array when given an empty list or invalid input without calling fetch.
  it("returns empty array for empty or non-array spec lists", async () => {
    let called = false;
    const fakeFetch = async () => {
      called = true;
      return { ok: true, arrayBuffer: async () => new ArrayBuffer(4) };
    };
    assert.deepEqual(await fetchScannedModels([], "https://example.test/models/", fakeFetch), []);
    assert.deepEqual(await fetchScannedModels(null, "https://example.test/models/", fakeFetch), []);
    assert.equal(called, false);
  });
});
