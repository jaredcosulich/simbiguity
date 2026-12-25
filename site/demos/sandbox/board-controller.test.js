import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  computeTargetCanvasSize,
  createSandboxSession,
  loadInitialSandboxBoard,
  readOutBuffer,
  seedStarterCircuit,
} from "./board-controller.js";

function makeFakeWasm({ shareStatus = 0, outText = "", issueText = "", parts = {} } = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  let nextAlloc = 256;
  const placed = [];
  const removed = [];
  const setValues = [];
  const calls = [];
  let currentOut = outText;
  let nextPickCell = { bx: 2, bz: 3 };

  const writeOut = (str) => {
    const bytes = new TextEncoder().encode(str);
    new Uint8Array(memory.buffer, 64, bytes.length).set(bytes);
    currentOut = str;
    return bytes.length;
  };
  if (outText) writeOut(outText);

  const w = {
    memory,
    placed,
    removed,
    setValues,
    calls,
    setPickCell(bx, bz) { nextPickCell = { bx, bz }; },
    setOutText(str) { writeOut(str); },
    circuits_view_out_ptr: () => 64,
    circuits_view_out_len: () => new TextEncoder().encode(currentOut).length,
    circuits_view_mem_alloc: (size) => {
      const aligned = (nextAlloc + 7) & ~7;
      nextAlloc = aligned + size;
      return aligned;
    },
    circuits_view_mem_free: (ptr, len) => { calls.push(["free", ptr, len]); },
    circuits_view_sandbox_place: (h, kind, bx, bz, rot) => {
      placed.push({ h, kind, bx, bz, rot });
      return 0;
    },
    circuits_view_sandbox_remove: (h, bx, bz) => {
      removed.push({ h, bx, bz });
      return 0;
    },
    circuits_view_sandbox_set_value: (h, bx, bz, val) => {
      setValues.push({ h, bx, bz, val });
      return 0;
    },
    circuits_view_sandbox_load_share: (h, ptr) => {
      const view = new Uint8Array(memory.buffer, ptr);
      let end = 0;
      while (view[end] !== 0 && end < 64) end++;
      const decoded = new TextDecoder().decode(view.subarray(0, end));
      calls.push(["load_share", h, decoded]);
      return shareStatus;
    },
    circuits_view_sandbox_issue_text: () => {
      if (issueText) {
        writeOut(issueText);
        return issueText.length;
      }
      return 0;
    },
    circuits_view_sandbox_part_info: (_h, cid, v1Ptr, vPtr, iPtr) => {
      const p = parts[cid];
      if (!p) return 0;
      const f64 = new Float64Array(memory.buffer);
      f64[v1Ptr / 8] = p.v1;
      f64[vPtr / 8] = p.voltage;
      f64[iPtr / 8] = p.current;
      return p.kind;
    },
    circuits_view_sandbox_part_cell: (_h, cid, xPtr, zPtr) => {
      const p = parts[cid];
      if (!p || !p.cell) return 0;
      const i32 = new Int32Array(memory.buffer);
      i32[xPtr / 4] = p.cell.bx;
      i32[zPtr / 4] = p.cell.bz;
      return 1;
    },
    circuits_view_sandbox_pick_cell: (_h, _x, _y, _w, _ht, xPtr, zPtr) => {
      const i32 = new Int32Array(memory.buffer);
      i32[xPtr / 4] = nextPickCell.bx;
      i32[zPtr / 4] = nextPickCell.bz;
      return 0;
    },
    circuits_view_sandbox_reset: (h) => { calls.push(["reset", h]); },
    circuits_view_sandbox_undo: (h) => { calls.push(["undo", h]); },
    circuits_view_sandbox_redo: (h) => { calls.push(["redo", h]); },
    circuits_view_sandbox_share: (h) => {
      calls.push(["share", h]);
      writeOut("SHARE123");
      return 8;
    },
  };
  return w;
}

describe("readOutBuffer", () => {
  // Returns an empty string when the WASM output buffer length is zero or negative.
  it("returns empty string for zero or negative length", () => {
    const w = makeFakeWasm({ outText: "" });
    assert.equal(readOutBuffer(w), "");
    assert.equal(readOutBuffer({ ...w, circuits_view_out_len: () => -1 }), "");
  });

  // Decodes UTF-8 strings from the static output buffer without freeing the static slice.
  it("decodes UTF-8 bytes from the static output buffer", () => {
    const w = makeFakeWasm({ outText: "9V short circuit" });
    assert.equal(readOutBuffer(w), "9V short circuit");
    assert.equal(w.calls.length, 0);
  });
});

describe("seedStarterCircuit", () => {
  // Places a 9V battery, a bulb, and two closing wires to form a lit loop.
  it("places battery bulb and two closing wires on the board", () => {
    const w = makeFakeWasm();
    seedStarterCircuit(w, 7);
    assert.deepEqual(w.placed, [
      { h: 7, kind: 1, bx: 0, bz: 0, rot: 90 },
      { h: 7, kind: 3, bx: 1, bz: 0, rot: 90 },
      { h: 7, kind: 4, bx: 0, bz: 0, rot: 0 },
      { h: 7, kind: 4, bx: 0, bz: 1, rot: 0 },
    ]);
  });
});

