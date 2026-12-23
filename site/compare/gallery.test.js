import { before, describe, it } from "node:test";
import assert from "node:assert/strict";

class FakeNode {}
class FakeText extends FakeNode {
  constructor(text) {
    super();
    this.textContent = text;
  }
}
class FakeElement extends FakeNode {
  constructor(tag) {
    super();
    this.tagName = tag;
    this.className = "";
    this.attributes = {};
    this.children = [];
    this.style = {};
    this.listeners = {};
    this.value = "";
  }
  setAttribute(k, v) {
    this.attributes[k] = String(v);
    if (k === "value") this.value = String(v);
  }
  addEventListener(type, fn) {
    this.listeners[type] = fn;
  }
  append(child) {
    this.children.push(child);
  }
  set textContent(v) {
    this.children = v ? [new FakeText(String(v))] : [];
  }
  get textContent() {
    return this.children.map(text).join("");
  }
}

function text(node) {
  if (Array.isArray(node)) return node.map(text).join("");
  if (node instanceof FakeText) return node.textContent;
  if (!node || !Array.isArray(node.children)) return "";
  return node.children.map(text).join("");
}

function findAll(node, tag) {
  if (Array.isArray(node)) return node.flatMap((n) => findAll(n, tag));
  if (!(node instanceof FakeElement)) return [];
  const here = node.tagName === tag ? [node] : [];
  return here.concat(node.children.flatMap((c) => findAll(c, tag)));
}

const SAMPLE_SCORED_PAIR = {
  id: "candle",
  title: "Candle in a dark room",
  summary: "Beeswax candle on matte black card",
  demo: "flames",
  hash: "#scene=evening&lens=50,5.9&t=5",
  status: "scored",
  camera: { focal35mm: 50, fNumber: 2.8, shutterS: 1 / 60, iso: 800, ev100: 5.9 },
  photo: {
    path: "fixtures/candle-photo.png",
    license: "CC0-1.0",
    licenseUrl: "https://creativecommons.org/publicdomain/zero/1.0/",
    author: "Simbiguity contributor",
    sourceUrl: "self",
    changes: "cropped and resized",
  },
  render: {
    path: "fixtures/candle-render.png",
  },
  score: {
    exposureGapStops: -0.4,
    deltaEMean: 4.8,
    castAb: [1.1, -0.7],
    contrastRatio: 0.96,
    colourfulnessRatio: 1.04,
    histEmd: 0.18,
    flipGlance: 0.27,
  },
  floors: { gap: 1.0, deltaE: 10.0, flip: 0.45 },
};

const SAMPLE_CC_BY_PAIR = {
  ...SAMPLE_SCORED_PAIR,
  id: "water-glass",
  title: "Glass of water in sun",
  demo: "caustics",
  hash: "#lens=26,14&preset=lens&play=0",
  photo: {
    path: "fixtures/water-glass-photo.png",
    license: "CC-BY-4.0",
    licenseUrl: "https://creativecommons.org/licenses/by/4.0/",
    author: "Alex Example",
    attribution: "Alex Example, Wikimedia Commons",
    sourceUrl: "https://commons.wikimedia.org/wiki/File:Example_caustics.jpg",
    changes: "cropped, resized",
  },
  score: {
    exposureGapStops: 1.6,
    deltaEMean: 6.2,
    castAb: [-0.9, 1.3],
    contrastRatio: 0.88,
    colourfulnessRatio: 0.92,
    histEmd: 0.42,
    flipGlance: 0.31,
  },
};

const SAMPLE_WANTED_PAIR = {
  id: "soap-film",
  title: "Soap film in a wire loop",
  summary: "Thin-film interference against matte black card",
  demo: "films",
  hash: "#scene=catenoid&lens=50,8.0&t=1.2",
  status: "photo-wanted",
  camera: { focal35mm: 50, fNumber: 4.0, shutterS: 1 / 60, iso: 200, ev100: 8.0 },
};

let manifestUrlFromSearch;
let loadManifest;
let formatShutter;
let formatCameraLine;
let formatStops;
let evaluateFloorStatus;
let liveDemoHref;
let renderCreditLine;
let renderScoreTable;
let renderWipeViewer;
let renderScoredCard;
let renderPhotoWantedCard;
let renderGallery;
let mountGallery;

