// Copy, legends, and defaults for the four stigmergy scenes.

const SCENE_COPY = {
  "double-bridge": {
    title: "Deneubourg's Double Bridge (Goss et al. 1989)",
    blurb:
      "Ants leave the nest on the left to reach food on the right across two asymmetric bridges. Early traffic splits 50/50, but ants on the upper short bridge return first and reinforce it with food pheromone until it dominates.",
    caption:
      "Adjust the branch length ratio or evaporation rate ρ. Both home (cyan) and food (amber) pheromones diffuse and evaporate on the shared TrailField.",
    legend: [
      { color: "#38bdf8", label: "Home trail (outbound)" },
      { color: "#f59e0b", label: "Food trail (returning)" },
      { color: "#fde047", label: "Ant carrying food" },
      { color: "#cbd5e1", label: "Foraging ant" },
    ],
    defaults: { ratio: 2.0, evap: 0.015, seed: 42 },
  },
  foraging: {
    title: "Colony Foraging, Obstacles & Moving Food",
    blurb:
      "Paint or erase walls directly on the arena, or relocate the food source. Evaporation clears abandoned paths so the colony discovers a fresh route around new barriers.",
    caption:
      "Drag on the canvas to draw obstacles (or switch tools to erase or place food). Click Move food to jump the patch across the arena.",
    legend: [
      { color: "#38bdf8", label: "Home trail" },
      { color: "#f59e0b", label: "Food trail" },
      { color: "#22c55e", label: "Food source" },
      { color: "#334155", label: "Obstacle wall" },
    ],
    defaults: { ratio: 2.0, evap: 0.012, seed: 42 },
  },
  "slime-mould": {
    title: "Physarum Slime-Mould Network (Jones 2010)",
    blurb:
      "2,400 motorised plasmodium agents sense chemoattractant ahead-left, ahead, and ahead-right over the same TrailField, self-organising into a transport web connecting scattered oat flakes.",
    caption:
      "Click anywhere on the petri dish to drop another oat flake. Tune evaporation ρ and sensor offset SO to shift between fine filaments and thick veins.",
    legend: [
      { color: "#facc15", label: "Protoplasmic vein (TrailField)" },
      { color: "#fef3c7", label: "Oat flake emitter" },
    ],
    defaults: { evap: 0.055, sensor: 6.0, seed: 101 },
  },
  maze: {
    title: "Maze Solved by Adaptive Tubes (Tero et al. 2007)",
    blurb:
      "Poiseuille flow through a graph of adaptive tubes (solved by sparse LU each step) strengthens high-flux channels and prunes dead ends and detours until only the exact shortest path survives.",
    caption:
      "Click any corridor node to move the sink and watch the tubes re-solve. At μ = 1.0 the converged network equals Dijkstra's exact shortest path.",
    legend: [
      { color: "#facc15", label: "High-conductivity tube" },
      { color: "#475569", label: "Pruned detour / dead end" },
      { color: "#38bdf8", label: "Source (entrance)" },
      { color: "#22c55e", label: "Sink (food exit)" },
    ],
    defaults: { mu: 1.0, seed: 42 },
  },
};

export function copyForScene(scene) {
  return SCENE_COPY[scene] || SCENE_COPY["double-bridge"];
}
