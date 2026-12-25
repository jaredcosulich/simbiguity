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
  }
  setAttribute(k, v) {
    this.attributes[k] = String(v);
  }
  append(child) {
    this.children.push(child);
  }
}

function text(node) {
  if (Array.isArray(node)) return node.map(text).join("");
  if (node instanceof FakeText) return node.textContent;
  return node.children.map(text).join("");
}

function findAll(node, tag) {
  if (Array.isArray(node)) return node.flatMap((n) => findAll(n, tag));
  if (!(node instanceof FakeElement)) return [];
  const here = node.tagName === tag ? [node] : [];
  return here.concat(node.children.flatMap((c) => findAll(c, tag)));
}

const SAMPLE_SCORECARD = {
  schemaVersion: 1,
  demo: "flagship-room",
  commit: "a3ce963b154e4e0f77aad41535d88f22b4987c91",
  recordedAt: "2026-12-19T00:00:00Z",
  adapter: {
    renderer: "webgpu",
    description: "Apple Metal (reference Mac)",
    software: false,
    machine: "Darwin arm64",
    browser: "Chrome",
  },
  config: {
    viewport: { width: 1440, height: 900, dpr: 2 },
    walkSeconds: 10,
    breezeOn: true,
    query: "",
    slowMs: 0,
  },
  axes: {
    load: {
      timeToFirstPictureS: 2.1,
      timeToReadyS: 36.5,
      targetFirstPictureS: 2.5,
      status: "advisory",
      note: "Reference Mac baseline",
    },
    usability: {
      walkFrameP50Ms: 37.0,
      walkFrameP95Ms: 645.0,
      maxHitchMs: 1600.0,
      walkFps: 27.0,
      pageFrameMs: 645.0,
      targetP95Ms: 16.7,
      governorPeakRung: "probe-gi",
      governorStillRung: "full",
      rtGiRestoredWhenStill: true,
      probesReference: {
        timeToReadyS: 2.1,
        walkFps: 58.0,
        walkFrameP95Ms: 16.8,
      },
      status: "advisory",
      note: "Default RT GI baseline",
    },
    realism: {
      flip: null,
      floorFlip: 0.09,
      targetFlip: 0.05,
      stillConverged: true,
      source: "realism-floor",
      commit: "a3ce963b154e4e0f77aad41535d88f22b4987c91",
      status: "advisory",
      note: "Joined with realism board",
    },
  },
  verdict: "advisory",
  regressions: [],
};

let scorecardUrl;
let shouldFocusScorecard;
let isScorecardData;
let loadScorecard;
let joinScorecardRealism;
let statusMeta;
let fmtSeconds;
let fmtMs;
let fmtFps;
let fmtFlip;
let fmtRung;
let fmtRatio;
let fmtPercent;
let fmtCount;
let buildScorecardMetaParts;
let buildLoadCardModel;
let buildUsabilityCardModel;
let buildRealismCardModel;
let buildPictureCardModel;
let renderScorecardAxisCard;
let renderScorecardAlert;
let renderFlagshipScorecard;

before(async () => {
  globalThis.Node = FakeNode;
  globalThis.document = {
    createElement: (tag) => new FakeElement(tag),
    createTextNode: (t) => new FakeText(t),
  };
  ({
    scorecardUrl,
    shouldFocusScorecard,
    isScorecardData,
    loadScorecard,
    joinScorecardRealism,
    statusMeta,
    fmtSeconds,
    fmtMs,
    fmtFps,
    fmtFlip,
    fmtRung,
    fmtRatio,
    fmtPercent,
    fmtCount,
    buildScorecardMetaParts,
    buildLoadCardModel,
    buildUsabilityCardModel,
    buildRealismCardModel,
    buildPictureCardModel,
  } = await import("./scorecard-data.js"));
  ({ renderScorecardAxisCard } = await import("./scorecard-axis-card.js"));
  ({ renderScorecardAlert } = await import("./scorecard-alert.js"));
  ({ renderFlagshipScorecard } = await import("./scorecard-section.js"));
});