describe("loadInitialSandboxBoard", () => {
  // Seeds the starter circuit when the URL hash is empty or only a hash character.
  it("seeds starter circuit when hash is empty", () => {
    const w = makeFakeWasm();
    assert.equal(loadInitialSandboxBoard(w, 1, ""), "starter");
    assert.equal(w.placed.length, 4);
    const w2 = makeFakeWasm();
    assert.equal(loadInitialSandboxBoard(w2, 1, "#"), "starter");
    assert.equal(w2.placed.length, 4);
  });

  // Loads a valid share code from the hash and frees the temporary allocation without seeding.
  it("loads valid share code from hash", () => {
    const w = makeFakeWasm({ shareStatus: 0 });
    assert.equal(loadInitialSandboxBoard(w, 2, "#ABC99"), "share");
    assert.equal(w.placed.length, 0);
    assert.deepEqual(w.calls[0], ["load_share", 2, "ABC99"]);
    assert.equal(w.calls[1][0], "free");
  });

  // Falls back to the starter circuit when the share code fails to load.
  it("falls back to starter circuit on invalid share hash", () => {
    const w = makeFakeWasm({ shareStatus: -1 });
    assert.equal(loadInitialSandboxBoard(w, 3, "#BROKEN"), "starter");
    assert.equal(w.placed.length, 4);
  });
});

describe("computeTargetCanvasSize", () => {
  // Caps software WebGL canvases to 640px wide at 1x device pixel ratio.
  it("caps software WebGL backing width at 640 pixels", () => {
    assert.deepEqual(
      computeTargetCanvasSize({ clientWidth: 1280, clientHeight: 960, width: 100, height: 100 }, true, 2),
      { width: 640, height: 480 },
    );
  });

  // Scales hardware WebGL canvases by clamped DPR up to 1920px wide and falls back to canvas attributes.
  it("scales hardware WebGL canvases with DPR cap and attribute fallback", () => {
    assert.deepEqual(
      computeTargetCanvasSize({ clientWidth: 600, clientHeight: 400, width: 100, height: 100 }, false, 3),
      { width: 1200, height: 800 },
    );
    assert.deepEqual(
      computeTargetCanvasSize({ clientWidth: 0, clientHeight: 0, width: 960, height: 720 }, false, 1),
      { width: 960, height: 720 },
    );
  });
});

describe("createSandboxSession", () => {
  // Syncs camera and meshes, populates issue text, and auto-inspects the first non-wire part.
  it("syncs board meshes issue text and inspects first non-wire part", () => {
    const w = makeFakeWasm({
      issueText: "Overload",
      parts: {
        1: { kind: 4, v1: 0, voltage: 0, current: 0.3, cell: { bx: 0, bz: 0 } },
        2: { kind: 1, v1: 9, voltage: 9, current: 0.33, cell: { bx: 0, bz: 0 } },
      },
    });
    const cameras = [];
    const uploaded = [];
    let shownPart = null;
    let emptyCount = 0;
    const c3d = {
      setCamera: (...args) => cameras.push(args),
      meshes: () => [{ id: 1, vertices: new Float32Array([0]), indices: new Uint32Array([0]) }],
      pick: () => 0,
    };
    const exec = { uploadMesh: (id) => uploaded.push(id) };
    const errorEl = { textContent: "" };
    const inspector = {
      showEmpty: () => { emptyCount += 1; },
      showPart: (info, cell, handlers) => { shownPart = { info, cell, handlers }; },
    };

    const session = createSandboxSession({ w, handle: 5, c3d, exec, errorEl, inspector });
    const synced = session.syncBoard();
    assert.deepEqual(synced.camera, [25, 38, 8.5]);
    assert.deepEqual(synced.uploadedMeshes, [1]);
    assert.equal(synced.issueText, "Overload");
    assert.equal(cameras.length, 1);
    assert.equal(uploaded.length, 1);
    assert.equal(errorEl.textContent, "Overload");

    const inspected = session.inspectFirstPart();
    assert.equal(inspected.info.kind, 1);
    assert.equal(shownPart.info.voltage, 9);
    shownPart.handlers.onValueChange(12);
    assert.deepEqual(w.setValues, [{ h: 5, bx: 0, bz: 0, val: 12 }]);
    shownPart.handlers.onRemove();
    assert.deepEqual(w.removed, [{ h: 5, bx: 0, bz: 0 }]);
    assert.equal(emptyCount, 1);
  });

  // Handles toolbar actions and board clicks across place inspect and remove modes.
  it("dispatches toolbar actions and canvas click modes", () => {
    const w = makeFakeWasm({
      parts: { 3: { kind: 5, v1: 100, voltage: 4.5, current: 0.045, cell: { bx: 2, bz: 3 } } },
    });
    let pickHit = 0;
    const shared = [];
    const c3d = {
      setCamera: () => {},
      meshes: () => [],
      pick: () => pickHit,
    };
    const exec = { uploadMesh: () => {} };
    const inspector = { showEmpty: () => {}, showPart: () => {} };

    const session = createSandboxSession({
      w,
      handle: 9,
      c3d,
      exec,
      inspector,
      onShareUrl: (code) => shared.push(code),
    });

    assert.equal(session.handleToolbarAction("btn-clear"), "Board cleared.");
    assert.equal(session.handleToolbarAction("btn-undo"), "");
    assert.equal(session.handleToolbarAction("btn-redo"), "");
    const shareStatus = session.handleToolbarAction("btn-share");
    assert.equal(shareStatus, "Share link updated in URL (#SHARE123).");
    assert.equal(shared.length, 1);
    assert.equal(session.handleToolbarAction("btn-unknown"), null);

    const placeRes = session.handleBoardClick(50, 50, 300, 300);
    assert.deepEqual(placeRes, { action: "place", kind: 5, rotation: 90, bx: 2, bz: 3 });

    pickHit = 3;
    const inspectRes = session.handleBoardClick(50, 50, 300, 300);
    assert.deepEqual(inspectRes, { action: "inspect", cid: 3, bx: 2, bz: 3 });

    session.setTool({ mode: "remove" });
    const removeRes = session.handleBoardClick(50, 50, 300, 300);
    assert.deepEqual(removeRes, { action: "remove", bx: 2, bz: 3 });
  });
});
