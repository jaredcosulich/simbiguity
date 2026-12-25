import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { parseCliArgs } from "../../scripts/browser-bench/args.js";
import {
  buildSkippedDemoEntry,
  isWebGpuOnlyDemo,
  saveGalleryCapture,
} from "../../scripts/browser-bench/demo-health-gallery.js";
import {
  classifyGpuProbe,
  formatGpuProbeLabel,
  parseGpuProbeArgs,
  probeGpu,
  runGpuProbeCli,
} from "../../scripts/browser-bench/gpu-probe.js";
import { runHealthGallerySweep } from "../../scripts/browser-bench/health-gallery-runner.js";
import { decodePngRgba } from "../../scripts/browser-bench/png-decode.js";
import { downsampleRgba, encodePngRgba } from "../../scripts/browser-bench/png-encode.js";
import {
  buildDiffThumbnailRgba,
  buildPrGallery,
  compareHealth,
  escapeHtml,
  extractDemoList,
  parsePrGalleryArgs,
  pixelDiffFraction,
  renderGalleryHtml,
  renderSummaryMarkdown,
  resolveGpuHeader,
  summarizeGalleryCounts,
} from "../../scripts/browser-bench/pr-gallery.js";
import {
  buildGalleryFilterScript,
  escapeMarkdownCell,
  fmtBeforeAfterMs,
  fmtDiffPct,
  fmtMs,
  renderDemoCardHtml,
  renderScorecardPanelHtml,
  statusPillLabel,
} from "../../scripts/browser-bench/pr-gallery-template.js";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

function makeSolidRgba(width, height, r, g, b, a = 255) {
  const rgba = new Uint8Array(width * height * 4);
  for (let i = 0; i < width * height; i++) {
    rgba[i * 4] = r;
    rgba[i * 4 + 1] = g;
    rgba[i * 4 + 2] = b;
    rgba[i * 4 + 3] = a;
  }
  return rgba;
}

function makeHealthyDemo(slug, overrides = {}) {
  return {
    slug,
    title: slug,
    ready: true,
    status: "pass",
    loadMs: 420,
    interactionP95Ms: 16.7,
    picture: {
      frameCount: 2,
      blankFrameCount: 0,
      blackFrameCount: 0,
      frozenFrameCount: 0,
      uncapturedErrorCount: 0,
      ok: true,
    },
    brokenReadouts: [],
    issues: [],
    error: null,
    ...overrides,
  };
}

describe("classifyGpuProbe", () => {
  // Required acceptance test: classifies a recorded Apple Metal paravirtual WebGPU adapter as hardware.
  it("classify_gpu_probe_apple_metal_is_hardware", () => {
    const probe = {
      webgpu: {
        available: true,
        vendor: "apple",
        architecture: "common-3",
        device: "",
        description: "Apple Paravirtual device (Metal)",
        isFallbackAdapter: false,
      },
      webgl2: {
        available: true,
        unmaskedRenderer: "ANGLE (Apple, Apple Paravirtual device, OpenGL 4.1)",
      },
    };
    const outcome = classifyGpuProbe(probe);
    assert.equal(outcome, "hardware");
    assert.equal(outcome === "hardware" ? 1 : 0, 1);
    assert.match(formatGpuProbeLabel(probe, "hardware"), /Apple Paravirtual device.*hardware/);
  });

  // Required acceptance test: classifies SwiftShader or fallback WebGPU adapters with software WebGL2 as software.
  it("classify_gpu_probe_swiftshader_fallback_is_software", () => {
    const fallbackProbe = {
      webgpu: {
        available: true,
        vendor: "google",
        description: "Google SwiftShader",
        isFallbackAdapter: true,
      },
      webgl2: {
        available: true,
        unmaskedRenderer: "ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device))",
      },
    };
    const outcome = classifyGpuProbe(fallbackProbe);
    assert.equal(outcome, "software");
    assert.equal(outcome === "software" ? 1 : 0, 1);
    assert.equal(classifyGpuProbe({ webgpu: null, webgl2: null }), "software");
    assert.match(formatGpuProbeLabel(fallbackProbe, "software"), /software \/ not comparable/);
  });

  // Required acceptance test: classifies a null WebGPU adapter paired with hardware WebGL2 as webgl-only.
  it("classify_gpu_probe_null_adapter_real_webgl_is_webgl_only", () => {
    const probe = {
      webgpu: null,
      webgl2: {
        available: true,
        unmaskedRenderer: "ANGLE (Apple, Apple M2, OpenGL 4.1)",
      },
    };
    const outcome = classifyGpuProbe(probe);
    assert.equal(outcome, "webgl-only");
    assert.equal(outcome === "webgl-only" ? 1 : 0, 1);
    assert.match(formatGpuProbeLabel(probe, "webgl-only"), /webgl-only/);
  });
});

