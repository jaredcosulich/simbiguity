import './oscilloscope.js';

export class SandboxBoardArea extends HTMLElement {
  connectedCallback() {
    this.style.flex = '3';
    this.style.display = 'block';
    this.innerHTML = `
      <canvas id="board-canvas" style="background:#111; display:block; max-width:100%; width:100%; aspect-ratio:4/3;"></canvas>
      <div id="error-text" style="color:red; font-weight:bold; min-height:1.5em; margin-top:10px;"></div>
      <sandbox-oscilloscope></sandbox-oscilloscope>
    `;
  }
}
customElements.define('sandbox-board-area', SandboxBoardArea);
