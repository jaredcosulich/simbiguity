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
  if (node instanceof FakeElement) return node.children.map(text).join("");
  return "";
}

function findAll(node, tag) {
  if (Array.isArray(node)) return node.flatMap((n) => findAll(n, tag));
  if (!(node instanceof FakeElement)) return [];
  const here = node.tagName === tag ? [node] : [];
  return here.concat(node.children.flatMap((c) => findAll(c, tag)));
}

const SAMPLE_HEALTHY = {
  schemaVersion: 1,
  commit: "a1b2c3d4e5f6",
  recordedAt: "2026-12-22T00:00:00Z",
  adapter: {
    renderer: "webgpu",
    description: "Apple Metal",
    software: false,
    machine: "Darwin arm64",
    browser: "Chrome 140",
  },
  config: {
    viewport: { width: 1440, height: 900, dpr: 2 },
    interactionSeconds: 3,
    interactionP95AdvisoryMs: 33,
  },
  summary: {
    totalDemos: 2,
    readyCount: 2,
    demosWithoutReadySignal: 0,
    blankCanvasCount: 0,
    blackCanvasCount: 0,
    brokenReadoutCount: 0,
    overBudgetCount: 0,
    worstInteractionP95Ms: 16.5,
    worstInteractionSlug: "acoustics",
    slowestLoadS: 1.4,
    slowestLoadSlug: "waves",
    targetDemosWithoutReadySignal: 0,
    advisoryInteractionP95Ms: 33,
  },
  verdict: "pass",
  regressions: [],
  demos: [
    {
      slug: "waves",
      title: "Waves",
      interaction: "orbit",
      ready: true,
      loadS: 1.4,
      interactionP95Ms: 14.2,
      interactionFps: 60,
      pageStepMs: 1.8,
      picture: { blankFrameCount: 0, blackFrameCount: 0, frozenFrameCount: 0, uncapturedErrorCount: 0, minMeanLuminance: 0.42 },
      brokenReadouts: [],
      status: "pass",
      issues: [],
    },
    {
      slug: "acoustics",
      title: "Acoustics",
      interaction: "slider:freq",
      ready: true,
      loadS: 0.9,
      interactionP95Ms: 16.5,
      interactionFps: 60,
      pageFrameMs: 16.1,
      picture: { blankFrameCount: 0, blackFrameCount: 0, frozenFrameCount: 0, uncapturedErrorCount: 0, minMeanLuminance: 0.35 },
      brokenReadouts: [],
      status: "pass",
      issues: [],
    },
  ],
};

let demoHealthUrl;
let shouldFocusDemoHealth;
let isDemoHealthData;
let loadDemoHealth;
let demoHealthStatusMeta;
let formatPictureHealth;
let formatReadoutHealth;
let buildDemoHealthMetaParts;
let buildDemoHealthCards;
let renderDemoHealthRow;
let renderDemoHealthTable;
let renderDemoHealth;

before(async () => {
  globalThis.Node = FakeNode;
  globalThis.document = {
    createElement: (tag) => new FakeElement(tag),
    createTextNode: (t) => new FakeText(t),
  };
  ({
    demoHealthUrl,
    shouldFocusDemoHealth,
    isDemoHealthData,
    loadDemoHealth,
    demoHealthStatusMeta,
    formatPictureHealth,
    formatReadoutHealth,
    buildDemoHealthMetaParts,
    buildDemoHealthCards,
  } = await import("./demo-health-data.js"));
  ({ renderDemoHealthRow } = await import("./demo-health-row.js"));
  ({ renderDemoHealthTable } = await import("./demo-health-table.js"));
  ({ renderDemoHealth } = await import("./demo-health-section.js"));
});

