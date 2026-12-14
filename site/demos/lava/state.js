// state.js — URL-hash state and scenario metadata for the 3D lava flows demo.

export const SCENE_INFO = Object.freeze({
  channel: {
    title: "Basalt channel & levées — hot core framed by frozen margins",
    blurb: "Hot tholeiitic basalt (1440 K, ~120 Pa·s) pours from an upper-flank vent down a volcanic gully. Thin lateral edges lose heat faster by εσT⁴ radiation and ground conduction, crystallising into dark, high-yield-stress levées that confine the bright yellow-orange molten channel.",
    caption: "Drag to orbit · Scroll to zoom · Bright black-body core runs between dark crusted basalt levées.",
    defaultLava: "basalt",
    defaultEffusion: 12,
    defaultTemp: 1440,
  },
  stall: {
    title: "Cooling & stalling front — radiation freezes the advancing lobe",
    blurb: "After an initial eruption pulse, the vent shuts off. Without fresh hot magma, the stretching lobe radiates heat into the night sky, thickens its dark basalt crust, shifts from incandescent orange to dull cherry red, and stalls once thickness drops to the critical Bingham yield depth hc = τy / (ρg sin α).",
    caption: "Vent closed: watch the cooling lobe turn dark red-to-black and halt as its yield stress overtakes gravity.",
    defaultLava: "basalt",
    defaultEffusion: 0,
    defaultTemp: 1365,
  },
  compare: {
    title: "Basalt vs andesite — runny ribbon beside a sticky dome-lobe",
    blurb: "Identical 14 m³/s vents open simultaneously on twin symmetric flank chutes. Runny basalt (left, 1440 K, ~120 Pa·s) streams far downslope in a thin glowing channel, while silica-rich andesite (right, 1273 K, ~10⁵ Pa·s, high yield stress) piles into a thick, slow, short-runout lobe.",
    caption: "Left chute: runny basalt · Right chute: sticky andesite at the exact same effusion rate (14 m³/s).",
    defaultLava: "basalt",
    defaultEffusion: 14,
    defaultTemp: 1440,
  },
});

const VALID_SCENES = new Set(Object.keys(SCENE_INFO));
const VALID_LAVA = new Set(["basalt", "andesite"]);

export function stateFromHash(hash) {
  const params = new URLSearchParams((hash || "").replace(/^#/, ""));
  const rawScene = params.get("scene") || "channel";
  const scene = VALID_SCENES.has(rawScene) ? rawScene : "channel";
  const info = SCENE_INFO[scene];

  const rawLava = params.get("lava");
  const lava = rawLava && VALID_LAVA.has(rawLava) ? rawLava : info.defaultLava;

  const rawEff = params.get("effusion");
  const effusion = rawEff !== null && Number.isFinite(Number(rawEff))
    ? Math.max(0, Math.min(40, Math.round(Number(rawEff))))
    : info.defaultEffusion;

  const rawTemp = params.get("temp");
  const temp = rawTemp !== null && Number.isFinite(Number(rawTemp))
    ? Math.max(1220, Math.min(1470, Math.round(Number(rawTemp) / 5) * 5))
    : info.defaultTemp;

  const still = params.get("still") === "1";
  return { scene, lava, effusion, temp, still };
}

export function hashFromState(state) {
  const p = new URLSearchParams();
  if (state.scene && state.scene !== "channel") p.set("scene", state.scene);
  const info = SCENE_INFO[state.scene] ?? SCENE_INFO.channel;
  if (state.lava && state.lava !== info.defaultLava) p.set("lava", state.lava);
  if (Math.abs(state.effusion - info.defaultEffusion) > 0.5) {
    p.set("effusion", String(Math.round(state.effusion)));
  }
  if (Math.abs(state.temp - info.defaultTemp) > 2) {
    p.set("temp", String(Math.round(state.temp)));
  }
  if (state.still) p.set("still", "1");
  const s = p.toString();
  return s ? `#${s}` : "";
}
