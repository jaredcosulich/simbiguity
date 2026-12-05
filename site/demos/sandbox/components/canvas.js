export class SandboxCanvas extends HTMLElement {
  connectedCallback() {
    this.innerHTML = `<canvas id="board-canvas" style="background:#111; display:block; max-width:100%; width:100%; aspect-ratio:4/3;"></canvas>`;
  }
}
customElements.define('sandbox-canvas', SandboxCanvas);
