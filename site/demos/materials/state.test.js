import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DEFAULT_GLASS,
  DEFAULT_MAX_SPP,
  DEFAULT_METAL_FILM,
  DISTANCES,
  LIGHT_CHOICES,
  LIGHT_WAVELENGTH_NM,
  METAL_CHOICES,
  PHOTO_SCENES,
  SF11_OPTICAL,
  glassStateFromHash,
  hashFromState,
  hashWithPhoto,
  lightStateFromHash,
  luxAt,
  metalFilmStateFromHash,
  metalIndex,
  orbitPoseFromHash,
  parseDemoHash,
  photoStateFromHash,
  scenePresetId,
  stateFromHash,
} from "./state.js";

describe("stateFromHash", () => {
  // An empty hash is the default view: one bulb, 1 m above the spheres, no ninth-light test.
  it("defaults to one bulb at one metre", () => {
    assert.deepEqual(stateFromHash(""), { distance: 1, lights: 1, ninth: false });
  });

  // Every option the page offers can be read back from a shared link.
  it("reads distance, lights and the ninth flag", () => {
    assert.deepEqual(stateFromHash("#d=2&lights=8&ninth"), { distance: 2, lights: 8, ninth: true });
  });

  // Nonsense or out-of-range values fall back to defaults instead of breaking the scene: no zero distance, no ninth light via the hash.
  it("falls back on bad values", () => {
    assert.deepEqual(stateFromHash("#d=0&lights=9"), { distance: 1, lights: 1, ninth: false });
    assert.deepEqual(stateFromHash("#d=abc&lights=-3"), { distance: 1, lights: 1, ninth: false });
    assert.equal(stateFromHash("#d=50").distance, 1);
  });
});

describe("hashFromState", () => {
  // Defaults are left out, so the plain page URL has no hash at all.
  it("omits defaults", () => {
    assert.equal(hashFromState({ distance: 1, lights: 1, ninth: false }), "");
  });

  // Writing a state and reading it back gives the same state, so links round-trip.
  it("round-trips through stateFromHash", () => {
    for (const s of [{ distance: 2, lights: 1, ninth: false }, { distance: 1, lights: 8, ninth: true }]) {
      assert.deepEqual(stateFromHash(hashFromState(s)), s);
    }
  });
});

describe("luxAt", () => {
  // An 800 lm bulb shines 800 / 4π ≈ 63.66 cd; 1 m away that is 63.66 lx.
  it("matches the hand calculation at one metre", () => {
    assert.ok(Math.abs(luxAt(800, 1) - 63.662) < 1e-3);
  });

  // Twice as far gets a quarter of the light: the inverse-square law.
  it("quarters at twice the distance", () => {
    assert.ok(Math.abs(luxAt(800, 2) / luxAt(800, 1) - 0.25) < 1e-12);
  });
});

describe("DISTANCES", () => {
  // The page offers exactly the two distances the plan's scenarios compare.
  it("offers one and two metres", () => {
    assert.deepEqual([...DISTANCES], [1, 2]);
  });
});

describe("photoStateFromHash", () => {
  // An empty hash disables photo mode with a 50% split, no spp cap and the materials preset.
  it("defaults to live materials view", () => {
    assert.deepEqual(photoStateFromHash(""), {
      photo: false,
      split: 0.5,
      spp: null,
      scene: "materials",
    });
    assert.deepEqual([...PHOTO_SCENES], [
      "materials",
      "mis",
      "sky",
      "glass",
      "bottle",
      "frosted",
      "prism",
      "underwater",
      "clearcoat",
      "sheen",
      "aniso",
      "multiscatter",
      "metals",
      "temper",
      "thinfilm",
      "tarnish",
      "marble",
      "candle",
      "backlit",
      "milk",
      "skybrass",
      "arealights",
      "wetstreet",
      "streetbefore",
      "streetduring",
      "streetafter",
      "nightpuddle",
      "firstsnow",
      "rainwindow",
      "spectroscope",
    ]);
    assert.equal(DEFAULT_MAX_SPP, 32);
  });

  // Explicit photo, split, spp and scene hash flags parse accurately.
  it("reads photo split spp and scene preset", () => {
    assert.deepEqual(photoStateFromHash("#scene=mis&photo&split=0.25&spp=8"), {
      photo: true,
      split: 0.25,
      spp: 8,
      scene: "mis",
    });
  });

  // Out-of-range split, invalid spp and unknown scene names clamp or fall back safely.
  it("clamps split and falls back on bad photo parameters", () => {
    assert.deepEqual(photoStateFromHash("#photo&split=2&spp=0&scene=mars"), {
      photo: true,
      split: 1,
      spp: null,
      scene: "materials",
    });
    assert.equal(photoStateFromHash("#split=-1").split, 0);
    assert.equal(photoStateFromHash("#split=abc&spp=999").split, 0.5);
    assert.equal(photoStateFromHash("#spp=999").spp, null);
  });
});

