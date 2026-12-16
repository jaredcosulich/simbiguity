// Interactive controls bar for the Rivers demo: Pause/Play, Restart,
// Break dam, Drop weir, Rain slider, Manning roughness, Froude overlay, and Flow arrows.

export class Controls {
  /**
   * @param {{
   *   onRestart: () => void,
   *   onBreachDam: () => void,
   *   onToggleWeir: (dropped: boolean) => void,
   *   onRain: (mmHr: number) => void,
   *   onManning: (n: number) => void,
   *   onOverlay: (overlay: string) => void,
   *   onArrows: (show: boolean) => void,
   * }} handlers
   */
  constructor({
    onRestart,
    onBreachDam,
    onToggleWeir,
    onRain,
    onManning,
    onOverlay,
    onArrows,
  }) {
    this.paused = false;
    this.weirDropped = false;
    this.overlay = "depth";
    this.arrows = true;

    this.pauseBtn = document.getElementById("pause");
    this.pauseBtn?.addEventListener("click", () => this.togglePause());

    this.restartBtn = document.getElementById("restart");
    this.restartBtn?.addEventListener("click", () => onRestart());

    this.breachBtn = document.getElementById("breach-dam");
    this.breachBtn?.addEventListener("click", () => {
      this.setDamBroken(true);
      onBreachDam();
    });

    this.weirBtn = document.getElementById("drop-weir");
    this.weirBtn?.addEventListener("click", () => {
      this.setWeirDropped(!this.weirDropped);
      onToggleWeir(this.weirDropped);
    });

    this.rainInput = document.getElementById("rain");
    this.rainValue = document.getElementById("rain-val");
    this.rainInput?.addEventListener("input", () => {
      const v = Number(this.rainInput.value);
      this.setRain(v);
      onRain(v);
    });

    this.manningSelect = document.getElementById("manning");
    this.manningSelect?.addEventListener("change", () => {
      onManning(Number(this.manningSelect.value));
    });

    this.overlayBtn = document.getElementById("toggle-overlay");
    this.overlayBtn?.addEventListener("click", () => {
      this.setOverlay(this.overlay === "froude" ? "depth" : "froude");
      onOverlay(this.overlay);
    });

    this.arrowsBtn = document.getElementById("toggle-arrows");
    this.arrowsBtn?.addEventListener("click", () => {
      this.setArrows(!this.arrows);
      onArrows(this.arrows);
    });
  }

  togglePause() {
    this.paused = !this.paused;
    if (this.pauseBtn) this.pauseBtn.textContent = this.paused ? "Play" : "Pause";
  }

  setDamBroken(broken) {
    if (this.breachBtn) {
      this.breachBtn.disabled = Boolean(broken);
      this.breachBtn.textContent = broken ? "Dam breached" : "Break dam";
    }
  }

  setWeirDropped(dropped) {
    this.weirDropped = Boolean(dropped);
    if (this.weirBtn) {
      this.weirBtn.textContent = this.weirDropped ? "Remove weir" : "Drop weir";
    }
  }

  setRain(mmHr) {
    if (this.rainInput) this.rainInput.value = String(Math.round(mmHr));
    if (this.rainValue) this.rainValue.textContent = `${Math.round(mmHr)} mm/h`;
  }

  setManning(n) {
    if (this.manningSelect) this.manningSelect.value = String(n);
  }

  setOverlay(overlay) {
    this.overlay = overlay === "froude" ? "froude" : "depth";
    if (this.overlayBtn) {
      this.overlayBtn.textContent =
        this.overlay === "froude" ? "Show water depth" : "Froude overlay";
    }
  }

  setArrows(show) {
    this.arrows = Boolean(show);
    if (this.arrowsBtn) {
      this.arrowsBtn.textContent = this.arrows ? "Hide flow arrows" : "Show flow arrows";
    }
  }

  sync(state) {
    this.setDamBroken(state.damBreak);
    this.setWeirDropped(state.weirHeight > 0);
    this.setRain(state.rain);
    this.setManning(state.manningN);
    this.setOverlay(state.overlay);
    this.setArrows(state.arrows);
  }
}
