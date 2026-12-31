// Positions and room mapping for the converted ten-room whole-house plan
// (5 rooms × 2 rows, each 4 × 4 × 2.6 m, 11 doorway portals exported by
// simbiguity-house-wasm). Room 0 (front-west) is the stone hall and room 3
// (front row, x = 12..16 m) is the carpeted library.

/** Total east–west span of the whole-house plan (5 rooms × 4 m), metres. */
export const HOUSE_LENGTH = 20;

/** Total north–south span of the whole-house plan (2 rows × 4 m), metres. */
export const HOUSE_DEPTH = 8;

/** The two featured rooms' setting prefixes: hall (room 0), library (room 3). */
export const PREFIX = Object.freeze(["hall", "lib"]);

/** Room indices in the whole-house plan edited by the two room fieldsets. */
export const FEATURED_ROOMS = Object.freeze([0, 3]);

/** How the readout names each of the ten converted house rooms. */
export const ROOM_NAMES = Object.freeze([
  "the stone hall (room 1)",
  "the dining room (room 2)",
  "the parlour (room 3)",
  "the library (room 4)",
  "the studio (room 5)",
  "the bedroom (room 6)",
  "the hallway (room 7)",
  "the back study (room 8)",
  "the back dining room (room 9)",
  "the back parlour (room 10)",
]);

/** The ticking clock's sound power level, dB. */
export const CLOCK_DB = 60;

/** How far the listener stays from the house's outer walls, m. */
export const WALL_GAP = 0.3;

/** Plan z coordinate of the doorway row for `state.row` (0 front, 1 back). */
export function doorY(state) {
  return state.row === 1 ? -6 : -2;
}

/** The furthest the listener can walk: the east end of the house, less a small gap. */
export function walkMax() {
  return HOUSE_LENGTH - WALL_GAP;
}

/** Where the clock stands: inside the stone hall (room 0), off the doorway line. */
export function clockPosition() {
  return [1.5, -1.1];
}

/** Where the listener stands: at their walk position, slightly south of the doorway line. */
export function listenerPosition(state) {
  const x = Math.max(WALL_GAP, Math.min(state.x, walkMax(state)));
  return [x, doorY(state) - 0.5];
}

/** Maps a click on the plan canvas (`0..1` normalized `[u, v]`) to `{ x, row }`. */
export function walkTargetFromCanvas(u, v) {
  const x = Math.round(Math.max(WALL_GAP, Math.min(HOUSE_LENGTH - WALL_GAP, u * HOUSE_LENGTH)) * 10) / 10;
  const row = v >= 0.5 ? 1 : 0;
  return { x, row };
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

/**
 * Instantiates the whole-house scene, converts its rooms and doorways into
 * `audio`, frees the temporary house instance, configures the compared rooms,
 * and returns `{ rooms, portals }`.
 */
export function loadHousePlan(audio, House) {
  const house = new House();
  try {
    audio.loadLayout(house.acousticLayout());
  } finally {
    house.free();
  }
  audio.setCompareRooms(FEATURED_ROOMS[0], FEATURED_ROOMS[1]);
  return { rooms: audio.roomCount(), portals: audio.portalCount() };
}
