// controls.js — DOM button sync, readout updates, pointer drag look and
// keyboard walk wiring for the Flagship Period Room demo.

import { formatReadouts, WALK_KEYS } from "./state.js";

/** Pointer look sensitivity in radians per CSS pixel dragged. */
export const LOOK_RAD_PER_PX = 0.005;

/** Updates `aria-pressed` across preset, showcase mode and seed buttons. */
export function syncButtons(doc, state) {
  for (const btn of doc.querySelectorAll("button[data-preset]")) {
    btn.setAttribute("aria-pressed", String(btn.dataset.preset === state.preset));
  }
  for (const btn of doc.querySelectorAll("button[data-mode]")) {
    btn.setAttribute("aria-pressed", String(btn.dataset.mode === state.mode));
  }
  for (const btn of doc.querySelectorAll("button[data-seed]")) {
    btn.setAttribute("aria-pressed", String(Number(btn.dataset.seed) === state.seed));
  }
}

/** Writes formatted readout values into the side-panel `<dd>` elements. */
export function writeReadouts(doc, readouts, frameMs = 0) {
  const texts = formatReadouts(readouts, frameMs);
  for (const [id, text] of Object.entries(texts)) {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  }
}

/** Wires preset, mode, seed, curtain-breeze toggle and reset controls. */
export function bindFlagshipControls(doc, { onRebuild, onToggleBreeze, onReset }) {
  for (const btn of doc.querySelectorAll("button[data-preset]")) {
    btn.addEventListener("click", () => {
      onRebuild({ preset: btn.dataset.preset, mode: "room" });
    });
  }
  for (const btn of doc.querySelectorAll("button[data-mode]")) {
    btn.addEventListener("click", () => {
      onRebuild({ mode: btn.dataset.mode });
    });
  }
  for (const btn of doc.querySelectorAll("button[data-seed]")) {
    btn.addEventListener("click", () => {
      onRebuild({ seed: Number(btn.dataset.seed) });
    });
  }
  const breezeBtn = doc.getElementById("breeze-toggle");
  breezeBtn?.addEventListener("click", () => {
    const active = onToggleBreeze();
    breezeBtn.setAttribute("aria-pressed", String(Boolean(active)));
  });
  doc.getElementById("reset")?.addEventListener("click", () => {
    onReset();
  });
}

/** Wires pointer-drag first-person look on the demo canvas. */
export function bindPointerLook(canvas, onLook) {
  let dragging = false;
  let prevX = 0;
  let prevY = 0;
  canvas.addEventListener("pointerdown", (e) => {
    dragging = true;
    prevX = e.clientX;
    prevY = e.clientY;
    canvas.setPointerCapture?.(e.pointerId);
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!dragging) return;
    const dx = e.clientX - prevX;
    const dy = e.clientY - prevY;
    prevX = e.clientX;
    prevY = e.clientY;
    onLook(-dx * LOOK_RAD_PER_PX, -dy * LOOK_RAD_PER_PX);
  });
  const endDrag = () => {
    dragging = false;
  };
  canvas.addEventListener("pointerup", endDrag);
  canvas.addEventListener("pointercancel", endDrag);
}

/** Tracks WASD / arrow walk keys on `win` and calls `onStartWalk` on the first key down. */
export function bindWalkKeys(win, keys, onStartWalk) {
  win.addEventListener("keydown", (e) => {
    if (WALK_KEYS.has(e.code)) {
      const wasEmpty = keys.size === 0;
      keys.add(e.code);
      if (wasEmpty) onStartWalk();
    }
  });
  win.addEventListener("keyup", (e) => {
    keys.delete(e.code);
  });
}

/**
 * Resolves `img[data-ref]` reference images relative to `baseUrl` and wires the
 * `#compare-toggle` button to toggle the `show-compare` layout class on `doc.body`.
 */
export function initComparePanel(doc, baseUrl, initialOpen, onToggle) {
  for (const img of doc.querySelectorAll("img[data-ref]")) {
    img.src = new URL(img.dataset.ref, baseUrl).href;
  }
  let open = Boolean(initialOpen);
  const compareBtn = doc.getElementById("compare-toggle");
  const sync = () => {
    doc.body?.classList?.toggle("show-compare", open);
    compareBtn?.setAttribute("aria-pressed", String(open));
  };
  sync();
  compareBtn?.addEventListener("click", () => {
    open = !open;
    sync();
    onToggle?.(open);
  });
  return {
    isOpen: () => open,
    setOpen(next) {
      open = Boolean(next);
      sync();
    },
  };
}
