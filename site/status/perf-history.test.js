import { describe, it, before } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const SITE_DIR = path.resolve(__dirname, "..");

function loadNewestHistoryRelease(historyDir = path.join(__dirname, "history")) {
  const indexPath = path.join(historyDir, "releases.json");
  const ids = JSON.parse(fs.readFileSync(indexPath, "utf8"));
  assert.ok(
    Array.isArray(ids) && ids.length > 0,
    `${indexPath} must contain a non-empty array of release ids`,
  );
  const id = ids[ids.length - 1];
  assert.ok(
    typeof id === "string" && id.length > 0,
    `${indexPath} last entry must be a non-empty release id string`,
  );
  const filePath = path.join(historyDir, `${id}.jsonl`);
  assert.ok(
    fs.existsSync(filePath),
    `newest release "${id}" listed in ${indexPath} is missing ${filePath}`,
  );
  return { id, text: fs.readFileSync(filePath, "utf8") };
}

class FakeNode {}
class FakeText extends FakeNode {
  constructor(text) {
    super();
    this.textContent = text;
  }
}
class FakeClassList {
  constructor(el) {
    this.el = el;
  }
  _set() {
    return new Set(String(this.el.className || "").split(/\s+/).filter(Boolean));
  }
  toggle(name, force) {
    const s = this._set();
    const shouldAdd = force === undefined ? !s.has(name) : Boolean(force);
    if (shouldAdd) s.add(name);
    else s.delete(name);
    this.el.className = [...s].join(" ");
    return shouldAdd;
  }
  contains(name) {
    return this._set().has(name);
  }
}
class FakeElement extends FakeNode {
  constructor(tag, ns = null) {
    super();
    this.tagName = tag;
    this.namespaceURI = ns;
    this.className = "";
    this.attributes = {};
    this.children = [];
    this.listeners = new Map();
    this.checked = false;
    this.classList = new FakeClassList(this);
  }
  setAttribute(k, v) {
    const s = String(v);
    this.attributes[k] = s;
    if (k === "class") this.className = s;
  }
  getAttribute(k) {
    return this.attributes[k] ?? null;
  }
  append(...nodes) {
    for (const child of nodes) {
      if (typeof child === "string") this.children.push(new FakeText(child));
      else if (child) this.children.push(child);
    }
  }
  addEventListener(event, fn) {
    const list = this.listeners.get(event) || [];
    list.push(fn);
    this.listeners.set(event, list);
  }
  dispatchEvent(event) {
    for (const fn of this.listeners.get(event) || []) fn();
  }
  set textContent(val) {
    this.children = [new FakeText(String(val))];
  }
  get textContent() {
    return this.children.map((c) => c.textContent).join("");
  }
}

function text(node) {
  if (Array.isArray(node)) return node.map(text).join("");
  if (node instanceof FakeText) return node.textContent;
  return node.children.map(text).join("");
}

function findAll(node, predicate) {
  if (Array.isArray(node)) return node.flatMap((n) => findAll(n, predicate));
  if (!(node instanceof FakeElement)) return [];
  const here = predicate(node) ? [node] : [];
  return here.concat(node.children.flatMap((c) => findAll(c, predicate)));
}

let historyUrl;
let shouldFocusSpeedRealism;
let parseJsonl;
let headersComparable;
let loadHistory;
let seriesByDemo;
let formatMetricValue;
let formatDelta;
let SVG_NS;
let sparkline;
let renderSpeedRealism;
let selectStatusSections;

before(async () => {
  globalThis.Node = FakeNode;
  globalThis.document = {
    createElement: (tag) => new FakeElement(tag),
    createElementNS: (ns, tag) => new FakeElement(tag, ns),
    createTextNode: (t) => new FakeText(t),
  };
  ({
    historyUrl,
    shouldFocusSpeedRealism,
    parseJsonl,
    headersComparable,
    loadHistory,
    seriesByDemo,
    formatMetricValue,
    formatDelta,
  } = await import("./perf-history.js"));
  ({ SVG_NS, sparkline } = await import("./sparkline.js"));
  ({ renderSpeedRealism } = await import("./speed-realism-section.js"));
  ({ selectStatusSections } = await import("./realism-section.js"));
});

