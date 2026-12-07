// copy.js — the words for each view of the fluids demo: its title, the
// paragraph explaining the physics, and the caption under the picture. Pure data.

export const COPY = Object.freeze({
  candle: {
    title: "A candle in still air",
    blurb: "The flame heats the air above it to about 200 °C. Hot air is lighter, so it rises, carrying soot with it. "
      + "At first the plume is smooth; as it speeds up and spreads, small wobbles grow into curls, the start of turbulence.",
    caption: "Drag to look around, scroll to zoom. The box is 48 cm wide and 80 cm tall, open at the top.",
  },
  draught: {
    title: "The same candle in a draught",
    blurb: "Air blows in from an open window on the left at 25 cm/s and leaves on the right. "
      + "The rising plume is now also carried sideways, so it leans downwind and breaks up sooner.",
    caption: "Drag to look around, scroll to zoom. Air enters through the left side of the box and leaves through the right.",
  },
  kettle: {
    title: "Steam from a kettle",
    blurb: "Water vapour leaves the spout at 100 °C. It is both hot and lighter than air, so it shoots out, bends upward and billows, "
      + "and then fades as it cools and condenses into droplets too small to see.",
    caption: "Drag to look around, scroll to zoom.",
  },
  tank: {
    title: "Stir the tank",
    blurb: "A tray of water seen from above, with three drops of ink. Drag across it to push the water. "
      + "The water can't pile up, so every push spreads into swirls and back-flows around it.",
    caption: "Drag to stir; each stroke adds a little ink. The tray is 60 cm × 40 cm.",
  },
  fill: {
    title: "A tap filling a basin",
    blurb: "Water from the tap falls, splashes on the floor of the basin and spreads out. The surface rises and wobbles, then settles flat, "
      + "because still water can only be at rest when its surface is level. Once the basin is full, it overflows on both sides.",
    caption: "Seen from the side, through glass: a slice of water 96 cm wide and 1 cm deep. The tap pours 0.12 litres per second into that slice.",
    level: "Depth in the basin",
  },
  drain: {
    title: "A tank emptying through a hole",
    blurb: "Water pressure grows with depth, so the water at the hole is pushed out by the weight of everything above it. "
      + "Torricelli worked out in 1643 that it leaves at the speed a stone would reach falling from the surface: √(2gh). "
      + "As the level drops, the jet slows and curves down more steeply.",
    caption: "The jet speed is measured on the fastest tenth of the water just outside the hole, the core of the jet.",
    level: "Height above the hole, h",
  },
  ripple: {
    title: "A pebble in still water",
    blurb: "The pebble pushes the water under it down. Gravity pulls the dent back up, it overshoots into a bump, and the up-and-down spreads outward as ripples. "
      + "In water this shallow, long waves travel at √(gh), about 1.5 m/s for this 22 cm pond.",
    caption: "Click the water to drop another pebble.",
    level: "Surface at the middle",
  },
});