describe("glassStateFromHash", () => {
  // Empty hash defaults to pure water IOR, smooth surface and subtle tint.
  it("defaults to pure water parameters", () => {
    assert.deepEqual(glassStateFromHash(""), { ...DEFAULT_GLASS });
  });

  // Explicit ior, rough and tint hash fields parse cleanly and clamp to slider limits.
  it("parses and clamps glass parameters", () => {
    assert.deepEqual(glassStateFromHash("#ior=1.52&rough=0.45&tint=0.8"), {
      ior: 1.52,
      roughness: 0.45,
      tint: 0.8,
    });
    assert.deepEqual(glassStateFromHash("#ior=5&rough=-1&tint=2"), {
      ior: 2.42,
      roughness: 0,
      tint: 1,
    });
    assert.deepEqual(glassStateFromHash("#ior=abc&rough=nan&tint=xyz"), { ...DEFAULT_GLASS });
  });
});

describe("hashWithPhoto", () => {
  // Default lighting and live materials mode produce an empty hash.
  it("omits default lighting and photo values", () => {
    assert.equal(hashWithPhoto({ distance: 1, lights: 1, ninth: false }, { photo: false, split: 0.5, spp: null, scene: "materials" }), "");
  });

  // Photo mode, non-default split, spp cap and scene preset round-trip cleanly.
  it("round-trips combined lighting and photo state", () => {
    const base = { distance: 2, lights: 1, ninth: false };
    const photo = { photo: true, split: 0.25, spp: 16, scene: "sky" };
    const h = hashWithPhoto(base, photo);
    assert.equal(h, "#d=2&scene=sky&photo&split=0.25&spp=16");
    assert.deepEqual(stateFromHash(h), base);
    assert.deepEqual(photoStateFromHash(h), photo);
  });

  // Glass sliders serialize only when scene is glass and non-default, round-tripping cleanly.
  it("round-trips interactive glass slider state", () => {
    const base = { distance: 1, lights: 1, ninth: false };
    const photo = { photo: false, split: 0.5, spp: null, scene: "glass" };
    const glass = { ior: 1.52, roughness: 0.45, tint: 0.8 };
    const h = hashWithPhoto(base, photo, glass);
    assert.equal(h, "#scene=glass&ior=1.52&rough=0.45&tint=0.8");
    assert.deepEqual(glassStateFromHash(h), glass);
    assert.equal(hashWithPhoto(base, { ...photo, scene: "bottle" }, glass), "#scene=bottle");
  });
});

