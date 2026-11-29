export class SandboxInspector extends HTMLElement {
  connectedCallback() {
    this.className = 'panel';
    this.style.border = '1px solid #ccc';
    this.style.padding = '15px';
    this.style.borderRadius = '4px';
    this.style.display = 'block';
    this.innerHTML = `
      <h2 style="margin-top:0;">Inspector</h2>
      <div id="inspector-content">Select a part to edit its value.</div>
    `;
  }
}
customElements.define('sandbox-inspector', SandboxInspector);
