// Tests for the shared bridge loader. They use fake export objects (plain
// functions and an ArrayBuffer), so they run in node without any .wasm.

import assert from "node:assert/strict";
import { test } from "node:test";

import {
  clearEarlyStart,
  setEarlyModule,
} from "../early-start.js";
import {
  Bridge,
  BridgeError,
  BridgeVersionError,
  bridgeFromExports,
  checkBridge,
  instantiate,
  preferSimd,
  supportsSimd,
  wasmUrlFor,
} from "./bridge.js";
import * as physics from "./physics.js";

/** A fake physics bridge that reports `version` and has every export. */
function fakePhysics(version, overrides = {}) {
  const w = { memory: { buffer: new ArrayBuffer(256) } };
  for (const name of physics.EXPORTS) w[name] = () => 0;
  w.physics_abi_version = () => version;
  return Object.assign(w, overrides);
}

// wrapper_refuses_an_unsupported_version: a physics.js that speaks version 1,
// handed a .wasm that speaks version 2 (a file from another release), must
// refuse to start, and its message must name both versions and say what to
// do, instead of failing later in a confusing way.
test("wrapper_refuses_an_unsupported_version", () => {
  assert.throws(
    () => physics.physicsFromExports(fakePhysics(2)),
    (err) =>
      err instanceof BridgeVersionError &&
      err.message.includes("version 2") &&
      err.message.includes("version 1") &&
      err.message.includes("same release"),
  );
});

// A .wasm built before versions existed has no <engine>_abi_version export.
// That is refused too, and the message says which export is missing.
test("a bridge without a version export is refused", () => {
  const w = fakePhysics(1);
  delete w.physics_abi_version;
  assert.throws(() => physics.physicsFromExports(w), /no physics_abi_version export/);
});

// The right version but a missing export (a hand-edited or truncated file)
// is caught at load time, naming the missing export.
test("a bridge missing an export is refused by name", () => {
  const w = fakePhysics(1);
  delete w.physics_new_box_drop;
  assert.throws(() => checkBridge(w, { engine: "physics", abiVersion: 1, exports: physics.EXPORTS }), /physics_new_box_drop/);
});

// A matching bridge loads, and reports its version back.
test("a matching bridge loads and reports its version", () => {
  const api = physics.physicsFromExports(fakePhysics(1));
  assert.equal(api.bridge.abiVersion, 1);
});

// Negative status codes become BridgeError, carrying the engine, the code and
// the bridge's own message, read from <engine>_last_error_ptr/len.
test("a negative code throws the bridge's own message", () => {
  const message = new TextEncoder().encode("unknown handle 7");
  const w = fakePhysics(1, {
    physics_last_error_ptr: () => 16,
    physics_last_error_len: () => message.length,
  });
  new Uint8Array(w.memory.buffer, 16, message.length).set(message);
  const bridge = bridgeFromExports(w, { engine: "physics", abiVersion: 1, exports: physics.EXPORTS });
  assert.equal(bridge.check(3), 3);
  assert.throws(
    () => bridge.check(-1),
    (err) => err instanceof BridgeError && err.engine === "physics" && err.code === -1 && err.message.includes("unknown handle 7"),
  );
});

// Views read straight from linear memory: write three doubles, read them back.
test("typed views read linear memory", () => {
  const w = fakePhysics(1);
  new Float64Array(w.memory.buffer, 8, 3).set([1.5, -2, 9.81]);
  const bridge = new Bridge(w, "physics");
  assert.deepEqual(Array.from(bridge.f64(8, 3)), [1.5, -2, 9.81]);
});

// The object API calls the renamed exports: create a box drop, step it, and
// see the fixed dt reach physics_advance unchanged.
test("World.step passes the fixed dt to physics_advance", () => {
  const calls = [];
  const w = fakePhysics(1, {
    physics_new_box_drop: () => 5,
    physics_advance: (h, dt) => {
      calls.push([h, dt]);
      return 0;
    },
  });
  const { World } = physics.physicsFromExports(w);
  const world = World.create("box_drop");
  world.step(1 / 60);
  assert.deepEqual(calls, [[5, 1 / 60]]);
});

// supportsSimd probes WebAssembly.validate with a tiny v128.const module and
// returns a boolean (true on modern Node/browsers with baseline simd128).
test("supportsSimd reports WebAssembly SIMD support", () => {
  assert.equal(typeof supportsSimd(), "boolean");
  assert.equal(supportsSimd(), true);
});

// wasmUrlFor rewrites plain .wasm strings and URLs to .simd.wasm when SIMD is
// enabled, preserves query/hash suffixes, and leaves .simd.wasm, non-.wasm and
// scalar-forced inputs untouched.
test("wasmUrlFor rewrites wasm URLs for SIMD and preserves non-matching paths", () => {
  assert.equal(wasmUrlFor("pkg/simbiguity_fluids_wasm.wasm", true), "pkg/simbiguity_fluids_wasm.simd.wasm");
  assert.equal(wasmUrlFor("pkg/simbiguity_fluids_wasm.wasm?v=2#top", true), "pkg/simbiguity_fluids_wasm.simd.wasm?v=2#top");
  assert.equal(wasmUrlFor("pkg/simbiguity_fluids_wasm.simd.wasm", true), "pkg/simbiguity_fluids_wasm.simd.wasm");
  assert.equal(wasmUrlFor("pkg/simbiguity_fluids_wasm.wasm", false), "pkg/simbiguity_fluids_wasm.wasm");
  assert.equal(wasmUrlFor("pkg/not_a_wasm.bin", true), "pkg/not_a_wasm.bin");

  const u = new URL("https://example.test/pkg/simbiguity_physics_wasm.wasm?x=1");
  const simdUrl = wasmUrlFor(u, true);
  assert.ok(simdUrl instanceof URL);
  assert.equal(simdUrl.href, "https://example.test/pkg/simbiguity_physics_wasm.simd.wasm?x=1");
  assert.equal(wasmUrlFor(simdUrl, true), simdUrl);
  assert.equal(wasmUrlFor(u, false), u);
});