describe("scenePresetId", () => {
  // Preset names map to the bridge integer ids 0 through 19 and unknown names default to 0.
  it("maps all materials glass layered metal and subsurface presets to integer ids", () => {
    assert.equal(scenePresetId("materials"), 0);
    assert.equal(scenePresetId("mis"), 1);
    assert.equal(scenePresetId("sky"), 2);
    assert.equal(scenePresetId("glass"), 3);
    assert.equal(scenePresetId("bottle"), 4);
    assert.equal(scenePresetId("frosted"), 5);
    assert.equal(scenePresetId("prism"), 6);
    assert.equal(scenePresetId("underwater"), 7);
    assert.equal(scenePresetId("clearcoat"), 8);
    assert.equal(scenePresetId("sheen"), 9);
    assert.equal(scenePresetId("aniso"), 10);
    assert.equal(scenePresetId("multiscatter"), 11);
    assert.equal(scenePresetId("metals"), 12);
    assert.equal(scenePresetId("temper"), 13);
    assert.equal(scenePresetId("thinfilm"), 14);
    assert.equal(scenePresetId("tarnish"), 15);
    assert.equal(scenePresetId("marble"), 16);
    assert.equal(scenePresetId("candle"), 17);
    assert.equal(scenePresetId("backlit"), 18);
    assert.equal(scenePresetId("milk"), 19);
    assert.equal(scenePresetId("skybrass"), 20);
    assert.equal(scenePresetId("arealights"), 21);
    assert.equal(scenePresetId("wetstreet"), 22);
    assert.equal(scenePresetId("streetbefore"), 23);
    assert.equal(scenePresetId("streetduring"), 24);
    assert.equal(scenePresetId("streetafter"), 25);
    assert.equal(scenePresetId("nightpuddle"), 26);
    assert.equal(scenePresetId("firstsnow"), 27);
    assert.equal(scenePresetId("rainwindow"), 28);
    assert.equal(scenePresetId("spectroscope"), 29);
    assert.equal(scenePresetId("unknown"), 0);
  });

  // Surface weather presets parse and round-trip cleanly through the URL hash.
  it("round-trips surface weather scene hashes", () => {
    const base = { distance: 1, lights: 1, ninth: false };
    for (const scene of ["streetbefore", "streetduring", "streetafter", "nightpuddle", "firstsnow", "rainwindow"]) {
      assert.equal(photoStateFromHash(`#scene=${scene}`).scene, scene);
      assert.equal(hashWithPhoto(base, { photo: false, split: 0.5, spp: null, scene }), `#scene=${scene}`);
    }
  });

  // Outdoor sky brass, area lights, and wet street presets parse and round-trip through the URL hash.
  it("round-trips skybrass arealights and wetstreet scene hashes", () => {
    const base = { distance: 1, lights: 1, ninth: false };
    assert.equal(photoStateFromHash("#scene=skybrass").scene, "skybrass");
    assert.equal(photoStateFromHash("#scene=arealights").scene, "arealights");
    assert.equal(photoStateFromHash("#scene=wetstreet").scene, "wetstreet");
    assert.equal(hashWithPhoto(base, { photo: false, split: 0.5, spp: null, scene: "skybrass" }), "#scene=skybrass");
    assert.equal(hashWithPhoto(base, { photo: false, split: 0.5, spp: null, scene: "arealights" }), "#scene=arealights");
    assert.equal(hashWithPhoto(base, { photo: false, split: 0.5, spp: null, scene: "wetstreet" }), "#scene=wetstreet");
  });
});

describe("orbitPoseFromHash", () => {
  // Missing or invalid yaw/pitch default to zero and out-of-range angles clamp cleanly.
  it("parses clamps and defaults orbit pose angles from hash", () => {
    assert.deepEqual(orbitPoseFromHash(""), { yaw: 0, pitch: 0 });
    assert.deepEqual(orbitPoseFromHash("#scene=wetstreet&yaw=175&pitch=42"), { yaw: 175, pitch: 42 });
    assert.deepEqual(orbitPoseFromHash("#yaw=999&pitch=-200"), { yaw: 360, pitch: -85 });
    assert.deepEqual(orbitPoseFromHash("#yaw=bad&pitch=NaN"), { yaw: 0, pitch: 0 });
  });
});

describe("metalFilmStateFromHash", () => {
  // Empty hash defaults to tempered steel iron with a 48 nm oxide film.
  it("defaults to iron with 48 nm oxide film", () => {
    assert.deepEqual(metalFilmStateFromHash(""), { ...DEFAULT_METAL_FILM });
    assert.deepEqual([...METAL_CHOICES], [
      "gold",
      "silver",
      "copper",
      "aluminium",
      "iron",
      "brass",
      "chromium",
    ]);
  });

  // Explicit metal id and thickness nm parse cleanly and clamp to 0 through 400 nm.
  it("parses and clamps metal and film parameters", () => {
    assert.deepEqual(metalFilmStateFromHash("#scene=temper&metal=gold&film=125"), {
      metal: "gold",
      film: 125,
    });
    assert.deepEqual(metalFilmStateFromHash("#metal=copper&film=999"), {
      metal: "copper",
      film: 400,
    });
    assert.deepEqual(metalFilmStateFromHash("#metal=silver&film=-20"), {
      metal: "silver",
      film: 0,
    });
    assert.deepEqual(metalFilmStateFromHash("#metal=unobtainium&film=abc"), {
      ...DEFAULT_METAL_FILM,
    });
  });
});