describe("demo-health-data helpers", () => {
  // Resolves same-site ?demoHealth paths, rejects cross-origin URLs, and detects view focus parameters.
  it("resolves demoHealthUrl and detects demo-health focus queries", () => {
    assert.equal(demoHealthUrl(""), "demo-health.json");
    assert.equal(
      demoHealthUrl("?demoHealth=fixtures/demo-health-broken-readout.json"),
      "fixtures/demo-health-broken-readout.json",
    );
    assert.equal(demoHealthUrl("?demoHealth=https://evil.example/x.json"), "demo-health.json");
    assert.equal(demoHealthUrl("?demoHealth=//evil.example/x.json"), "demo-health.json");

    assert.equal(shouldFocusDemoHealth("", ""), false);
    assert.equal(shouldFocusDemoHealth("?view=demo-health", ""), true);
    assert.equal(shouldFocusDemoHealth("?demoHealth=fixtures/a.json", ""), true);
    assert.equal(shouldFocusDemoHealth("", "#demo-health"), true);
  });

  // Validates demo-health payload shape and degrades cleanly to null on HTTP, network, or schema errors.
  it("validates payload shape and handles loadDemoHealth failures", async () => {
    assert.equal(isDemoHealthData(SAMPLE_HEALTHY), true);
    assert.equal(isDemoHealthData(null), false);
    assert.equal(isDemoHealthData({ demos: [] }), false);
    assert.equal(isDemoHealthData({ summary: {} }), false);

    const ok = await loadDemoHealth("demo-health.json", async () => ({
      ok: true,
      json: async () => SAMPLE_HEALTHY,
    }));
    assert.deepEqual(ok, SAMPLE_HEALTHY);
    assert.equal(await loadDemoHealth("x.json", async () => ({ ok: false })), null);
    assert.equal(
      await loadDemoHealth("x.json", async () => { throw new Error("offline"); }),
      null,
    );
    assert.equal(
      await loadDemoHealth("x.json", async () => ({ ok: true, json: async () => ({ bad: 1 }) })),
      null,
    );
  });

  // Formats verdict pills, picture health summaries, broken readouts, metadata bar, and summary cards.
  it("formats status pills picture readouts metadata and summary cards", () => {
    assert.deepEqual(demoHealthStatusMeta("pass"), { cls: "passing", label: "Healthy" });
    assert.deepEqual(demoHealthStatusMeta("fail"), { cls: "failing", label: "Failing" });
    assert.deepEqual(demoHealthStatusMeta("advisory"), { cls: "untested", label: "Advisory" });

    assert.deepEqual(formatPictureHealth(null), { cls: "untested", label: "Pending", detail: "" });
    assert.deepEqual(
      formatPictureHealth({ blankFrameCount: 0, blackFrameCount: 0, minMeanLuminance: 0.42 }),
      { cls: "passing", label: "OK", detail: "lum 42%" },
    );
    const badPic = formatPictureHealth({
      blankFrameCount: 1,
      blackFrameCount: 2,
      frozenFrameCount: 1,
      uncapturedErrorCount: 3,
    });
    assert.equal(badPic.cls, "failing");
    assert.match(badPic.label, /1 blank/);
    assert.match(badPic.label, /2 black/);
    assert.match(badPic.label, /1 frozen/);
    assert.match(badPic.label, /3 GPU err/);

    assert.deepEqual(formatReadoutHealth([]), { cls: "passing", label: "Clean", detail: "" });
    const badRo = formatReadoutHealth([
      { selector: "#r-info", token: "[object Object]", snippet: "State: [object Object]" },
    ]);
    assert.equal(badRo.cls, "failing");
    assert.equal(badRo.label, "[object Object]");
    assert.match(badRo.detail, /#r-info/);

    const meta = buildDemoHealthMetaParts(SAMPLE_HEALTHY);
    assert.ok(meta.includes("Build a1b2c3d"));
    assert.ok(meta.includes("Apple Metal"));
    assert.ok(meta.includes("2 demos"));

    const cards = buildDemoHealthCards(SAMPLE_HEALTHY);
    assert.equal(cards.length, 4);
    assert.equal(cards[0].status, "pass");
    assert.equal(cards[1].status, "pass");
    assert.equal(cards[2].status, "pass");
    assert.equal(cards[3].status, "pass");
  });
});

describe("demo-health UI components", () => {
  // Renders individual rows, sorts failing demos ahead of advisory and passing rows, and displays alert banners on failures.
  it("renders demo health rows sorted table and full section with regressions", () => {
    assert.deepEqual(renderDemoHealth(null), []);

    const healthyNodes = renderDemoHealth(SAMPLE_HEALTHY);
    const healthyText = text(healthyNodes);
    assert.match(healthyText, /Real-GPU demo health/);
    assert.match(healthyText, /Demo health: Healthy/);
    assert.match(healthyText, /0 broken readouts/);

    const failingData = {
      ...SAMPLE_HEALTHY,
      verdict: "fail",
      summary: {
        ...SAMPLE_HEALTHY.summary,
        demosWithoutReadySignal: 1,
        brokenReadoutCount: 1,
        overBudgetCount: 1,
        worstInteractionP95Ms: 50.0,
        worstInteractionSlug: "indirect",
      },
      regressions: ["broken-demo: broken readout ([object Object])"],
      demos: [
        SAMPLE_HEALTHY.demos[0],
        {
          slug: "indirect",
          title: "Indirect",
          interaction: "orbit",
          ready: true,
          loadS: 1.2,
          interactionP95Ms: 50.0,
          interactionFps: 20,
          picture: { blankFrameCount: 0, blackFrameCount: 0, minMeanLuminance: 0.3 },
          brokenReadouts: [],
          status: "advisory",
          issues: ["interaction p95 50.0 ms > 33 ms advisory"],
        },
        {
          slug: "broken-demo",
          title: "Broken Demo",
          interaction: "click:#run",
          ready: false,
          loadS: 2.0,
          interactionP95Ms: 18.0,
          interactionFps: 55,
          picture: { blankFrameCount: 1, blackFrameCount: 0, minMeanLuminance: 0.5 },
          brokenReadouts: [{ selector: "#r-out", token: "[object Object]", snippet: "val=[object Object]" }],
          status: "fail",
          issues: ["broken readout ([object Object])"],
        },
      ],
    };

    const table = renderDemoHealthTable(failingData.demos);
    const rows = findAll(table, "tr").slice(1);
    assert.equal(rows.length, 3);
    assert.equal(rows[0].attributes["data-demo"], "broken-demo");
    assert.equal(rows[0].className, "failed");
    assert.equal(rows[1].attributes["data-demo"], "indirect");
    assert.equal(rows[1].className, "advisory-row");
    assert.equal(rows[2].attributes["data-demo"], "waves");

    const singleRow = renderDemoHealthRow(failingData.demos[2]);
    assert.match(text(singleRow), /\[object Object\]/);
    assert.match(text(singleRow), /Missing/);
    assert.match(text(singleRow), /1 blank/);

    const failNodes = renderDemoHealth(failingData);
    assert.match(text(failNodes), /Demo health: Failing/);
    assert.match(text(failNodes), /broken-demo: broken readout/);
  });
});
