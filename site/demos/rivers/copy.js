// Copy and default parameters for the four shallow-water river presets.

export const SCENES = Object.freeze(["valley", "dam-break", "weir", "basin"]);

export const MANNING_PRESETS = Object.freeze([
  { id: "concrete", label: "Concrete (n = 0.013)", n: 0.013 },
  { id: "gravel", label: "Gravel bed (n = 0.030)", n: 0.03 },
  { id: "grass", label: "Floodplain grass (n = 0.045)", n: 0.045 },
  { id: "forest", label: "Forest (n = 0.100)", n: 0.1 },
]);

export const SCENE_COPY = Object.freeze({
  valley: {
    label: "Valley river",
    title: "Steady river through an eroded valley",
    blurb:
      "Water enters at the headwaters and winds through a rocky gorge before spreading into a broad pool. Continuity forces the flow to accelerate through the narrows and slow down in the deep pools.",
    caption:
      "Drag to orbit and scroll to zoom. Toggle Froude overlay to highlight rapid flow (Fr > 1, gold-red) in the narrows alongside whitewater foam and wet-darkened banks.",
    defaults: { manningN: 0.03, rain: 0, damBreak: false, weirHeight: 0 },
  },
  "dam-break": {
    label: "Dam break",
    title: "Dam break flooding a plain",
    blurb:
      "An earthen dam impounds a deep mountain reservoir above a dry alluvial plain. Click Break dam to lower the breach cells and release a Ritter-style flood wave across the terrain.",
    caption:
      "Hydrostatic reconstruction keeps the impounded reservoir still before the breach, then sends a foaming whitewater bore down the canyon with wet-darkened banks trailing behind.",
    defaults: { manningN: 0.03, rain: 0, damBreak: false, weirHeight: 0 },
  },
  weir: {
    label: "Weir & jump",
    title: "Hydraulic jump below a weir",
    blurb:
      "Supercritical water (Fr > 1) enters from the left and meets deep subcritical tailwater, forming a stationary hydraulic jump that obeys Belanger's conjugate depth ratio. Drop the weir to reshape the jump.",
    caption:
      "Conservative HLL fluxes capture the sharp jump transition without spurious oscillations. Switch to the Froude overlay to spot the Fr = 1 critical line.",
    defaults: { manningN: 0.013, rain: 0, damBreak: false, weirHeight: 0.45 },
  },
  basin: {
    label: "Rain basin",
    title: "Heavy rain filling a basin until it spills",
    blurb:
      "Uniform rainfall collects inside a closed topographic crater whose spill threshold is computed with Priority-Flood. Raise the rain slider to fill the lake until it overtops the east rim notch.",
    caption:
      "Closed walls conserve every drop of water to machine precision until the rising water surface clears the spillway notch.",
    defaults: { manningN: 0.03, rain: 140, damBreak: false, weirHeight: 0 },
  },
});

export function copyForScene(scene) {
  return SCENE_COPY[scene] ?? SCENE_COPY.valley;
}