describe("metalIndex", () => {
  // Known catalog metal ids map to their Rust METALS index and unknown ids fall back to iron.
  it("maps catalog metal ids to Rust indices", () => {
    assert.equal(metalIndex("gold"), 0);
    assert.equal(metalIndex("silver"), 1);
    assert.equal(metalIndex("copper"), 2);
    assert.equal(metalIndex("aluminium"), 3);
    assert.equal(metalIndex("iron"), 4);
    assert.equal(metalIndex("brass"), 5);
    assert.equal(metalIndex("chromium"), 6);
    assert.equal(metalIndex("unknown"), 4);
  });
});

describe("parseDemoHash", () => {
  // Combined hash parses lighting, photo, glass and metal film slices together.
  it("parses all four materials demo state slices at once", () => {
    const parsed = parseDemoHash("#d=2&scene=temper&metal=brass&film=34&photo&spp=8");
    assert.deepEqual(parsed.state, { distance: 2, lights: 1, ninth: false });
    assert.deepEqual(parsed.photoState, { photo: true, split: 0.5, spp: 8, scene: "temper" });
    assert.deepEqual(parsed.glassState, { ...DEFAULT_GLASS });
    assert.deepEqual(parsed.metalFilmState, { metal: "brass", film: 34 });
  });

  // Temper metal and film parameters round-trip through hashWithPhoto only on the temper preset.
  it("round-trips temper metal and film parameters through hashWithPhoto", () => {
    const base = { distance: 1, lights: 1, ninth: false };
    const photo = { photo: false, split: 0.5, spp: null, scene: "temper" };
    const metal = { metal: "copper", film: 22 };
    const h = hashWithPhoto(base, photo, null, metal);
    assert.equal(h, "#scene=temper&metal=copper&film=22");
    assert.deepEqual(metalFilmStateFromHash(h), metal);
    assert.equal(hashWithPhoto(base, { ...photo, scene: "metals" }, null, metal), "#scene=metals");
    assert.equal(hashWithPhoto(base, photo, null, { ...DEFAULT_METAL_FILM }), "#scene=temper");
  });

  // Spectroscope light choice parses white/f/d/c, defaults to white, and round-trips through hashWithPhoto.
  it("parses and round-trips spectroscope light choice", () => {
    assert.deepEqual([...LIGHT_CHOICES], ["white", "f", "d", "c"]);
    assert.equal(LIGHT_WAVELENGTH_NM.f, 486.13);
    assert.equal(LIGHT_WAVELENGTH_NM.d, 589.3);
    assert.equal(LIGHT_WAVELENGTH_NM.c, 656.27);
    assert.equal(SF11_OPTICAL.nD, 1.78472);
    assert.equal(lightStateFromHash(""), "white");
    assert.equal(lightStateFromHash("#light=F"), "f");
    assert.equal(lightStateFromHash("#light=d"), "d");
    assert.equal(lightStateFromHash("#light=c"), "c");
    assert.equal(lightStateFromHash("#light=xray"), "white");
    const base = { distance: 1, lights: 1, ninth: false };
    const photo = { photo: true, split: 0.5, spp: 8, scene: "spectroscope" };
    const h = hashWithPhoto(base, photo, null, null, "d");
    assert.equal(h, "#scene=spectroscope&light=d&photo&spp=8");
    assert.equal(parseDemoHash(h).lightChoice, "d");
    assert.equal(hashWithPhoto(base, { ...photo, scene: "prism" }, null, null, "d"), "#scene=prism&photo&spp=8");
  });
});