before(async () => {
  globalThis.Node = FakeNode;
  globalThis.document = {
    createElement: (tag) => new FakeElement(tag),
    createTextNode: (t) => new FakeText(t),
  };
  ({
    manifestUrlFromSearch,
    loadManifest,
    formatShutter,
    formatCameraLine,
    formatStops,
    evaluateFloorStatus,
    liveDemoHref,
    renderCreditLine,
    renderScoreTable,
    renderWipeViewer,
    renderScoredCard,
    renderPhotoWantedCard,
    renderGallery,
    mountGallery,
  } = await import("./gallery.js"));
});

describe("manifestUrlFromSearch", () => {
  // Empty search or unsafe paths fall back to manifest.json while safe relative fixture paths pass through.
  it("accepts safe relative paths and rejects traversal or external URLs", () => {
    assert.equal(manifestUrlFromSearch(""), "manifest.json");
    assert.equal(manifestUrlFromSearch("?manifest=fixtures/scored-candle.json"), "fixtures/scored-candle.json");
    assert.equal(manifestUrlFromSearch("?manifest=../secret.json"), "manifest.json");
    assert.equal(manifestUrlFromSearch("?manifest=/etc/passwd"), "manifest.json");
    assert.equal(manifestUrlFromSearch("?manifest=https://evil.example/m.json"), "manifest.json");
  });
});

describe("loadManifest", () => {
  // Valid manifests return parsed JSON with cache disabled; HTTP or shape errors throw clear messages.
  it("loads valid manifest JSON and rejects invalid payloads", async () => {
    let seen;
    const data = await loadManifest("fixtures/test.json", async (url, opts) => {
      seen = { url, opts };
      return { ok: true, json: async () => ({ schemaVersion: 1, pairs: [SAMPLE_WANTED_PAIR] }) };
    });
    assert.deepEqual(seen, { url: "fixtures/test.json", opts: { cache: "no-store" } });
    assert.equal(data.pairs.length, 1);

    await assert.rejects(() => loadManifest("missing.json", async () => ({ ok: false, status: 404 })), /HTTP 404/);
    await assert.rejects(
      () => loadManifest("bad.json", async () => ({ ok: true, json: async () => ({ nope: true }) })),
      /Invalid manifest format/,
    );
  });
});

describe("formatting and floor evaluation", () => {
  // Camera dials, shutters, signed stops, and live demo URLs format cleanly including missing values.
  it("formats shutters camera lines stops and live links", () => {
    assert.equal(formatShutter(1 / 60), "1/60 s");
    assert.equal(formatShutter(0.5), "0.5 s");
    assert.equal(formatShutter(0), "—");
    assert.equal(
      formatCameraLine(SAMPLE_SCORED_PAIR.camera),
      "50 mm-equiv · f/2.8 · 1/60 s · ISO 800 (EV₁₀₀ 5.9)",
    );
    assert.equal(formatCameraLine(null), "Camera settings pending");
    assert.equal(formatStops(-0.4), "−0.4 stops");
    assert.equal(formatStops(1.6), "+1.6 stops");
    assert.equal(formatStops(0.001), "0.0 stops");
    assert.equal(formatStops(Number.NaN), "—");
    assert.equal(liveDemoHref(SAMPLE_SCORED_PAIR), "../demos/flames/#scene=evening&lens=50,5.9&t=5");
  });

  // Floor evaluator marks pairs within or over advisory ceilings across gap, deltaE, and FLIP.
  it("flags over-floor scores and passes within-floor scores", () => {
    const ok = evaluateFloorStatus(SAMPLE_SCORED_PAIR.score, SAMPLE_SCORED_PAIR.floors);
    assert.equal(ok.anyOver, false);
    assert.equal(ok.gapOver, false);

    const over = evaluateFloorStatus(SAMPLE_CC_BY_PAIR.score, SAMPLE_SCORED_PAIR.floors);
    assert.equal(over.anyOver, true);
    assert.equal(over.gapOver, true);
    assert.equal(over.deltaEOver, false);
  });
});

