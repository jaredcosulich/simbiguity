import { SANDBOX_PARTS, partMeta } from "../parts.js";

export { SANDBOX_PARTS, partMeta };

export class SandboxPalette extends HTMLElement {
  connectedCallback() {
    this.className = 'panel';
    this.style.border = '1px solid #ccc';
    this.style.padding = '15px';
    this.style.borderRadius = '4px';
    this.style.display = 'block';
    this.selectedKind = 5; // Resistor default placement tool
    this.rotation = 90;
    this.mode = 'place';

    const buttonsHtml = SANDBOX_PARTS.map((p) =>
      `<button type="button" data-kind="${p.kind}" aria-pressed="${p.kind === this.selectedKind}">${p.name}</button>`
    ).join('');

    this.innerHTML = `
      <h2 style="margin-top:0; font-size:1rem;">Palette</h2>
      <div id="palette-buttons" class="palette-grid">${buttonsHtml}</div>
      <div class="palette-actions">
        <button type="button" id="btn-rotate">Rotate (90°)</button>
        <button type="button" id="btn-remove" aria-pressed="false">Remove</button>
      </div>
    `;

    if (typeof this.addEventListener !== 'function') return;

    const emit = () => {
      if (typeof CustomEvent === 'function' && typeof this.dispatchEvent === 'function') {
        this.dispatchEvent(new CustomEvent('sandbox-tool-change', {
          bubbles: true,
          detail: { kind: this.selectedKind, rotation: this.rotation, mode: this.mode },
        }));
      }
    };

    const syncButtons = () => {
      if (typeof this.querySelectorAll !== 'function') return;
      for (const btn of this.querySelectorAll('[data-kind]')) {
        const active = this.mode === 'place' && Number(btn.dataset.kind) === this.selectedKind;
        btn.setAttribute('aria-pressed', String(active));
      }
      const rmBtn = this.querySelector('#btn-remove');
      if (rmBtn) rmBtn.setAttribute('aria-pressed', String(this.mode === 'remove'));
      const rotBtn = this.querySelector('#btn-rotate');
      if (rotBtn) rotBtn.textContent = `Rotate (${this.rotation}°)`;
    };

    this.addEventListener('click', (e) => {
      const btn = e.target?.closest?.('button');
      if (!btn) return;
      if (btn.dataset?.kind) {
        this.selectedKind = Number(btn.dataset.kind);
        this.mode = 'place';
        syncButtons();
        emit();
      } else if (btn.id === 'btn-rotate') {
        this.rotation = (this.rotation + 90) % 360;
        syncButtons();
        emit();
      } else if (btn.id === 'btn-remove') {
        this.mode = this.mode === 'remove' ? 'place' : 'remove';
        syncButtons();
        emit();
      }
    });
  }
}
customElements.define('sandbox-palette', SandboxPalette);
