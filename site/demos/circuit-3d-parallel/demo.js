import { boot } from "../../js/boot.js";
import { isSoftwareExecutor, pickExecutor } from "../../js/engines/bridge.js";
import { loadCircuitsView } from "../../js/engines/circuits-view.js";
import { FramePacer, startFrameLoop } from "../../js/frame-pacer.js";
import { bindCanvasInput } from "../circuit-3d/canvas-input.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { stateFromHash } from "../circuit-3d/state.js";

/**
 * Wires the single-rAF render loop for the parallel 3D circuit demo so every
 * animation frame advances and presents exactly once without awaiting GPU
 * fences or double-drawing during orbit/camera drags.
 */
export function wireParallelFrameLoop({
  canvas,
  view,
  draw,
  frozen,
  fixedTime,
  pacer = new FramePacer({ budgetMs: 1000 / 60 }),
  raf = requestAnimationFrame,
  now = () => performance.now(),
}) {
  const redrawIfFrozen = () => {
    if (frozen) draw();
  };
  const changed = () => {
    if (frozen) {
      view.seek(fixedTime);
      draw();
    }
  };

  bindCanvasInput(canvas, view, {
    onInput: changed,
    onOrbit: redrawIfFrozen,
    onCamera: redrawIfFrozen,
    onKeyToggle: () => {
      view.toggle();
      changed();
    },
  });

  if (frozen) {
    if (typeof ResizeObserver !== "undefined") {
      new ResizeObserver(draw).observe(canvas);
    }
    draw();
    return { pacer, stop() {} };
  }

  // Draw the initial frame synchronously so first paint is immediate, then
  // pace every subsequent advance + present cleanly to one rAF callback
  // without awaiting GPU completion.
  draw();
  const loop = startFrameLoop(
    (dtSeconds) => {
      const clampedDt = Math.min(0.25, Math.max(0, dtSeconds));
      if (clampedDt > 0) view.advance(clampedDt);
      draw();
      return true;
    },
    pacer,
    { raf, now },
  );
  return { pacer, stop: loop.stop };
}