describe("probeGpu and gpu-probe CLI", () => {
  // Verifies parseGpuProbeArgs parses flags and rejects missing or unknown arguments.
  it("parseGpuProbeArgs parses out and headed flags and rejects errors", () => {
    assert.deepEqual(parseGpuProbeArgs(["--out", "gallery/gpu-probe.json", "--headed"]), {
      out: "gallery/gpu-probe.json",
      headed: true,
    });
    assert.throws(() => parseGpuProbeArgs(["--out"]), /requires a file path/);
    assert.throws(() => parseGpuProbeArgs(["--bogus"]), /unknown argument/);
  });

  // Verifies probeGpu and runGpuProbeCli collect mock browser info and write schema-v1 JSON.
  it("probeGpu and runGpuProbeCli record adapter payload to disk", async () => {
    let closed = false;
    const mockBrowser = {
      version: () => "131.0.0.0",
      async newPage() {
        return {
          async goto(url) {
            assert.equal(url, "about:blank");
          },
          async evaluate() {
            return {
              webgpu: {
                available: true,
                vendor: "apple",
                architecture: "metal-3",
                device: "",
                description: "Apple Paravirtual device",
                isFallbackAdapter: false,
              },
              webgl2: { available: true, unmaskedRenderer: "Apple Paravirtual device" },
            };
          },
          async close() {
            closed = true;
          },
        };
      },
      async close() {},
    };

    const direct = await probeGpu(mockBrowser);
    assert.equal(direct.webgpu.vendor, "apple");
    assert.equal(closed, true);

    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "gpu-probe-test-"));
    try {
      const payload = await runGpuProbeCli(["--out", "out/gpu-probe.json"], tmpDir, {
        loadPlaywrightFn: () => ({
          chromium: { launch: async () => mockBrowser },
        }),
      });
      assert.equal(payload.mode, "hardware");
      const written = JSON.parse(fs.readFileSync(path.join(tmpDir, "out/gpu-probe.json"), "utf8"));
      assert.equal(written.mode, "hardware");
      assert.equal(written.browser, "Chrome 131.0.0.0");
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });
});

