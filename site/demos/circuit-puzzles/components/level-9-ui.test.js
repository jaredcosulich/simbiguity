import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { parseHashParams } from "./url-state.js";
import { getLevelHintSpec, updateLevelHintUI } from "./level-select.js";
import {
  shouldShowSwapCellAction,
  updateSwapCellUI,
  bindSwapCellAction,
} from "./swap-cell-action.js";
import { applyShareCode, uploadViewMeshes } from "./level-loader.js";
import { syncCanvasSize, drawView } from "./viewport.js";

describe("parseHashParams", () => {
  // Defaults to level 1 with no share code and swap disabled when the hash is empty or missing.
  it("defaults to level 1 when hash is empty", () => {
    assert.deepEqual(parseHashParams(""), { level: "1", shareCode: null, swap: false });
    assert.deepEqual(parseHashParams("#"), { level: "1", shareCode: null, swap: false });
    assert.deepEqual(parseHashParams(null), { level: "1", shareCode: null, swap: false });
  });

  // Extracts level 9 and enables swap only when swap equals 1.
  it("parses level 9 with swap flag and share code", () => {
    assert.deepEqual(parseHashParams("#level=9&swap=1"), {
      level: "9",
      shareCode: null,
      swap: true,
    });
    assert.deepEqual(parseHashParams("#level=9&swap=0&s=abc"), {
      level: "9",
      shareCode: "abc",
      swap: false,
    });
    assert.deepEqual(parseHashParams("level=4&s=xyz"), {
      level: "4",
      shareCode: "xyz",
      swap: false,
    });
  });
});

describe("getLevelHintSpec", () => {
  // Returns the flat-battery hint with a link to the RC charging torch demo on level 9.
  it("returns torch demo link for level 9", () => {
    const spec = getLevelHintSpec("9");
    assert.equal(spec.linkHref, "../rc-charging/#torch");
    assert.match(spec.linkText, /RC charging/i);
    assert.match(spec.text, /flat/i);
    assert.equal(spec.suffix, ".");
  });

  // Returns the standard placement hint with no external link for levels 1 through 8.
  it("returns default placement hint without link for other levels", () => {
    for (const lvl of ["1", "2", "8", 3]) {
      const spec = getLevelHintSpec(lvl);
      assert.equal(spec.linkHref, null);
      assert.equal(spec.linkText, null);
      assert.match(spec.text, /snap points/i);
    }
  });
});

describe("updateLevelHintUI", () => {
  // Renders the level 9 hint text and RC charging link into the hint element, and plain text for other levels.
  it("renders level 9 link and default text into hint element", () => {
    const children = [];
    const hintEl = {
      textContent: "",
      append(...nodes) {
        children.push(...nodes);
      },
    };
    const prevDocument = globalThis.document;
    globalThis.document = {
      getElementById: (id) => (id === "hint" ? hintEl : null),
      createTextNode: (text) => ({ nodeType: 3, text }),
      createElement: (tag) => ({ tagName: tag.toUpperCase(), href: "", textContent: "" }),
    };
    try {
      updateLevelHintUI("9");
      const linkNode = children.find((n) => n.tagName === "A");
      assert.ok(linkNode);
      assert.equal(linkNode.href, "../rc-charging/#torch");
      assert.match(linkNode.textContent, /RC charging/i);

      children.length = 0;
      updateLevelHintUI("1");
      assert.equal(children.length, 0);
      assert.match(hintEl.textContent, /snap points/i);
    } finally {
      if (prevDocument === undefined) {
        delete globalThis.document;
      } else {
        globalThis.document = prevDocument;
      }
    }
  });
});

describe("shouldShowSwapCellAction", () => {
  // Shows the quick swap action only on level 9 while goals remain unsolved.
  it("shows swap button only on unsolved level 9", () => {
    assert.equal(shouldShowSwapCellAction("9", false), true);
    assert.equal(shouldShowSwapCellAction(9, false), true);
    assert.equal(shouldShowSwapCellAction("9", true), false);
    assert.equal(shouldShowSwapCellAction("1", false), false);
    assert.equal(shouldShowSwapCellAction("8", false), false);
  });
});

