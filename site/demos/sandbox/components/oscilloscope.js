export class SandboxOscilloscope extends HTMLElement {
  connectedCallback() {
    this.className = 'panel';
    this.style.border = '1px solid #ccc';
    this.style.padding = '15px';
    this.style.borderRadius = '4px';
    this.style.display = 'block';
    this.style.marginTop = '10px';
    this.innerHTML = `
      <h2 style="margin-top:0;">Oscilloscope</h2>
      <canvas id="scope-canvas" style="background:#111; display:block; max-width:100%; width:100%; height:200px;"></canvas>
    `;
  }
}
customElements.define('sandbox-oscilloscope', SandboxOscilloscope);
