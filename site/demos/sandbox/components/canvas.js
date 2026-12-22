export class SandboxCanvas extends HTMLElement {
  connectedCallback() {
    this.innerHTML = `<canvas id="board-canvas" width="960" height="720" style="background:#111; display:block; max-width:100%; width:100%; aspect-ratio:4/3; border-radius:0.75rem;"></canvas>`;
  }
}
customElements.define('sandbox-canvas', SandboxCanvas);