describe("updateSwapCellUI and bindSwapCellAction", () => {
  // Toggles the visible class on the swap button for level 9 and binds its click callback.
  it("toggles swap button visibility and invokes click callback", () => {
    let lastVisible = null;
    let clickHandler = null;
    const swapBtn = {
      classList: {
        toggle: (_cls, force) => {
          lastVisible = force;
        },
      },
      addEventListener: (event, fn) => {
        if (event === "click") clickHandler = fn;
      },
    };
    const prevDocument = globalThis.document;
    globalThis.document = {
      getElementById: (id) => (id === "btn-swap-cell" ? swapBtn : null),
    };
    try {
      const shown = updateSwapCellUI("9", false);
      assert.equal(shown, true);
      assert.equal(lastVisible, true);

      const hiddenWhenSolved = updateSwapCellUI("9", true);
      assert.equal(hiddenWhenSolved, false);
      assert.equal(lastVisible, false);

      const hiddenOnLevelOne = updateSwapCellUI("1", false);
      assert.equal(hiddenOnLevelOne, false);

      let swaps = 0;
      const bound = bindSwapCellAction(() => {
        swaps += 1;
      });
      assert.equal(bound, true);
      assert.equal(typeof clickHandler, "function");
      clickHandler();
      assert.equal(swaps, 1);
    } finally {
      if (prevDocument === undefined) {
        delete globalThis.document;
      } else {
        globalThis.document = prevDocument;
      }
    }
  });
});

describe("applyShareCode", () => {
  // Encodes the share code into WASM memory, frees it, and reports success or bridge errors.
  it("loads valid share codes and returns bridge errors on failure", () => {
    const buffer = new ArrayBuffer(256);
    const bytes = new Uint8Array(buffer);
    const freed = [];
    let nextPtr = 16;
    const makeWasm = (loadResult, errText = "") => {
      const errBytes = new TextEncoder().encode(errText);
      bytes.set(errBytes, 128);
      return {
        memory: { buffer },
        circuits_view_mem_alloc: (len) => {
          const ptr = nextPtr;
          nextPtr += len;
          return ptr;
        },
        circuits_view_mem_free: (ptr, len) => freed.push([ptr, len]),
        circuits_view_puzzle_load_share: () => loadResult,
        circuits_view_last_error_ptr: () => 128,
        circuits_view_last_error_len: () => errBytes.length,
      };
    };

    const ok = applyShareCode(makeWasm(0), 7, "CODE1");
    assert.deepEqual(ok, { ok: true, error: null });
    assert.equal(freed.length, 1);

    const bad = applyShareCode(makeWasm(-1, "Share link is corrupted."), 7, "BAD");
    assert.deepEqual(bad, { ok: false, error: "Share link is corrupted." });
    assert.equal(freed.length, 2);
  });
});

describe("uploadViewMeshes", () => {
  // Uploads every mesh emitted by the view and returns the uploaded mesh ids, or empty for a null view.
  it("uploads each view mesh and ignores null view", () => {
    const exec = { uploadMesh: () => {} };
    const none = uploadViewMeshes(null, exec);
    assert.deepEqual(none, []);

    const view = {
      meshes: () => [
        { id: 10, vertices: [0], indices: [0] },
        { id: 20, vertices: [1], indices: [1] },
      ],
    };
    const uploaded = uploadViewMeshes(view, exec);
    assert.deepEqual(uploaded, [10, 20]);
  });
});

describe("syncCanvasSize", () => {
  // Scales canvas backing dimensions by device pixel ratio and executes a frame when a view exists.
  it("resizes canvas to scaled CSS pixels and draws frames", () => {
    const canvas = { clientWidth: 320, clientHeight: 200, width: 0, height: 0 };
    assert.deepEqual(syncCanvasSize(canvas, 2), [640, 400]);
    assert.equal(canvas.width, 640);
    assert.equal(canvas.height, 400);

    const frames = [];
    const exec = { execute: (cmd) => frames.push(cmd) };
    drawView(null, canvas, exec);
    assert.equal(frames.length, 0);

    globalThis.window = { devicePixelRatio: 1 };
    const view = { frame: (w, h) => ({ w, h }) };
    drawView(view, canvas, exec);
    delete globalThis.window;
    assert.deepEqual(frames, [{ w: 320, h: 200 }]);
  });
});
