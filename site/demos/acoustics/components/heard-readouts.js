// The line of readouts under the floor plan: which room you are in, how
// loud the clock is, how much of it arrives directly, whether the door is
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
  }

  /** Writes what the bridge says the listener hears, and the door's state. */
  show(heard, door) {
    this.where.textContent = ROOM_NAMES[heard.room];
    this.level.textContent = decibels(heard.broadbandDb);
    this.direct.textContent = percent(heard.direct);
    this.door.textContent = door;
    this.muffle.textContent = muffleText(heard.cutoffHz);
  }
}
