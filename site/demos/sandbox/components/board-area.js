import './oscilloscope.js';
import './canvas.js';
import './issues.js';
import { loadCircuitsView } from "../../../js/engines/circuits-view.js";
import { WebGL2Executor } from "../../../js/webgl2-executor.js";
import { isSoftwareExecutor } from "../../../js/engines/bridge.js";
import { flushAndAwaitFence } from "../../../js/gl-pace.js";
import {
  computeTargetCanvasSize,
  createSandboxSession,
  loadInitialSandboxBoard,
  seedStarterCircuit,
} from "../board-controller.js";

export { seedStarterCircuit };

export class SandboxBoardArea extends HTMLElement {
  async connectedCallback() {
    if (document.body?.dataset) document.body.dataset.ready = "false";
    const loadingBadge = document.createElement("p");
    loadingBadge.textContent = "Loading…";
    loadingBadge.style.cssText = "position:fixed;bottom:8px;right:12px;margin:0;font-size:12px;opacity:0.7;pointer-events:none;";
    document.body?.appendChild(loadingBadge);

    this.style.flex = '3';
    this.style.display = 'block';
    this.style.minWidth = '0';
    this.innerHTML = `
      <sandbox-canvas></sandbox-canvas>
      <sandbox-issues></sandbox-issues>
      <sandbox-oscilloscope></sandbox-oscilloscope>
    `;

    const canvas = this.querySelector("#board-canvas");
    const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
    const [{ Circuit3D, bridge: { exports: w } }, exec] = await Promise.all([
      loadCircuitsView(new URL("../../../pkg/simbiguity_circuits_view_wasm.wasm", import.meta.url)),
      WebGL2Executor.create(gl),
    ]);

    const handle = w.circuits_view_sandbox_new();
    loadInitialSandboxBoard(w, handle, window.location.hash);

    const c3d = new Circuit3D({ handle });
    const app = this.closest?.("sandbox-app") || document;
    const palette = app.querySelector?.("sandbox-palette");
    const inspector = app.querySelector?.("sandbox-inspector");
    const toolbar = app.querySelector?.("sandbox-toolbar");

    const session = createSandboxSession({
      w,
      handle,
      c3d,
      exec,
      errorEl: this.querySelector("#error-text"),
      inspector,
      initialTool: {
        kind: palette?.selectedKind ?? 5,
        rotation: palette?.rotation ?? 90,
        mode: palette?.mode ?? "place",
      },
      onShareUrl: (code) => {
        window.location.hash = code;
        navigator.clipboard?.writeText?.(window.location.href).catch(() => {});
      },
    });
    session.syncBoard();
    c3d.seek(0.4);
    session.inspectFirstPart();

    app.addEventListener?.("sandbox-tool-change", (e) => {
      session.setTool(e.detail);
    });

    toolbar?.addEventListener?.("click", (e) => {
      const msg = session.handleToolbarAction(e.target?.id);
      const statusEl = toolbar.querySelector("#toolbar-status");
      if (statusEl && msg) statusEl.textContent = msg;
    });

    canvas.addEventListener("click", (e) => {
      const rect = canvas.getBoundingClientRect();
      session.handleBoardClick(e.clientX - rect.left, e.clientY - rect.top, rect.width, rect.height);
    });

    const soft = isSoftwareExecutor(exec);
    let readySent = false;
    let inFlight = false;
    async function render() {
      if (inFlight) return;
      inFlight = true;
      try {
        const { width, height } = computeTargetCanvasSize(canvas, soft, window.devicePixelRatio || 1);
        if (canvas.width !== width || canvas.height !== height) {
          canvas.width = width;
          canvas.height = height;
        }
        const words = c3d.frame(canvas.width, canvas.height);
        if (soft && typeof exec.executePaced === "function") {
          await exec.executePaced(words);
          await flushAndAwaitFence(gl);
        } else {
          exec.execute(words);
        }
        c3d.advance(0.016);
        if (!readySent) {
          readySent = true;
          loadingBadge.remove();
          if (document.body?.dataset) document.body.dataset.ready = "true";
        }
      } finally {
        inFlight = false;
        if (soft) {
          setTimeout(() => requestAnimationFrame(() => { void render(); }), 50);
        } else {
          requestAnimationFrame(() => { void render(); });
        }
      }
    }
    void render();
  }
}
customElements.define('sandbox-board-area', SandboxBoardArea);
