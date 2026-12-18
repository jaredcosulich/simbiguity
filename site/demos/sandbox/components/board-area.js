import './oscilloscope.js';
import './canvas.js';
import './issues.js';
import { loadCircuitsView, Pick } from "../../../js/engines/circuits-view.js";
import { WebGL2Executor } from "../../../js/webgl2-executor.js";

export class SandboxBoardArea extends HTMLElement {
  async connectedCallback() {
    this.style.flex = '3';
    this.style.display = 'block';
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

    let handle = w.circuits_view_sandbox_new();

    if (window.location.hash.length > 1) {
      const code = window.location.hash.slice(1);
      const bytes = new TextEncoder().encode(code + "\0");
      const ptr = w.circuits_view_mem_alloc(bytes.length);
      new Uint8Array(w.memory.buffer, ptr, bytes.length).set(bytes);
      w.circuits_view_sandbox_load_share(handle, ptr);
      w.circuits_view_mem_free(ptr, bytes.length);
    }

    const c3d = new Circuit3D(handle);
    for (const m of c3d.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);

    let kind = 4; // wire
    let rot = 0;

    const xPtr = w.circuits_view_mem_alloc(4);
    const zPtr = w.circuits_view_mem_alloc(4);

    canvas.addEventListener('click', (e) => {
      const rect = canvas.getBoundingClientRect();
      const x = e.clientX - rect.left;
      const y = e.clientY - rect.top;

      const hit = c3d.pick(x, y, rect.width, rect.height, Pick.Component);
      if (hit) {
          // ...
      } else {
          w.circuits_view_sandbox_pick_cell(handle, x, y, rect.width, rect.height, xPtr, zPtr);
          const mem = new Int32Array(w.memory.buffer);
          const bx = mem[xPtr / 4];
          const bz = mem[zPtr / 4];
          w.circuits_view_sandbox_place(handle, kind, bx, bz, rot);
          for (const m of c3d.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
      }
    });

    function render() {
      exec.execute(c3d.frame(canvas.width, canvas.height));
      c3d.advance(0.016);
      requestAnimationFrame(render);
    }
    requestAnimationFrame(render);
  }
}
customElements.define('sandbox-board-area', SandboxBoardArea);