describe("compareHealth", () => {
  // Required acceptance test: flags a demo that was healthy on main and turned blank in the PR as new-failure.
  it("compare_health_flags_new_blank_demo", () => {
    const before = { demos: [makeHealthyDemo("pendulum"), makeHealthyDemo("circuit-lab")] };
    const after = {
      demos: [
        makeHealthyDemo("pendulum"),
        makeHealthyDemo("circuit-lab", {
          status: "fail",
          picture: { frameCount: 2, blankFrameCount: 1, blackFrameCount: 0, frozenFrameCount: 0, uncapturedErrorCount: 0, ok: false },
          issues: ["1 blank frame(s)"],
        }),
      ],
    };
    const rows = compareHealth(before, after);
    const newFailures = rows.filter((r) => r.status === "new-failure");
    assert.equal(newFailures.length, 1);
    assert.equal(newFailures[0].slug, "circuit-lab");
    assert.equal(rows[0].slug, "circuit-lab");
  });

  // Required acceptance test: ignores runner timing noise below the 1.5x and +4 ms threshold.
  it("compare_health_ignores_runner_noise", () => {
    const before = { demos: [makeHealthyDemo("cloth", { interactionP95Ms: 16.7 })] };
    const after = { demos: [makeHealthyDemo("cloth", { interactionP95Ms: 19.0 })] };
    const rows = compareHealth(before, after);
    assert.equal(rows.filter((r) => r.status === "slower").length, 0);
    assert.equal(rows[0].status, "unchanged");
  });

  // Required acceptance test: flags an interaction p95 that doubled from 16.7 ms to 33.4 ms as slower.
  it("compare_health_flags_doubled_interaction_p95", () => {
    const before = { demos: [makeHealthyDemo("cloth", { interactionP95Ms: 16.7 })] };
    const after = { demos: [makeHealthyDemo("cloth", { interactionP95Ms: 33.4 })] };
    const rows = compareHealth(before, after);
    assert.equal(rows.filter((r) => r.status === "slower").length, 1);
    assert.equal(rows[0].status, "slower");
    assert.equal(rows[0].p95Ratio, 2);
  });

  // Verifies fixed, faster, new-demo, skipped, software diagnostic suppression, and count summaries.
  it("compareHealth handles fixed faster skipped new-demo and software mode", () => {
    const before = {
      demos: [
        makeHealthyDemo("a-fixed", { status: "fail", error: "boom" }),
        makeHealthyDemo("b-faster", { interactionP95Ms: 30.0 }),
        makeHealthyDemo("c-slow", { interactionP95Ms: 16.7 }),
      ],
    };
    const after = {
      demos: [
        makeHealthyDemo("a-fixed"),
        makeHealthyDemo("b-faster", { interactionP95Ms: 16.0 }),
        makeHealthyDemo("c-slow", { interactionP95Ms: 34.0 }),
        makeHealthyDemo("d-new"),
        makeHealthyDemo("e-skip", { status: "skipped", skipped: true, skipReason: "skipped: no adapter" }),
      ],
    };
    const rows = compareHealth(before, after);
    const bySlug = new Map(rows.map((r) => [r.slug, r.status]));
    assert.equal(bySlug.get("a-fixed"), "fixed");
    assert.equal(bySlug.get("b-faster"), "faster");
    assert.equal(bySlug.get("c-slow"), "slower");
    assert.equal(bySlug.get("d-new"), "new-demo");
    assert.equal(bySlug.get("e-skip"), "skipped");

    const counts = summarizeGalleryCounts(rows);
    assert.equal(counts.total, 5);
    assert.equal(counts.slower, 1);
    assert.equal(counts.fixed, 1);
    assert.equal(counts.faster, 1);
    assert.equal(counts.newDemos, 1);
    assert.equal(counts.skipped, 1);
    assert.equal(counts.healthy, 4);

    const swRows = compareHealth(before, after, { gpuMode: "software" });
    assert.equal(swRows.find((r) => r.slug === "c-slow").status, "unchanged");
    assert.equal(swRows[0].diagnosticTiming, true);

    assert.deepEqual(extractDemoList(null), []);
    assert.equal(extractDemoList(after).length, 5);
  });

  // Target acceptance test: clean before and after health sweeps report 0 new failures.
  it("gpu_gallery_demos_new_failures", () => {
    const before = { demos: [makeHealthyDemo("flagship-room"), makeHealthyDemo("pendulum")] };
    const after = { demos: [makeHealthyDemo("flagship-room"), makeHealthyDemo("pendulum")] };
    const counts = summarizeGalleryCounts(compareHealth(before, after));
    assert.equal(counts.newFailures, 0);
  });
});

describe("pixelDiffFraction and PNG encoding", () => {
  // Required acceptance test: returns 0 pixel diff fraction for identical RGBA buffers.
  it("pixel_diff_fraction_of_identical_frames", () => {
    const a = makeSolidRgba(8, 8, 90, 140, 200);
    const b = new Uint8Array(a);
    assert.equal(pixelDiffFraction(a, b), 0);
  });

  // Verifies pixelDiffFraction, buildDiffThumbnailRgba, encodePngRgba, and downsampleRgba on varied frames.
  it("pixelDiffFraction diff thumbnail and PNG encode round-trip cleanly", () => {
    const a = makeSolidRgba(8, 8, 40, 40, 40);
    const b = makeSolidRgba(8, 8, 40, 40, 40);
    for (let i = 0; i < 16; i++) {
      b[i * 4] = 240;
      b[i * 4 + 1] = 240;
      b[i * 4 + 2] = 240;
    }
    assert.equal(pixelDiffFraction(a, b), 0.25);
    assert.equal(pixelDiffFraction(a, null), 1);
    assert.equal(pixelDiffFraction(new Uint8Array(0), new Uint8Array(0)), 0);

    const diffRgba = buildDiffThumbnailRgba(a, b, 8, 8);
    assert.equal(diffRgba.length, 8 * 8 * 4);
    assert.ok(diffRgba[0] > 180, "changed pixel highlights bright red");
    assert.equal(diffRgba[63 * 4], diffRgba[63 * 4 + 1], "unchanged pixel is dimmed grayscale");

    const png = encodePngRgba(diffRgba, 8, 8);
    const decoded = decodePngRgba(png);
    assert.equal(decoded.width, 8);
    assert.equal(decoded.height, 8);
    assert.deepEqual(decoded.rgba, diffRgba);

    const down = downsampleRgba(b, 8, 8, 4, 4);
    assert.equal(down.length, 4 * 4 * 4);
  });
});