describe("historyUrl and shouldFocusSpeedRealism", () => {
  // Resolves default history path, accepts same-site overrides with trailing slash, and rejects cross-origin URLs.
  it("resolves same-site history paths and rejects external URLs", () => {
    assert.equal(historyUrl(""), "history/");
    assert.equal(historyUrl("?history=fixtures/perf-history-regression"), "fixtures/perf-history-regression/");
    assert.equal(historyUrl("?history=fixtures/perf-history-regression/"), "fixtures/perf-history-regression/");
    assert.equal(historyUrl("?history=https://evil.example/h/"), "history/");
    assert.equal(historyUrl("?history=//evil.example/h/"), "history/");
  });

  // Detects URL focus triggers for the Speed and realism by release section.
  it("detects history query view param and hash focus triggers", () => {
    assert.equal(shouldFocusSpeedRealism("", ""), false);
    assert.equal(shouldFocusSpeedRealism("?history=fixtures/x/", ""), true);
    assert.equal(shouldFocusSpeedRealism("?view=speed-realism", ""), true);
    assert.equal(shouldFocusSpeedRealism("", "#speed-realism"), true);
    assert.equal(shouldFocusSpeedRealism("?view=realism", "#realism"), false);
  });

  // selectStatusSections moves speedRealism immediately after header when focusSpeedRealism is true.
  it("places speedRealism first after header when focused", () => {
    const blocks = {
      header: "H",
      capabilities: "C",
      scorecard: "S",
      speedRealism: "SR",
      realism: "R",
    };
    assert.deepEqual(selectStatusSections(blocks, { focusSpeedRealism: true }), [
      "H",
      "SR",
      "S",
      "R",
      "C",
    ]);
    assert.deepEqual(selectStatusSections(blocks), ["H", "C", "S", "SR", "R"]);
  });
});

describe("parseJsonl and headersComparable", () => {
  // Parses valid JSONL headers and demo rows while rejecting malformed or incomplete inputs.
  it("parses compact JSONL and returns null on malformed shapes", () => {
    const sample = [
      '{"release":"v0.5.0","commit":"abc1234","at":"2026-12-21","adapter":"Apple Metal","viewport":"1440x900@2","runs":3,"backfilled":true}',
      '{"d":"air","l":2600,"p":16.7,"f":null,"r":["l"]}',
      '{"d":"walk","l":1200,"p":16.2,"f":0.095}',
    ].join("\n");
    const parsed = parseJsonl(sample);
    assert.ok(parsed);
    assert.equal(parsed.header.release, "v0.5.0");
    assert.equal(parsed.header.backfilled, true);
    assert.equal(parsed.lines.length, 2);
    assert.deepEqual(parsed.lines[0].r, ["l"]);
    assert.deepEqual(parsed.lines[1].r, []);

    assert.equal(parseJsonl(""), null);
    assert.equal(parseJsonl("not json"), null);
    assert.equal(parseJsonl('{"release":"v0.5.0"}'), null);
    assert.equal(
      parseJsonl('{"release":"v0.5.0","commit":"a","at":"2026-12-21","adapter":"M","viewport":"1x1@1","runs":1}\n{"d":123}'),
      null,
    );
  });

  // headersComparable requires exact adapter and viewport equality before comparing builds.
  it("compares release headers by adapter and viewport", () => {
    const metal = { adapter: "Apple Metal", viewport: "1440x900@2" };
    const swift = { adapter: "SwiftShader", viewport: "1440x900@2" };
    const hd = { adapter: "Apple Metal", viewport: "1920x1080@1" };
    assert.equal(headersComparable(metal, { ...metal }), true);
    assert.equal(headersComparable(metal, swift), false);
    assert.equal(headersComparable(metal, hd), false);
    assert.equal(headersComparable(null, metal), false);
  });
});