describe("scorecard-data helpers", () => {
  // Resolves same-site relative ?scorecard paths while rejecting absolute or protocol-relative URLs.
  it("resolves scorecardUrl and detects focus query or hash", () => {
    assert.equal(scorecardUrl(""), "flagship-scorecard.json");
    assert.equal(
      scorecardUrl("?scorecard=fixtures/flagship-scorecard-regression.json"),
      "fixtures/flagship-scorecard-regression.json",
    );
    assert.equal(scorecardUrl("?scorecard=https://evil.example/x.json"), "flagship-scorecard.json");
    assert.equal(scorecardUrl("?scorecard=//evil.example/x.json"), "flagship-scorecard.json");

    assert.equal(shouldFocusScorecard("", ""), false);
    assert.equal(shouldFocusScorecard("?view=scorecard", ""), true);
    assert.equal(shouldFocusScorecard("?scorecard=fixtures/x.json", ""), true);
    assert.equal(shouldFocusScorecard("", "#scorecard"), true);
    assert.equal(shouldFocusScorecard("", "#flagship-scorecard"), true);
  });

  // Validates scorecard payload shape including optional picture axis and degrades cleanly to null on network HTTP or schema errors.
  it("validates scorecard data and handles fetch failures in loadScorecard", async () => {
    assert.equal(isScorecardData(SAMPLE_SCORECARD), true);
    assert.equal(
      isScorecardData({ ...SAMPLE_SCORECARD, axes: { ...SAMPLE_SCORECARD.axes, picture: { status: "pass" } } }),
      true,
    );
    assert.equal(
      isScorecardData({ ...SAMPLE_SCORECARD, axes: { ...SAMPLE_SCORECARD.axes, picture: null } }),
      false,
    );
    assert.equal(isScorecardData(null), false);
    assert.equal(isScorecardData({ axes: { load: {} } }), false);

    const loaded = await loadScorecard("flagship-scorecard.json", async () => ({
      ok: true,
      json: async () => SAMPLE_SCORECARD,
    }));
    assert.deepEqual(loaded, SAMPLE_SCORECARD);
    assert.equal(await loadScorecard("x.json", async () => ({ ok: false })), null);
    assert.equal(
      await loadScorecard("x.json", async () => {
        throw new Error("offline");
      }),
      null,
    );
    assert.equal(
      await loadScorecard("x.json", async () => ({ ok: true, json: async () => ({ bad: true }) })),
      null,
    );
  });

  // Joins live flagship-room FLIP from report.realism and classifies pass advisory or regression status.
  it("joins realism board entries onto the scorecard and classifies status", () => {
    assert.equal(joinScorecardRealism(null, []), null);
    assert.equal(joinScorecardRealism(SAMPLE_SCORECARD, []), SAMPLE_SCORECARD);

    const passing = joinScorecardRealism(
      SAMPLE_SCORECARD,
      [{ slug: "flagship-room", flip: 0.042, floorFlip: 0.09 }],
      "deadbeef1234",
    );
    assert.equal(passing.axes.realism.flip, 0.042);
    assert.equal(passing.axes.realism.status, "pass");
    assert.equal(passing.axes.realism.source, "realism-board");
    assert.equal(passing.axes.realism.commit, "deadbeef1234");

    const regressed = joinScorecardRealism(
      SAMPLE_SCORECARD,
      [{ slug: "flagship-room", flip: 0.14, floorFlip: 0.09 }],
    );
    assert.equal(regressed.axes.realism.status, "regression");
  });

  // Formats axis status badges numeric measurements rung slugs metadata bar and card view models.
  it("formats scorecard metrics rungs metadata and axis card models", () => {
    assert.deepEqual(statusMeta("pass"), { cls: "passing", label: "Target met" });
    assert.deepEqual(statusMeta("regression"), { cls: "failing", label: "Regression" });
    assert.deepEqual(statusMeta("advisory"), { cls: "untested", label: "Advisory" });

    assert.equal(fmtSeconds(2.1), "2.10 s");
    assert.equal(fmtSeconds(null), "—");
    assert.equal(fmtMs(16.74), "16.7 ms");
    assert.equal(fmtMs(Number.NaN), "—");
    assert.equal(fmtFps(58.4), "58 fps");
    assert.equal(fmtFps(undefined), "—");
    assert.equal(fmtFlip(0.0442), "0.044");
    assert.equal(fmtFlip(null), "—");
    assert.equal(fmtRung("probe-gi"), "Probe GI");
    assert.equal(fmtRung(""), "—");
    assert.equal(fmtRatio(0.842), "0.84");
    assert.equal(fmtRatio(null), "—");
    assert.equal(fmtPercent(0.0125), "1.25%");
    assert.equal(fmtPercent(undefined), "—");
    assert.equal(fmtCount(3), "3");
    assert.equal(fmtCount(null), "—");

    const meta = buildScorecardMetaParts({
      ...SAMPLE_SCORECARD,
      config: { ...SAMPLE_SCORECARD.config, slowMs: 25 },
    });
    assert.ok(meta.some((p) => p.includes("Build a3ce963")));
    assert.ok(meta.some((p) => p.includes("slow-demo +25 ms/frame")));

    const loadModel = buildLoadCardModel(SAMPLE_SCORECARD.axes.load, SAMPLE_SCORECARD.axes.usability);
    assert.equal(loadModel.headline, "2.10 s first picture");
    const usabilityModel = buildUsabilityCardModel(SAMPLE_SCORECARD.axes.usability);
    assert.equal(usabilityModel.headline, "27 fps · p95 645.0 ms");
    const realismModel = buildRealismCardModel(SAMPLE_SCORECARD.axes.realism);
    assert.equal(realismModel.headline, "Floor ≤ 0.09");

    const greenPic = buildPictureCardModel({
      blackFrameCount: 0,
      frozenFrameCount: 0,
      sharpnessRatio: 0.84,
      maxSpeckleFraction: 0.0012,
      uncapturedErrorCount: 0,
      status: "pass",
      note: "All clean",
    });
    assert.equal(greenPic.title, "Picture");
    assert.equal(greenPic.status, "pass");
    assert.equal(greenPic.headline, "Sharpness 0.84 · 0 black");
    assert.equal(greenPic.rows.length, 5);

    const badPic = buildPictureCardModel({
      blackFrameCount: 2,
      frozenFrameCount: 1,
      sharpnessRatio: 0.28,
      maxSpeckleFraction: 0.032,
      uncapturedErrorCount: 3,
      status: "regression",
    });
    assert.equal(badPic.headline, "2 black · 1 frozen · 3 GPU err");
    assert.equal(badPic.status, "regression");

    const pendingPic = buildPictureCardModel({});
    assert.equal(pendingPic.headline, "Pending GPU walk");
    assert.equal(pendingPic.status, "advisory");
  });
});