describe("renderGalleryHtml and renderSummaryMarkdown", () => {
  // Required acceptance test: escapes untrusted angle brackets from readout text in rendered gallery HTML.
  it("gallery_html_escapes_readout_text", () => {
    const before = { demos: [makeHealthyDemo("circuit-lab")] };
    const after = {
      demos: [
        makeHealthyDemo("circuit-lab", {
          status: "fail",
          brokenReadouts: [{ selector: "#r-out", token: "NaN", snippet: "<img src=x onerror=alert(1)> NaN" }],
          issues: ["broken readout (<script>alert(1)</script> NaN)"],
        }),
      ],
    };
    const rows = compareHealth(before, after);
    const html = renderGalleryHtml(rows, {
      hasBaseline: true,
      gpuMode: "hardware",
      gpuLabel: "Apple Paravirtual device (Metal), hardware",
    });
    const unescapedCount = (html.match(/<script>alert|<img src=x onerror/g) || []).length;
    assert.equal(unescapedCount, 0);
    assert.ok(html.includes("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert.ok(html.includes("&lt;img src=x onerror=alert(1)&gt;"));
  });

  // Verifies HTML and Markdown outputs across baseline, no-baseline, fork-software, and helper formatters.
  it("renderGalleryHtml renderSummaryMarkdown and template helpers cover all modes", () => {
    assert.equal(escapeHtml(`a&b<"'>`), "a&amp;b&lt;&quot;&#39;&gt;");
    assert.equal(escapeMarkdownCell("a | <b>\nc"), "a \\| &lt;b&gt; c");
    assert.equal(fmtMs(12.34), "12.3 ms");
    assert.equal(fmtMs(null), "—");
    assert.equal(fmtBeforeAfterMs(10, 20, { ratio: 2 }), "10.0 ms → 20.0 ms (2.00×)");
    assert.equal(fmtBeforeAfterMs(10, 20, { diagnostic: true }), "10.0 ms → 20.0 ms (diagnostic)");
    assert.equal(fmtDiffPct(0.125), "12.5%");
    assert.equal(statusPillLabel("new-failure"), "New failure");
    assert.equal(statusPillLabel("unchanged"), "Unchanged");
    assert.match(resolveGpuHeader({ gpuMode: "software" }), /software \/ not comparable/);
    assert.match(resolveGpuHeader({ gpuMode: "webgl-only" }), /webgl-only/);

    const rows = compareHealth(null, { demos: [makeHealthyDemo("flagship-room")] });
    const noBaseHtml = renderGalleryHtml(rows, { hasBaseline: false, gpuMode: "hardware" });
    assert.ok(noBaseHtml.includes("after only — no baseline"));
    assert.ok(renderDemoCardHtml(rows[0], false).includes("after only, no baseline"));
    assert.ok(buildGalleryFilterScript().includes("filter-btn"));

    const scHtml = renderScorecardPanelHtml({
      gpuMode: "software",
      afterScorecard: {
        axes: {
          load: { timeToFirstPictureMs: 500, timeToReadyMs: 800 },
          usability: { walkFrameP50Ms: 25, walkFrameP95Ms: 42 },
          picture: { blackFrameCount: 0, frozenFrameCount: 0, sharpnessRatio: 0.9 },
        },
      },
    });
    assert.ok(scHtml.includes("diagnostic / not comparable"));

    const md = renderSummaryMarkdown(rows, {
      hasBaseline: false,
      gpuMode: "software",
      artifactUrl: "https://example.invalid/runs/1#artifacts",
      screenshotMb: 11.4,
    });
    assert.ok(md.includes("<!-- simbiguity-gpu-gallery -->"));
    assert.ok(md.includes("after only — no baseline"));
    assert.ok(md.includes("software / not comparable"));
    assert.ok(md.includes("https://example.invalid/runs/1#artifacts"));
  });
});

describe("buildPrGallery demo-health-gallery and runner wiring", () => {
  // Verifies buildPrGallery generates diff PNGs, index.html, and summary.md end-to-end on disk.
  it("buildPrGallery writes diff PNG index.html and summary.md and parsePrGalleryArgs validates flags", () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "pr-gallery-build-"));
    try {
      fs.mkdirSync(path.join(tmpDir, "before/thumbs"), { recursive: true });
      fs.mkdirSync(path.join(tmpDir, "after/thumbs"), { recursive: true });
      fs.writeFileSync(
        path.join(tmpDir, "before/health.json"),
        JSON.stringify({ commit: "1111111", demos: [makeHealthyDemo("pendulum")] }),
      );
      fs.writeFileSync(
        path.join(tmpDir, "after/health.json"),
        JSON.stringify({ commit: "2222222", demos: [makeHealthyDemo("pendulum", { interactionP95Ms: 36.0 })] }),
      );
      const aPng = encodePngRgba(makeSolidRgba(8, 8, 30, 30, 30), 8, 8);
      const bPng = encodePngRgba(makeSolidRgba(8, 8, 220, 220, 220), 8, 8);
      fs.writeFileSync(path.join(tmpDir, "before/thumbs/pendulum.png"), aPng);
      fs.writeFileSync(path.join(tmpDir, "after/thumbs/pendulum.png"), bPng);

      const res = buildPrGallery(tmpDir, { prNumber: "42", artifactUrl: "https://example.invalid/art" });
      assert.equal(res.counts.slower, 1);
      assert.ok(fs.existsSync(path.join(tmpDir, "diff/pendulum.png")));
      assert.ok(fs.existsSync(res.htmlPath));
      assert.ok(fs.existsSync(res.summaryPath));

      assert.throws(() => buildPrGallery(path.join(tmpDir, "missing")), /Missing after health report/);
      const parsed = parsePrGalleryArgs(["--gallery", tmpDir, "--is-fork", "--pr-number", "42"]);
      assert.equal(parsed.isFork, true);
      assert.equal(parsed.prNumber, "42");
      assert.throws(() => parsePrGalleryArgs([]), /--gallery <dir> is required/);
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });

  // Verifies parseCliArgs, isWebGpuOnlyDemo, buildSkippedDemoEntry, saveGalleryCapture, and runHealthGallerySweep.
  it("CLI args demo-health-gallery helpers and runHealthGallerySweep wire modes properly", async () => {
    const parsed = parseCliArgs(["--health-gallery", "gallery", "--gpu-mode", "webgl-only"]);
    assert.equal(parsed.healthGallery, "gallery");
    assert.equal(parsed.gpuMode, "webgl-only");
    assert.throws(() => parseCliArgs(["--gpu-mode", "invalid"]), /hardware, webgl-only, or software/);

    assert.equal(isWebGpuOnlyDemo({ slug: "custom", webgpuOnly: true }), true);
    assert.equal(isWebGpuOnlyDemo({ slug: "custom2", renderer: "webgpu" }), true);
    assert.equal(isWebGpuOnlyDemo({ slug: "flagship-room" }, REPO_ROOT), false);
    assert.equal(isWebGpuOnlyDemo({ slug: "pendulum" }, REPO_ROOT), false);

    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "health-gallery-runner-"));
    try {
      const wgHtmlDir = path.join(tmpDir, "site/demos/wg-only");
      fs.mkdirSync(wgHtmlDir, { recursive: true });
      fs.writeFileSync(
        path.join(wgHtmlDir, "index.html"),
        '<script type="application/json" id="simbiguity-early">{"executor":"webgpu"}</script>',
      );
      assert.equal(isWebGpuOnlyDemo({ slug: "wg-only" }, tmpDir), true);

      const skipped = buildSkippedDemoEntry({ slug: "flagship-room", title: "Room" }, "skipped: no adapter", { ok: false });
      assert.equal(skipped.skipped, true);
      assert.equal(skipped.skipReason, "skipped: no adapter");
      const samplePng = encodePngRgba(makeSolidRgba(16, 10, 120, 160, 200), 16, 10);
      await saveGalleryCapture(
        {
          async screenshot({ path: outPath }) {
            fs.writeFileSync(outPath, "jpeg-bytes");
          },
        },
        "pendulum",
        path.join(tmpDir, "shot"),
        samplePng,
      );
      assert.ok(fs.existsSync(path.join(tmpDir, "shot/pendulum.jpg")));
      assert.ok(fs.existsSync(path.join(tmpDir, "shot/thumbs/pendulum.png")));

      const webglRun = await runHealthGallerySweep(
        { healthGallery: "g-webgl", gpuMode: "webgl-only", demos: [], walkSeconds: 0 },
        tmpDir,
        {
          runDemoHealthSweepFn: async () => ({ demos: [] }),
          runFlagshipWalkBenchFn: async (walkOpts) => {
            if (walkOpts.allowSoftwareWalk) throw new Error("unexpected software walk");
            throw new Error("no webgpu adapter");
          },
        },
      );
      assert.equal(webglRun.scorecard.skipped, true);
      assert.equal(webglRun.allowSoftwareWalk, false);

      const swRun = await runHealthGallerySweep(
        { healthGallery: "g-sw", gpuMode: "software", demos: [], walkSeconds: 0 },
        tmpDir,
        {
          runDemoHealthSweepFn: async () => ({ demos: [] }),
          runFlagshipWalkBenchFn: async (walkOpts) => ({
            demo: "flagship-room",
            diagnostic: walkOpts.allowSoftwareWalk,
          }),
        },
      );
      assert.equal(swRun.scorecard.diagnostic, true);
      assert.equal(swRun.allowSoftwareWalk, true);
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });
});