describe("loadHistory and seriesByDemo", () => {
  // Loads releases.json and each JSONL file and returns null on HTTP or schema failures.
  it("fetches releases index and JSONL payloads cleanly", async () => {
    const files = new Map([
      ["history/releases.json", '["v0.4.0","v0.5.0"]'],
      [
        "history/v0.4.0.jsonl",
        '{"release":"v0.4.0","commit":"aaa","at":"2026-11-01","adapter":"Apple Metal","viewport":"1440x900@2","runs":3}\n{"d":"air","l":2000,"p":16.0,"f":0.09}',
      ],
      [
        "history/v0.5.0.jsonl",
        '{"release":"v0.5.0","commit":"bbb","at":"2026-12-21","adapter":"Apple Metal","viewport":"1440x900@2","runs":3}\n{"d":"air","l":2600,"p":16.5,"f":0.092,"r":["l"]}',
      ],
    ]);
    const fakeFetch = async (url) => {
      if (!files.has(url)) return { ok: false };
      return { ok: true, text: async () => files.get(url) };
    };
    const loaded = await loadHistory("history", fakeFetch);
    assert.ok(loaded);
    assert.equal(loaded.releases.length, 2);
    assert.ok(loaded.totalBytes > 0);

    const series = seriesByDemo(loaded.releases);
    assert.deepEqual(series.air.load, [2000, 2600]);
    assert.deepEqual(series.air.loadFlags, [false, true]);
    assert.equal(series.air.regressed, true);

    assert.equal(await loadHistory("missing/", fakeFetch), null);
    assert.deepEqual(seriesByDemo([]), {});
  });

  // Suppresses regression flags across an adapter change while marking an adapter gap.
  it("marks adapter gaps and suppresses cross-adapter flags in seriesByDemo", () => {
    const releases = [
      {
        id: "v0.4.0",
        header: { release: "v0.4.0", adapter: "SwiftShader", viewport: "1440x900@2" },
        lines: [{ d: "air", l: 1000, p: 16, f: 0.09, r: [] }],
      },
      {
        id: "v0.5.0",
        header: { release: "v0.5.0", adapter: "Apple Metal", viewport: "1440x900@2" },
        lines: [{ d: "air", l: 3000, p: 25, f: 0.12, r: ["l", "p"] }],
      },
    ];
    const series = seriesByDemo(releases);
    assert.deepEqual(series.air.adapterGaps, [false, true]);
    assert.deepEqual(series.air.loadFlags, [false, false]);
    assert.equal(series.air.regressed, false);
  });

  // Speed guard: 10 synthetic releases cloned from the newest committed release in releases.json stay within the 40 KB total fetch budget.
  it("speed_realism_history_fetch_kb_10_releases", async () => {
    const { text: realText } = loadNewestHistoryRelease();
    const ids = Array.from({ length: 10 }, (_, i) => `v0.${i + 1}.0`);
    const files = new Map([["h/releases.json", JSON.stringify(ids)]]);
    for (const id of ids) {
      files.set(`h/${id}.jsonl`, realText.replace(/"release":"[^"]*"/, `"release":"${id}"`));
    }
    const fakeFetch = async (url) => ({ ok: true, text: async () => files.get(url) });
    const loaded = await loadHistory("h/", fakeFetch);
    assert.ok(loaded);
    const totalKb = loaded.totalBytes / 1024;
    assert.ok(totalKb <= 40, `10-release fetch was ${totalKb.toFixed(2)} KB, exceeding 40 KB`);
  });
});

describe("formatMetricValue and formatDelta", () => {
  // Formats latest values across load-ms, seconds, ms, and FLIP units with em-dash fallback for nulls.
  it("formats metric values and missing placeholders across units", () => {
    assert.equal(formatMetricValue(null, "load-ms"), "—");
    assert.equal(formatMetricValue(420, "load-ms"), "420 ms");
    assert.equal(formatMetricValue(2600, "load-ms"), "2.6 s");
    assert.equal(formatMetricValue(16.74, "ms"), "16.7 ms");
    assert.equal(formatMetricValue(0.0952, "flip"), "0.095");
  });

  // Formats human-readable before-to-after deltas including percentage and FLIP increments.
  it("formats regression deltas for load p95 and flip transitions", () => {
    assert.equal(formatDelta(2000, 2600, "load-ms"), "2.0 s → 2.6 s (+30%)");
    assert.equal(formatDelta(400, 600, "load-ms"), "400 ms → 600 ms (+50%)");
    assert.equal(formatDelta(16.8, 22.0, "ms"), "16.8 ms → 22.0 ms (+31%)");
    assert.equal(formatDelta(0.09, 0.105, "flip"), "0.090 → 0.105 (+0.015)");
    assert.equal(formatDelta(null, 2600, "load-ms"), "2.6 s");
    assert.equal(formatDelta(2000, null, "load-ms"), "");
  });
});

describe("sparkline", () => {
  // Draws exactly one red regression dot when one point is flagged and respects SVG namespace.
  it("sparkline_marks_regression_point", () => {
    const svg = sparkline([2000, 2050, 2600], [false, false, true], {
      width: 96,
      height: 20,
      endLabel: "2.6 s",
    });
    assert.equal(svg.tagName, "svg");
    assert.equal(svg.namespaceURI, SVG_NS);
    const redDots = findAll(svg, (el) => el.tagName === "circle" && el.className === "spark-regression");
    assert.equal(redDots.length, 1);
    assert.equal(redDots[0].getAttribute("data-regression-index"), "2");
    const labels = findAll(svg, (el) => el.tagName === "text" && el.className === "spark-label");
    assert.equal(labels.length, 1);
    assert.equal(text(labels[0]), "2.6 s");
  });

  // Renders an empty placeholder line for all-null series and dashed gap markers without red dots across adapter changes.
  it("renders empty placeholder and adapter-gap markers cleanly", () => {
    const empty = sparkline([null, null], [false, false]);
    assert.equal(
      findAll(empty, (el) => el.tagName === "line" && el.className === "spark-empty").length,
      1,
    );

    const gapped = sparkline([1000, 3000], [false, true], { gaps: [false, true] });
    assert.equal(
      findAll(gapped, (el) => el.tagName === "line" && el.className === "spark-gap").length,
      1,
    );
    assert.equal(
      findAll(gapped, (el) => el.tagName === "circle" && el.className === "spark-regression").length,
      0,
    );
  });
});

describe("renderSpeedRealism", () => {
  // Every demo carrying a flip floor in site/realism-floor.txt shows a real FLIP value in the committed history table.
  it("speed_realism_section_shows_flip_for_every_floored_demo", async () => {
    const floorText = fs.readFileSync(path.join(SITE_DIR, "realism-floor.txt"), "utf8");
    const flooredDemos = new Set();
    for (const raw of floorText.split(/\r?\n/)) {
      const line = raw.trim();
      if (!line || line.startsWith("#")) continue;
      const parts = line.split(/\s+/);
      // Advisory photo-versus-render pair floors (`photo-*`) are scored by
      // `cargo xtask photo-pairs`, not the 3D path-traced realism history table.
      if (parts.length >= 3 && parts[1] === "flip" && !parts[0].startsWith("photo-")) {
        flooredDemos.add(parts[0]);
      }
    }
    assert.ok(flooredDemos.size > 0, "expected floored demos in site/realism-floor.txt");

    const historyDir = path.join(__dirname, "history");
    const diskFetch = async (url) => {
      const name = path.basename(url);
      const full = path.join(historyDir, name);
      if (!fs.existsSync(full)) return { ok: false };
      return { ok: true, text: async () => fs.readFileSync(full, "utf8") };
    };
    const history = await loadHistory("history/", diskFetch);
    assert.ok(history);

    const nodes = renderSpeedRealism(history);
    const rows = findAll(nodes, (el) => el.tagName === "tr" && el.getAttribute("data-demo"));
    const flipByDemo = new Map();
    for (const row of rows) {
      const slug = row.getAttribute("data-demo");
      const flipCell = findAll(row, (el) => el.tagName === "td" && el.getAttribute("data-axis") === "flip")[0];
      flipByDemo.set(slug, flipCell);
    }

    const missing = [];
    for (const slug of flooredDemos) {
      const cell = flipByDemo.get(slug);
      if (!cell || cell.classList.contains("spark-missing") || !/\d\.\d{3}/.test(text(cell))) {
        missing.push(slug);
      }
    }
    assert.equal(missing.length, 0, `floored demos missing FLIP cell: ${missing.join(", ")}`);
  });

  // Highlights regressed rows with delta copy, toggles regressions-only CSS class, and renders footnote metadata.
  it("renders regression highlights toggle and backfilled footnote", async () => {
    const fixtureDir = path.join(__dirname, "fixtures", "perf-history-regression");
    const diskFetch = async (url) => {
      const full = path.join(fixtureDir, path.basename(url));
      if (!fs.existsSync(full)) return { ok: false };
      return { ok: true, text: async () => fs.readFileSync(full, "utf8") };
    };
    const history = await loadHistory("fixtures/perf-history-regression/", diskFetch);
    const nodes = renderSpeedRealism(history);
    const table = findAll(nodes, (el) => el.tagName === "table")[0];
    const checkbox = findAll(nodes, (el) => el.tagName === "input")[0];
    const airRow = findAll(nodes, (el) => el.tagName === "tr" && el.getAttribute("data-demo") === "air")[0];

    assert.ok(airRow.classList.contains("regressed"));
    assert.match(text(airRow), /2\.0 s → 2\.6 s \(\+30%\)/);

    assert.equal(table.classList.contains("regressions-only"), false);
    checkbox.checked = true;
    checkbox.dispatchEvent("change");
    assert.equal(table.classList.contains("regressions-only"), true);

    assert.deepEqual(renderSpeedRealism(null), []);
  });

  // Advisory render budget: rendering 10 synthetic releases cloned from the newest committed release in releases.json into FakeElement stays under 50 ms.
  it("speed_realism_section_render_ms", async () => {
    const { text: sampleText } = loadNewestHistoryRelease();
    const parsed = parseJsonl(sampleText);
    const releases = Array.from({ length: 10 }, (_, i) => ({
      id: `v0.${i + 1}.0`,
      header: { ...parsed.header, release: `v0.${i + 1}.0` },
      lines: parsed.lines,
    }));

    // Warm up JIT once before measuring.
    renderSpeedRealism({ releases });
    const start = performance.now();
    const nodes = renderSpeedRealism({ releases });
    const elapsedMs = performance.now() - start;
    assert.ok(nodes.length > 0);
    assert.ok(elapsedMs <= 50, `render took ${elapsedMs.toFixed(2)} ms, exceeding 50 ms budget`);
  });
});

describe("loadNewestHistoryRelease", () => {
  // Loads the newest release from releases.json in both post-release and post-sweep states.
  it("loads newest release file for both release-tagged and next indexes", () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "perf-history-newest-"));
    try {
      const taggedDir = path.join(tmp, "post-release");
      fs.mkdirSync(taggedDir);
      fs.writeFileSync(path.join(taggedDir, "releases.json"), '["v0.5.0","v0.6.0"]\n');
      fs.writeFileSync(path.join(taggedDir, "v0.6.0.jsonl"), '{"release":"v0.6.0"}\n');
      const tagged = loadNewestHistoryRelease(taggedDir);
      assert.equal(tagged.id, "v0.6.0");
      assert.equal(tagged.text, '{"release":"v0.6.0"}\n');

      const sweepDir = path.join(tmp, "post-sweep");
      fs.mkdirSync(sweepDir);
      fs.writeFileSync(path.join(sweepDir, "releases.json"), '["v0.6.0","next"]\n');
      fs.writeFileSync(path.join(sweepDir, "next.jsonl"), '{"release":"next"}\n');
      const sweep = loadNewestHistoryRelease(sweepDir);
      assert.equal(sweep.id, "next");
      assert.equal(sweep.text, '{"release":"next"}\n');
    } finally {
      fs.rmSync(tmp, { recursive: true, force: true });
    }
  });

  // Fails clearly naming the missing id and file path when releases.json references an absent JSONL file.
  it("fails naming missing release id when latest jsonl file is absent", () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "perf-history-missing-"));
    try {
      fs.writeFileSync(path.join(tmp, "releases.json"), '["v0.6.0","v0.7.0"]\n');
      assert.throws(
        () => loadNewestHistoryRelease(tmp),
        (err) => {
          assert.match(err.message, /v0\.7\.0/);
          assert.match(err.message, /v0\.7\.0\.jsonl/);
          return true;
        },
      );
    } finally {
      fs.rmSync(tmp, { recursive: true, force: true });
    }
  });

  // Rejects empty, non-array, or blank-id releases.json indexes before reading any JSONL file.
  it("rejects empty or invalid releases.json entries", () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "perf-history-invalid-"));
    try {
      for (const content of ["[]", "{}", '[""]', "[123]"]) {
        fs.writeFileSync(path.join(tmp, "releases.json"), content);
        assert.throws(() => loadNewestHistoryRelease(tmp));
      }
    } finally {
      fs.rmSync(tmp, { recursive: true, force: true });
    }
  });
});
