export class SandboxPalette extends HTMLElement {
  connectedCallback() {
    this.className = 'panel';
    this.style.border = '1px solid #ccc';
    this.style.padding = '15px';
    this.style.borderRadius = '4px';
    this.style.display = 'block';
    this.innerHTML = `
      <h2 style="margin-top:0;">Palette</h2>
      <div id="palette-buttons"></div>
    `;
  }
}
customElements.define('sandbox-palette', SandboxPalette);