describe("scorecard UI components", () => {
  // Renders an axis card with pill headline definition list and regression class when failing.
  it("renders axis cards and regression alert banners", () => {
    const card = renderScorecardAxisCard({
      title: "Usability",
      status: "regression",
      headline: "24 fps · p95 48.6 ms",
      rows: [["Walk p95 target", "≤ 16.7 ms"]],
      note: "Slowed build",
    });
    assert.equal(card.className, "scorecard-card failing");
    assert.equal(card.attributes["data-axis"], "usability");
    assert.match(text(card), /Regression/);
    assert.match(text(card), /Slowed build/);

    assert.equal(renderScorecardAlert([]), null);
    const alert = renderScorecardAlert(["Usability regression: p95 exceeded"]);
    assert.equal(alert.attributes.role, "alert");
    assert.match(text(alert), /Scorecard regression flagged/);
  });

  // Renders all three scorecard axes, omits section on invalid payload, and shows regression alert when failing.
  it("renders the full flagship scorecard section for baseline and regression payloads", () => {
    assert.deepEqual(renderFlagshipScorecard(null), []);

    const baselineNodes = renderFlagshipScorecard(SAMPLE_SCORECARD, {
      realism: [{ slug: "flagship-room", flip: 0.044, floorFlip: 0.09 }],
      commit: "abc1234",
    });
    const articles = findAll(baselineNodes, "article");
    assert.equal(articles.length, 3);
    assert.deepEqual(
      articles.map((a) => a.attributes["data-axis"]),
      ["load", "usability", "realism"],
    );
    assert.match(text(articles[2]), /FLIP 0\.044/);

    const regressed = {
      ...SAMPLE_SCORECARD,
      verdict: "regression",
      regressions: ["Usability regression: walk frame p95 48.6 ms exceeded baseline 16.8 ms"],
      axes: {
        ...SAMPLE_SCORECARD.axes,
        usability: { ...SAMPLE_SCORECARD.axes.usability, status: "regression" },
      },
    };
    const regNodes = renderFlagshipScorecard(regressed);
    const alerts = findAll(regNodes, "div").filter((d) => d.attributes.role === "alert");
    assert.equal(alerts.length, 1);
    assert.match(text(alerts[0]), /48\.6 ms exceeded baseline/);

    const fourAxis = {
      ...SAMPLE_SCORECARD,
      verdict: "regression",
      regressions: ["Picture regression: 2 black frame(s) detected (mean luminance < 5%)"],
      axes: {
        ...SAMPLE_SCORECARD.axes,
        picture: {
          frameCount: 10,
          blackFrameCount: 2,
          frozenFrameCount: 0,
          sharpnessRatio: 0.28,
          maxSpeckleFraction: 0.014,
          uncapturedErrorCount: 1,
          targetBlackFrames: 0,
          targetFrozenFrames: 0,
          targetMinSharpnessRatio: 0.5,
          targetMaxSpeckleFraction: 0.01,
          targetUncapturedErrors: 0,
          status: "regression",
          note: "Black canvas after stop+look",
        },
      },
    };
    const fourNodes = renderFlagshipScorecard(fourAxis);
    const fourArticles = findAll(fourNodes, "article");
    assert.equal(fourArticles.length, 4);
    assert.deepEqual(
      fourArticles.map((a) => a.attributes["data-axis"]),
      ["load", "usability", "realism", "picture"],
    );
    assert.equal(fourArticles[3].className, "scorecard-card failing");
    assert.match(text(fourArticles[3]), /2 black · 1 GPU err/);
    assert.match(text(fourArticles[3]), /0\.28/);
  });
});
