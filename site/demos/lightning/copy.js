export const SCENE_COPY = Object.freeze({
  storm: {
    title: "Night storm over a village",
    blurb:
      "A 3D stepped leader descends from cumulonimbus thunderclouds through a rain-drenched village's Laplace electric field. High-HDR plasma bloom and transient return-stroke lights flash the cloud undersides and rain-wet rooftops while preferentially striking the 40.5 m church spire.",
    caption:
      "Drag to orbit and scroll to zoom the 3D storm valley. Press New strike (or double-click) for another bolt, or Run 20 strikes to verify spire capture. Thunder delay equals distance / 343 m/s.",
    defaults: {
      eta: 2.0,
      seed: 42,
      rodHeight: 18,
      sphereRadius: 45,
      showSphere: false,
      listenerDist: 1029,
      showField: false,
      batch: 0,
    },
  },
  rod: {
    title: "Lightning rod protecting a house (rolling sphere)",
    blurb:
      "Under IEC 62305 / NFPA 780, an imaginary 45 m sphere rolls across the ground and grounded air terminals. Everything beneath the sphere's underside lies inside the protected zone; lower the rod and the roof peak becomes exposed.",
    caption:
      "Adjust Rod height and Sphere R to see the exact rolling-sphere envelope protect or expose the house roof while live DBM strikes test interception.",
    defaults: {
      eta: 2.0,
      seed: 19,
      rodHeight: 26,
      sphereRadius: 45,
      showSphere: true,
      listenerDist: 686,
      showField: false,
      batch: 0,
    },
  },
  eta: {
    title: "Branching exponent η: compact to stringy",
    blurb:
      "Growth probability P ∝ |E|^η governs the entire spectrum of breakdown patterns. At η = 0 all perimeter cells break down equally (compact Eden cluster, D ≈ 1.95); at η = 1 electrostatic screening produces a DLA fractal (D ≈ 1.75); at η ≥ 2 only the sharpest tip survives.",
    caption:
      "Sweep η continuously and watch the live box-counting fractal dimension D drop from ~1.95 (compact) through ~1.75 (fractal) to ~1.15 (single bolt).",
    defaults: {
      eta: 0.6,
      seed: 11,
      rodHeight: 18,
      sphereRadius: 45,
      showSphere: false,
      listenerDist: 1029,
      showField: true,
      batch: 0,
    },
  },
  lichtenberg: {
    title: "Lichtenberg figure across a wooden plank",
    blurb:
      "The same Laplace + |E|^η physics operating radially from a central high-voltage electrode burns fern-like Lichtenberg figures into damp wood. Segments carry downstream current weight for glow and charred channel width.",
    caption:
      "Radial 2D dielectric breakdown on a 58 cm wooden board (central electrode φ = 0, outer copper ring φ = 1). Sweep η or re-seed to grow new wood-burn patterns.",
    defaults: {
      eta: 1.2,
      seed: 7,
      rodHeight: 18,
      sphereRadius: 45,
      showSphere: false,
      listenerDist: 343,
      showField: false,
      batch: 0,
    },
  },
});

export function copyForScene(scene) {
  return SCENE_COPY[scene] || SCENE_COPY.storm;
}
