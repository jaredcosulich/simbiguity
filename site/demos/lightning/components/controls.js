// Interactive controls bar for the Lightning demo:
// New strike, Run 20 strikes, φ field toggle, rolling-sphere toggle, and parameter sliders.

export class Controls {
  /**
   * @param {{
   *   onStrike: () => void,
   *   onBatch: (count: number) => void,
   *   onShowField: (show: boolean) => void,
   *   onShowSphere: (show: boolean) => void,
   *   onEta: (eta: number) => void,
   *   onRodHeight: (rodHeight: number) => void,
   *   onSphereRadius: (sphereRadius: number) => void,
   *   onListenerDist: (listenerDist: number) => void,
   * }} handlers
   */
  constructor({
    onStrike,
    onBatch,
    onShowField,
    onShowSphere,
    onEta,
    onRodHeight,
    onSphereRadius,
    onListenerDist,
  }) {
    this.showField = false;
    this.showSphere = false;

    this.strikeBtn = document.getElementById("strike-btn");
    this.strikeBtn?.addEventListener("click", () => onStrike());

    this.batchBtn = document.getElementById("batch-btn");
    this.batchBtn?.addEventListener("click", () => onBatch(20));

    this.fieldBtn = document.getElementById("toggle-field");
    this.fieldBtn?.addEventListener("click", () => {
      this.setShowField(!this.showField);
      onShowField(this.showField);
    });

    this.sphereBtn = document.getElementById("toggle-sphere");
    this.sphereBtn?.addEventListener("click", () => {
      this.setShowSphere(!this.showSphere);
      onShowSphere(this.showSphere);
    });

    this.etaInput = document.getElementById("eta");
    this.etaVal = document.getElementById("eta-val");
    this.etaInput?.addEventListener("input", () => {
      const v = Number(this.etaInput.value);
      this.setEta(v);
      onEta(v);
    });

    this.rodInput = document.getElementById("rod-height");
    this.rodVal = document.getElementById("rod-height-val");
    this.rodInput?.addEventListener("input", () => {
      const v = Number(this.rodInput.value);
      this.setRodHeight(v);
      onRodHeight(v);
    });

    this.sphereInput = document.getElementById("sphere-radius");
    this.sphereVal = document.getElementById("sphere-radius-val");
    this.sphereInput?.addEventListener("input", () => {
      const v = Number(this.sphereInput.value);
      this.setSphereRadius(v);
      onSphereRadius(v);
    });

    this.distInput = document.getElementById("listener-dist");
    this.distVal = document.getElementById("listener-dist-val");
    this.distInput?.addEventListener("input", () => {
      const v = Number(this.distInput.value);
      this.setListenerDist(v);
      onListenerDist(v);
    });
  }

  setShowField(show) {
    this.showField = Boolean(show);
    if (this.fieldBtn) {
      this.fieldBtn.textContent = this.showField ? "Hide φ field" : "Show φ field";
    }
  }

  setShowSphere(show) {
    this.showSphere = Boolean(show);
    if (this.sphereBtn) {
      this.sphereBtn.textContent = this.showSphere ? "Hide rolling sphere" : "Show rolling sphere";
    }
  }

  setEta(eta) {
    if (this.etaInput) this.etaInput.value = String(eta);
    if (this.etaVal) this.etaVal.textContent = Number(eta).toFixed(1);
  }

  setRodHeight(rodHeight) {
    if (this.rodInput) this.rodInput.value = String(rodHeight);
    if (this.rodVal) this.rodVal.textContent = `${Math.round(rodHeight)} m`;
  }

  setSphereRadius(sphereRadius) {
    if (this.sphereInput) this.sphereInput.value = String(sphereRadius);
    if (this.sphereVal) this.sphereVal.textContent = `${Math.round(sphereRadius)} m`;
  }

  setListenerDist(listenerDist) {
    if (this.distInput) this.distInput.value = String(listenerDist);
    if (this.distVal) this.distVal.textContent = `${Math.round(listenerDist)} m`;
  }

  sync(state) {
    this.setEta(state.eta);
    this.setRodHeight(state.rodHeight);
    this.setSphereRadius(state.sphereRadius);
    this.setListenerDist(state.listenerDist);
    this.setShowField(state.showField);
    this.setShowSphere(state.showSphere);
  }
}
