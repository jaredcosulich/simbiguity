// The controls under the floor plan: the walk slider, sound-source selector,
// row switch, and buttons (trigger/toggle the source, open or close all doors,
// drop a rigid-body book).

import { walkMax, walkTargetFromCanvas } from "../layout.js";
import { SOURCE_PRESETS, normalizeSource } from "../source-presets.js";

export class WalkPanel {
  /**
   * @param {{ onWalk: (x: number, row?: number) => void, onRow?: () => void, onDoor: () => void, onClock: () => void, onDrop: () => void, onSource?: (source: string) => void }} handlers
   */
  constructor({ onWalk, onRow, onDoor, onClock, onDrop, onSource }) {
    const $ = (id) => document.getElementById(id);
    this.walk = $("walk");
    this.row = $("row");
    this.door = $("door");
    this.clock = $("clock");
    this.drop = $("drop");
    this.source = $("source");
    this.plan = $("plan");
    this.activeSource = "clock";
    this.walk.oninput = (e) => onWalk(Number(e.target.value));
    if (this.row && onRow) this.row.onclick = onRow;
    this.door.onclick = onDoor;
    this.clock.onclick = onClock;
    this.drop.onclick = onDrop;
    if (this.source && onSource) {
      this.source.onchange = (e) => onSource(normalizeSource(e.target.value));
    }
    if (this.plan && typeof this.plan.getBoundingClientRect === "function") {
      this.plan.onclick = (e) => {
        const rect = this.plan.getBoundingClientRect();
        if (!rect.width || !rect.height) return;
        const u = (e.clientX - rect.left) / rect.width;
        const v = (e.clientY - rect.top) / rect.height;
        const target = walkTargetFromCanvas(u, v);
        onWalk(target.x, target.row);
      };
    }
  }

  /** Fits the slider to the house's length and labels the door, source, and row controls. */
  show(state, ticking = false) {
    this.walk.max = String(walkMax(state));
    this.walk.value = String(state.x);
    this.door.textContent = state.door === "open" ? "Close the doors" : "Open the doors";
    if (this.row) {
      this.row.textContent = state.row === 1 ? "Walk front row (1–5)" : "Walk back row (6–10)";
    }
    this.activeSource = normalizeSource(state.source);
    if (this.source) {
      this.source.value = this.activeSource;
    }
    this.showTicking(ticking);
  }

  /** Labels the primary source button for the active source and whether the clock is ticking. */
  showTicking(ticking) {
    const preset = SOURCE_PRESETS[this.activeSource] ?? SOURCE_PRESETS.clock;
    if (preset.id === "clock") {
      this.clock.textContent = ticking ? preset.activeLabel : preset.actionLabel;
    } else {
      this.clock.textContent = preset.actionLabel;
    }
  }
}
