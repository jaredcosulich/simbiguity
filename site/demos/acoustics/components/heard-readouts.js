// The line of readouts under the floor plan: which room you are in, how
// loud the clock is, how much of it arrives directly, whether the doors are
// open, and how muffled it sounds.

import { decibels, muffleText, percent } from "../format.js";
import { ROOM_NAMES } from "../layout.js";

export class HeardReadouts {
  constructor() {
    const $ = (id) => document.getElementById(id);
    this.where = $("where");
    this.level = $("level");
    this.direct = $("direct");
    this.door = $("door-state");
    this.muffle = $("muffle");
    this.planSummary = $("plan-summary");
  }

  /** Writes what the bridge says the listener hears, and the doors' state. */
  show(heard, door, counts = null) {
    this.where.textContent = ROOM_NAMES[heard.room] ?? `room ${heard.room + 1}`;
    this.level.textContent = decibels(heard.broadbandDb);
    this.direct.textContent = percent(heard.direct);
    this.door.textContent = door;
    this.muffle.textContent = muffleText(heard.cutoffHz);
    if (this.planSummary && counts) {
      this.planSummary.textContent = `${counts.rooms} rooms · ${counts.portals} doorways`;
    }
  }
}