// preferSimd respects a ?simd=0 browser query override to force the scalar
// build, and ?simd=1 / default to use SIMD when supported.
test("preferSimd respects simd query parameter override", () => {
  const prevDescriptor = Object.getOwnPropertyDescriptor(globalThis, "location");
  try {
    Object.defineProperty(globalThis, "location", {
      value: { search: "?simd=0" },
      configurable: true,
    });
    assert.equal(preferSimd(), false);

    Object.defineProperty(globalThis, "location", {
      value: { search: "?simd=1" },
      configurable: true,
    });
    assert.equal(preferSimd(), supportsSimd());
  } finally {
    if (prevDescriptor) {
      Object.defineProperty(globalThis, "location", prevDescriptor);
    } else {
      delete globalThis.location;
    }
  }
});

// instantiate tries the sibling .simd.wasm first for URL loads, falls back
// cleanly to the scalar .wasm on 404, and skips the SIMD probe when options.simd
// is explicitly false.
test("instantiate prefers simd wasm and falls back to scalar on 404", async () => {
  const emptyWasm = Uint8Array.of(0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00);
  const originalFetch = globalThis.fetch;
  try {
    // 1. SIMD build present -> fetches only .simd.wasm.
    const seenOk = [];
    globalThis.fetch = async (url) => {
      seenOk.push(String(url));
      return new Response(emptyWasm, { status: 200, headers: { "content-type": "application/wasm" } });
    };
    const instSimd = await instantiate("pkg/test_bridge.wasm");
    assert.ok(instSimd instanceof WebAssembly.Instance);
    assert.deepEqual(seenOk, ["pkg/test_bridge.simd.wasm"]);

    // 2. SIMD build 404 -> falls back to scalar .wasm.
    const seenFallback = [];
    globalThis.fetch = async (url) => {
      const s = String(url);
      seenFallback.push(s);
      if (s.endsWith(".simd.wasm")) return new Response("not found", { status: 404 });
      return new Response(emptyWasm, { status: 200, headers: { "content-type": "application/wasm" } });
    };
    const instFallback = await instantiate("pkg/test_bridge.wasm");
    assert.ok(instFallback instanceof WebAssembly.Instance);
    assert.deepEqual(seenFallback, ["pkg/test_bridge.simd.wasm", "pkg/test_bridge.wasm"]);

    // 3. Explicit { simd: false } -> fetches only scalar .wasm.
    const seenScalar = [];
    globalThis.fetch = async (url) => {
      seenScalar.push(String(url));
      return new Response(emptyWasm, { status: 200, headers: { "content-type": "application/wasm" } });
    };
    const instScalar = await instantiate("pkg/test_bridge.wasm", { simd: false });
    assert.ok(instScalar instanceof WebAssembly.Instance);
    assert.deepEqual(seenScalar, ["pkg/test_bridge.wasm"]);
  } finally {
    globalThis.fetch = originalFetch;
  }
});

// Acceptance invariant instantiate_uses_early_module_without_refetching: when
// early-start already compiled the module for a URL, instantiate reuses it
// with 0 extra fetch calls for both string and URL sources.
test("instantiate_uses_early_module_without_refetching", async () => {
  const emptyWasm = Uint8Array.of(0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00);
  const compiled = await WebAssembly.compile(emptyWasm);
  const originalFetch = globalThis.fetch;
  let fetchCalls = 0;
  try {
    globalThis.fetch = async () => {
      fetchCalls += 1;
      throw new Error("fetch should not be called when early module exists");
    };
    const url = "https://example.test/site/pkg/early_bridge.wasm";
    setEarlyModule(url, Promise.resolve(compiled));
    const inst = await instantiate(url);
    assert.ok(inst instanceof WebAssembly.Instance);
    assert.equal(fetchCalls, 0);

    setEarlyModule(url, Promise.resolve(compiled));
    const instFromUrl = await instantiate(new URL(url));
    assert.ok(instFromUrl instanceof WebAssembly.Instance);
    assert.equal(fetchCalls, 0);
  } finally {
    clearEarlyStart();
    globalThis.fetch = originalFetch;
  }
});

// instantiate_falls_back_when_early_compile_rejects: if the pre-started early
// compile rejects, instantiate falls back cleanly to standard fetch + streaming.
test("instantiate_falls_back_when_early_compile_rejects", async () => {
  const emptyWasm = Uint8Array.of(0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00);
  const originalFetch = globalThis.fetch;
  const fetched = [];
  try {
    globalThis.fetch = async (url) => {
      fetched.push(String(url));
      return new Response(emptyWasm, { status: 200, headers: { "content-type": "application/wasm" } });
    };
    const url = "https://example.test/site/pkg/fallback_bridge.wasm";
    setEarlyModule(url, Promise.reject(new Error("early compile boom")));
    const inst = await instantiate(url, { simd: preferSimd() });
    assert.ok(inst instanceof WebAssembly.Instance);
    assert.equal(fetched.length, 1);
  } finally {
    clearEarlyStart();
    globalThis.fetch = originalFetch;
  }
});