describe("renderScoredCard and renderWipeViewer", () => {
  // Scored candle card renders lazy photo and render images, wipe slider, camera line, scores, credit, and live link.
  it("renders a scored comparison pair with wipe slider and live link", () => {
    const card = renderScoredCard(SAMPLE_SCORED_PAIR);
    assert.equal(card.attributes["data-status"], "scored");
    assert.equal(card.className, "pair-card");

    const imgs = findAll(card, "img");
    assert.equal(imgs.length, 2);
    assert.equal(imgs[0].attributes.loading, "lazy");
    assert.equal(imgs[1].attributes.loading, "lazy");
    assert.equal(imgs[1].attributes.src, "fixtures/candle-photo.png");

    const slider = findAll(card, "input")[0];
    assert.equal(slider.attributes.value, "50");
    slider.value = "75";
    slider.listeners.input();
    assert.match(text(card), /75%/);
    assert.match(text(card), /−0\.4 stops/);
    assert.match(text(card), /Within floors/);
    assert.match(text(card), /CC0-1\.0/);

    const links = findAll(card, "a");
    assert.ok(links.some((a) => a.attributes.href === "../demos/flames/#scene=evening&lens=50,5.9&t=5"));
  });

  // Wipe viewer clamps out-of-range initial split values and updates clip-path on input events.
  it("clamps initial split bounds in renderWipeViewer", () => {
    const viewer = renderWipeViewer(SAMPLE_SCORED_PAIR, { initialSplit: 150 });
    const slider = findAll(viewer, "input")[0];
    assert.equal(slider.attributes.value, "100");
  });
});

describe("renderCreditLine and over-floor card", () => {
  // CC-BY-4.0 entry renders full attribution string, licence link, adaptation changes, and source link.
  it("renders CC-BY-4.0 attribution licence link changes and amber over-floor pill", () => {
    const credit = renderCreditLine(SAMPLE_CC_BY_PAIR.photo);
    const creditText = text(credit);
    assert.match(creditText, /Alex Example, Wikimedia Commons/);
    assert.match(creditText, /CC-BY-4\.0/);
    assert.match(creditText, /changes: cropped, resized/);
    const links = findAll(credit, "a");
    assert.equal(links[0].attributes.href, "https://creativecommons.org/licenses/by/4.0/");
    assert.equal(links[1].attributes.href, "https://commons.wikimedia.org/wiki/File:Example_caustics.jpg");

    const card = renderScoredCard(SAMPLE_CC_BY_PAIR);
    assert.match(card.className, /over-floor/);
    assert.match(text(card), /Over advisory floor/);
    assert.match(text(card), /\+1\.6 stops/);
    assert.equal(renderCreditLine(null), null);

    const table = renderScoreTable(
      SAMPLE_CC_BY_PAIR.score,
      evaluateFloorStatus(SAMPLE_CC_BY_PAIR.score, SAMPLE_SCORED_PAIR.floors),
    );
    const rows = findAll(findAll(table, "tbody"), "tr");
    assert.equal(rows.length, 4);
    assert.equal(rows[0].className, "over-row");
  });
});

describe("renderPhotoWantedCard and mountGallery", () => {
  // Photo-wanted card renders zero img elements, shows capture checklist, sidecar template, and live demo link.
  it("renders honest photo-wanted card without stand-in images", () => {
    const card = renderPhotoWantedCard(SAMPLE_WANTED_PAIR);
    assert.equal(card.attributes["data-status"], "photo-wanted");
    assert.equal(findAll(card, "img").length, 0);
    const content = text(card);
    assert.match(content, /Photo wanted/);
    assert.match(content, /never show a stand-in image/);
    assert.match(content, /site\/compare\/pairs\/soap-film\.toml/);
    assert.match(content, /CC0-1\.0/);
  });

  // renderGallery summarizes scored vs wanted counts and mountGallery mounts error UI on fetch failures.
  it("renders gallery summary and handles mount success and failure", async () => {
    const nodes = renderGallery({
      generatedAt: "2026-12-23",
      pairs: [SAMPLE_SCORED_PAIR, SAMPLE_WANTED_PAIR],
    });
    assert.match(text(nodes[0]), /1 \/ 1 within advisory floors/);
    assert.match(text(nodes[0]), /2 milestone pairs/);

    const root = new FakeElement("main");
    await mountGallery({
      root,
      search: "?manifest=fixtures/ok.json",
      fetchFn: async () => ({
        ok: true,
        json: async () => ({ pairs: [SAMPLE_WANTED_PAIR] }),
      }),
    });
    assert.match(text(root), /1 photo wanted/);

    await mountGallery({
      root,
      search: "",
      fetchFn: async () => {
        throw new Error("offline");
      },
    });
    assert.match(text(root), /Could not load comparison manifest/);
  });
});
