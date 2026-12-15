import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { loadFilms } from "../js/engines/films.js";

describe("films_deterministic", () => {
  // Compiled simbiguity_films_wasm.wasm produces identical fingerprints for equal seeds across all four scenes.
  it("produces bit-identical fingerprints for equal seeds in WebAssembly", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_films_wasm.wasm", import.meta.url),
    );
    const api = await loadFilms(wasmBytes);

    for (const sceneName of ["bubble", "catenoid", "plateau", "foam"]) {
      const a = api.scene(sceneName, 42);
      const b = api.scene(sceneName, 42);
      assert.equal(a.step(0.5), 0);
      assert.equal(b.step(0.5), 0);

      const fpA = a.fingerprint();
      const fpB = b.fingerprint();
      assert.notEqual(fpA, 0n);
      assert.equal(fpA, fpB);

      const ro = a.readouts();
      assert.equal(ro.scene, sceneName);
      assert.equal(typeof ro.timeS, "number");
      assert.ok(a.frame(320, 200).length > 16);

      a.free();
      b.free();
    }
  });

  // Pushing catenoid ring separation past critical h/R triggers pinch-off to two flat discs in WASM.
  it("snaps catenoid to two discs past critical separation in WebAssembly", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_films_wasm.wasm", import.meta.url),
    );
    const api = await loadFilms(wasmBytes);
    const cat = api.scene("catenoid", 42);
    const ro0 = cat.readouts();
    assert.equal(ro0.pinched, false);

    cat.setRatio(1.42);
    const ro1 = cat.readouts();
    assert.equal(ro1.pinched, true);
    assert.equal(ro1.neckRatio, 0);
    cat.free();
  });
});
