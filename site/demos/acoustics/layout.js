// Where things stand in the demo's house, worked out from the settings.
// The hall runs from x = 0 to its length; the library carries on beyond it.
// The door is halfway up the narrower room, the clock sits up and to the
// side in the hall, and the listener walks a line just below the door.

/** The two rooms' setting prefixes, in the bridge's order: hall 0, library 1. */
export const PREFIX = Object.freeze(["hall", "lib"]);

/** How the readout names each room. */
export const ROOM_NAMES = Object.freeze(["the stone hall", "the library"]);

/** The ticking clock's sound power level, dB. */
export const CLOCK_DB = 60;

/** How far the listener stays from the library's far wall, m. */
export const WALL_GAP = 0.3;

/** The door's distance from the plan's bottom edge: half the narrower room's width. */
export function doorY(state) {
  return Math.min(state.hallWidth, state.libWidth) / 2;
}

/** The furthest the listener can walk: the end of the library, less a small gap. */
export function walkMax(state) {
  return state.hallLength + state.libLength - WALL_GAP;
}

/** Where the clock stands: 1.5 m in from the hall's far wall, 1.5 m above the door line. */
export function clockPosition(state) {
  return [1.5, doorY(state) + 1.5];
}

/** Where the listener stands: at their walk position, 0.6 m below the door line. */
export function listenerPosition(state) {
  return [Math.min(state.x, walkMax(state)), doorY(state) - 0.6];
}

/** One room's settings in the shape the bridge's `setRoom` takes. */
export function roomSpec(state, prefix) {
  return {
    length: state[`${prefix}Length`],
    width: state[`${prefix}Width`],
    height: state[`${prefix}Height`],
    floor: state[`${prefix}Floor`],
    walls: state[`${prefix}Walls`],
    ceiling: state[`${prefix}Ceiling`],
  };
}
