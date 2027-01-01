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
    cylinderTitle: "Cylinder wake (Kármán vortex street)",
    cylinderBlurb: "A uniform stream flows past a circular cylinder with ink ribbons injected upstream. "
      + "Below Re ≈ 47 two steady eddies sit behind the cylinder; above it, vortices peel off alternately "
      + "at a frequency set by Williamson's Strouhal number St = f·D/U.",
    cylinderCaption: "Drag the Re slider between 40 (steady twin eddies) and 150 (faster Kármán vortex shedding).",
  },
  fill: {
    title: "A tap filling a basin",
    blurb: "Water from the tap falls, splashes on the floor of the basin and spreads out. The surface rises and wobbles, then settles flat, "
      + "because still water can only be at rest when its surface is level. Once the basin is full, it overflows on both sides.",
    caption: "Drag to look around, scroll to zoom. The 3D water surface is extracted each frame by marching tetrahedra and uploaded via ReplaceMesh.",
    caption2d: "Seen from the side, through glass: a slice of water 96 cm wide and 1 cm deep. The tap pours 0.12 litres per second into that slice.",
    level: "Depth in the basin",
  },
  drain: {
    title: "A tank emptying through a hole",
    blurb: "Water pressure grows with depth, so the water at the hole is pushed out by the weight of everything above it. "
      + "Torricelli worked out in 1643 that it leaves at the speed a stone would reach falling from the surface: √(2gh). "
      + "As the level drops, the jet slows and curves down more steeply.",
    caption: "Drag to look around, scroll to zoom. The 3D jet and dropping surface are extracted by marching tetrahedra; jet speed measures the core leaving the opening.",
    caption2d: "The jet speed is measured on the fastest tenth of the water just outside the hole, the core of the jet.",
    level: "Height above the hole, h",
  },
  ripple: {
    title: "A pebble in still water",
    blurb: "The pebble pushes the water under it down. Gravity pulls the dent back up, it overshoots into a bump, and the up-and-down spreads outward as ripples. "
      + "In water this shallow, long waves travel at √(gh).",
    caption: "Drag to look around, scroll to zoom, or press Drop a pebble to send out new 3D surface ripples.",
    caption2d: "Click the water to drop another pebble.",
    level: "Surface at the middle",
  },
});
