// The controls under the floor plan: the walk slider, row switch, and buttons
// (start or stop the clock, open or close all doors, drop a book).

import { walkMax, walkTargetFromCanvas } from "../layout.js";

export class WalkPanel {
  /**
   * @param {{ onWalk: (x: number, row?: number) => void, onRow?: () => void, onDoor: () => void, onClock: () => void, onDrop: () => void }} handlers
   */
  constructor({ onWalk, onRow, onDoor, onClock, onDrop }) {
    const $ = (id) => document.getElementById(id);
    this.walk = $("walk");
    this.row = $("row");
    this.door = $("door");
    this.clock = $("clock");
    this.drop = $("drop");
    this.plan = $("plan");
    this.walk.oninput = (e) => onWalk(Number(e.target.value));
    if (this.row && onRow) this.row.onclick = onRow;
    this.door.onclick = onDoor;
    this.clock.onclick = onClock;
    this.drop.onclick = onDrop;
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

  /** Fits the slider to the house's length and labels the door and row buttons. */
  show(state) {
    this.walk.max = String(walkMax(state));
    this.walk.value = String(state.x);
    this.door.textContent = state.door === "open" ? "Close the doors" : "Open the doors";
    if (this.row) {
      this.row.textContent = state.row === 1 ? "Walk front row (1–5)" : "Walk back row (6–10)";
    }
  }

  /** Labels the clock button for whether the clock is ticking. */
  showTicking(ticking) {
    this.clock.textContent = ticking ? "Stop the clock" : "Start the clock";
  }
}
