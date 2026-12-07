// The controls under the floor plan: the walk slider and the three
// buttons (start or stop the clock, open or close the door, drop a book).

import { walkMax } from "../layout.js";

export class WalkPanel {
  /**
   * @param {{ onWalk: (x: number) => void, onDoor: () => void, onClock: () => void, onDrop: () => void }} handlers
   */
  constructor({ onWalk, onDoor, onClock, onDrop }) {
    const $ = (id) => document.getElementById(id);
    this.walk = $("walk");
    this.door = $("door");
    this.clock = $("clock");
    this.drop = $("drop");
    this.walk.oninput = (e) => onWalk(Number(e.target.value));
    this.door.onclick = onDoor;
    this.clock.onclick = onClock;
    this.drop.onclick = onDrop;
  }

  /** Fits the slider to the house's length and labels the door button. */
  show(state) {
    this.walk.max = String(walkMax(state));
    this.walk.value = String(state.x);
    this.door.textContent = state.door === "open" ? "Close the door" : "Open the door";
  }

  /** Labels the clock button for whether the clock is ticking. */
  showTicking(ticking) {
    this.clock.textContent = ticking ? "Stop the clock" : "Start the clock";
  }
}