async function main() {
  const canvas = document.createElement("canvas");
  canvas.tabIndex = 0;
  document.body.appendChild(canvas);
  Object.assign(canvas.style, { width: "100%", height: "80vh", display: "block" });

  const [{ Circuit3D, bridge: { exports: w } }, exec] = await Promise.all([
    loadCircuitsView(new URL("../../pkg/simbiguity_circuits_view_wasm.wasm", import.meta.url)),
    pickExecutor(canvas, { webglAttributes: { antialias: true, preserveDrawingBuffer: true } }),
  ]);

  // Layout buffer format for a parallel circuit
  // Words: node_count, num_parts, [parts...]
  const buf = new Uint32Array(200);
  let pos = 0;
  buf[pos++] = 5; // nodes: 0(minus), 1(batt+), 2(series-), 3(split), 4(top switch-)
  buf[pos++] = 9; // 5 parts, 4 wires
  
  const putF64 = (v) => {
    const arr = new Float64Array([v]);
    const u32 = new Uint32Array(arr.buffer);
    buf[pos++] = u32[0];
    buf[pos++] = u32[1];
  };

  // Battery: kind=1, nodes 1, 0, cell -2, 0, rot 0
  buf[pos++] = 1; buf[pos++] = 1; buf[pos++] = 0; buf[pos++] = -2 >>> 0; buf[pos++] = 0; buf[pos++] = 0; putF64(24.0);
  
  // Series Bulb: kind=3, nodes 1, 2, cell 0, 0, rot 0
  buf[pos++] = 3; buf[pos++] = 1; buf[pos++] = 2; buf[pos++] = 0; buf[pos++] = 0; buf[pos++] = 0; putF64(12.0); putF64(6.0);

  // Switch (top branch): kind=2, nodes 2, 4, cell 2, -2, rot 0
  buf[pos++] = 2; buf[pos++] = 2; buf[pos++] = 4; buf[pos++] = 2; buf[pos++] = -2 >>> 0; buf[pos++] = 0; buf[pos++] = 1; // closed=1
  
  // Bulb 1 (top branch): kind=3, nodes 4, 0, cell 4, -2, rot 0
  buf[pos++] = 3; buf[pos++] = 4; buf[pos++] = 0; buf[pos++] = 4; buf[pos++] = -2 >>> 0; buf[pos++] = 0; putF64(12.0); putF64(6.0);
  
  // Bulb 2 (bottom branch): kind=3, nodes 2, 0, cell 4, 2, rot 0
  buf[pos++] = 3; buf[pos++] = 2; buf[pos++] = 0; buf[pos++] = 4; buf[pos++] = 2; buf[pos++] = 0; putF64(12.0); putF64(6.0);

  // Wire 1: batt- to bottom branch and up to top branch
  buf[pos++] = 4; buf[pos++] = 0; buf[pos++] = 0; buf[pos++] = 4; // 4 points
  buf[pos++] = -2 >>> 0; buf[pos++] = 0; buf[pos++] = 4; buf[pos++] = 2; buf[pos++] = 4; buf[pos++] = 0; buf[pos++] = 4; buf[pos++] = -2 >>> 0;
  
  // Wire 2: batt+ to series bulb
  buf[pos++] = 4; buf[pos++] = 1; buf[pos++] = 1; buf[pos++] = 2; // 2 points
  buf[pos++] = -2 >>> 0; buf[pos++] = 0; buf[pos++] = 0; buf[pos++] = 0;

  // Wire 3: series bulb to switch and bottom bulb
  buf[pos++] = 4; buf[pos++] = 2; buf[pos++] = 2; buf[pos++] = 3; // 3 points
  buf[pos++] = 0; buf[pos++] = 0; buf[pos++] = 2; buf[pos++] = -2 >>> 0; buf[pos++] = 4; buf[pos++] = 2;

  // Wire 4: switch to top bulb
  buf[pos++] = 4; buf[pos++] = 4; buf[pos++] = 4; buf[pos++] = 2; // 2 points
  buf[pos++] = 2; buf[pos++] = -2 >>> 0; buf[pos++] = 4; buf[pos++] = -2 >>> 0;

  const ptr = w.circuits_view_mem_alloc(pos * 4);
  const mem = new Uint32Array(w.memory.buffer, ptr, pos);
  mem.set(buf.subarray(0, pos));
  
  const handle = w.circuits_view_new_from_layout(ptr, pos);
  w.circuits_view_mem_free(ptr, pos * 4);
  if (handle === 0) {
    const err = new TextDecoder().decode(new Uint8Array(w.memory.buffer, w.circuits_view_last_error_ptr(), w.circuits_view_last_error_len()));
    console.error("Layout error:", err);
    return;
  }
  
  const view = new Circuit3D({ handle });
  
  view.setCamera(25, 38, 15);
  for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);

  // `#t=<secs>` freezes the animation at exactly that moment, as on the
  // single-circuit demo, so a screenshot shows the same frame every time.
  const { fixedTime } = stateFromHash(location.hash);
  const frozen = fixedTime !== null;
  if (frozen) view.seek(fixedTime);

  const softwareRenderer = isSoftwareExecutor(exec);
  let drawInFlight = false;
  let hasPaintedInitial = false;

  function draw() {
    if (softwareRenderer && drawInFlight) return;
    // Resizing a canvas reallocates its drawing buffer, so only do it when
    // the size actually changed, not on every frame.
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    const cmds = view.frame(w, h);
    const usePaced = !frozen && hasPaintedInitial && softwareRenderer && typeof exec.executePaced === "function";
    hasPaintedInitial = true;
    if (usePaced) {
      drawInFlight = true;
      void exec.executePaced(cmds).finally(() => {
        drawInFlight = false;
      });
    } else {
      exec.execute(cmds);
    }
  }

  wireParallelFrameLoop({
    canvas,
    view,
    draw,
    frozen,
    fixedTime,
  });
  document.body.dataset.ready = "true";
}

if (typeof document !== "undefined") {
  boot(main);
}
