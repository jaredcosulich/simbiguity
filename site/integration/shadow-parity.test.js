import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import {
  SHADER_MUTATIONS,
  buildParityVariants,
  mutateAverageDepth,
  mutateBrokenFloor,
  mutateFlippedRotation,
  mutateFrozenFrame,
  mutateNearest,
  mutateShiftedPoissonTap,
} from "../../scripts/shader-parity/mutations.js";
import {
  SWIFTSHADER_ARGS,
  buildCdpChromeArgs,
  evaluateWithCdp,
  evaluateWithPlaywright,
  findChromeBinary,
  isCiOrRequired,
  loadPlaywright,
  removeProfileDir,
  resolveWebGL2Backend,
  runInWebGL2Browser,
  terminateChildProcess,
} from "../../scripts/shader-parity/webgl2-harness.js";
import {
  launchAndRenderCascadeSelection,
  renderCascadeSelectionInPage,
  summarizeCascadeProbes,
} from "../../scripts/shader-parity/cascade-runner.js";
import {
  buildShadowMaps,
  buildShadowSceneGeometry,
  launchAndRenderShadowVariants,
  renderShadowVariantsInPage,
} from "../../scripts/shader-parity/webgl2-runner.js";
import {
  loadRustShadowCascadesRef,
  loadRustShadowFilterRef,
  measureInteriorParity,
  measureInteriorPassDiff,
  runCascadeParityInBrowser,
  runShadowParityInBrowser,
  summarizeVariantParity,
} from "../../scripts/shader-parity/shadow-filter.js";

const REPO_ROOT = path.resolve(new URL("../..", import.meta.url).pathname);
const SHADER_PARITY_DIR = path.join(REPO_ROOT, "scripts/shader-parity");
const PBR_FRAG_PATH = path.join(REPO_ROOT, "site/js/shaders/pbr.frag");
const CI_WORKFLOW_PATH = path.join(REPO_ROOT, ".github/workflows/ci.yml");
const CHECK_ALL_PATH = path.join(REPO_ROOT, "scripts/check-all.sh");
const PARITY_TOLERANCE = 1e-3;

let cachedShadowRunPromise = null;

/** Lazily loads the Rust reference and runs all `pbr.frag` variants once per test process. */
function getSharedShadowParityRun() {
  if (!cachedShadowRunPromise) {
    const baseFrag = fs.readFileSync(PBR_FRAG_PATH, "utf8");
    const variants = buildParityVariants(baseFrag);
    cachedShadowRunPromise = runShadowParityInBrowser({
      repoRoot: REPO_ROOT,
      variants,
      mapSize: 64,
      edgeAngleDeg: 30,
      requireBrowser: isCiOrRequired(),
    });
  }
  return cachedShadowRunPromise;
}

describe("shader-parity harness and runner helpers", () => {
  // Verifies terminateChildProcess stops the whole browser process group: a helper the main process started (like Chrome's GPU process) must not outlive it and keep writing the profile.
  it("terminates a detached browser together with the helpers it started", async () => {
    const child = spawn("sh", ["-c", "sleep 30 & echo $!; wait"], {
      stdio: ["ignore", "pipe", "ignore"],
      detached: true,
    });
    const helperPid = await new Promise((resolve) => {
      child.stdout.once("data", (buf) => resolve(Number(String(buf).trim())));
    });
    assert.ok(helperPid > 0);
    await terminateChildProcess(child, 500);
    const deadline = Date.now() + 3000;
    let helperAlive = true;
    while (helperAlive && Date.now() < deadline) {
      try {
        process.kill(helperPid, 0);
        await new Promise((r) => setTimeout(r, 50));
      } catch {
        helperAlive = false;
      }
    }
    assert.equal(helperAlive, false, "the helper process outlived the browser");
  });

  // Verifies removeProfileDir deletes a temp profile, and that a profile it cannot delete is reported (false) rather than thrown, so cleanup never fails a parity check.
  it("removes a browser profile and reports, not throws, when it cannot", () => {
    const base = fs.mkdtempSync(path.join(os.tmpdir(), "simbiguity-profile-test-"));
    const profile = path.join(base, "profile");
    fs.mkdirSync(path.join(profile, "Default"), { recursive: true });
    fs.writeFileSync(path.join(profile, "Default", "Preferences"), "{}");
    assert.equal(removeProfileDir(profile), true);
    assert.equal(fs.existsSync(profile), false);

    const locked = path.join(base, "locked");
    fs.mkdirSync(path.join(locked, "Default"), { recursive: true });
    fs.writeFileSync(path.join(locked, "Default", "Cookies"), "x");
    fs.chmodSync(path.join(locked, "Default"), 0o555);
    try {
      const runningAsRoot = typeof process.getuid === "function" && process.getuid() === 0;
      if (!runningAsRoot) assert.equal(removeProfileDir(locked), false);
    } finally {
      fs.chmodSync(path.join(locked, "Default"), 0o755);
      fs.rmSync(base, { recursive: true, force: true });
    }
  });

  // Detects CI and explicit required-mode env flags cleanly.
  it("recognizes CI and required-parity environment flags", () => {
    assert.equal(isCiOrRequired({}), false);
    assert.equal(isCiOrRequired({ CI: "false" }), false);
    assert.equal(isCiOrRequired({ CI: "true" }), true);
    assert.equal(isCiOrRequired({ CI: "1" }), true);
    assert.equal(isCiOrRequired({ SHADOW_PARITY_REQUIRED: "1" }), true);
    assert.equal(isCiOrRequired({ SHADOW_PARITY_REQUIRED: "true" }), true);
    assert.ok(SWIFTSHADER_ARGS.includes("--use-angle=swiftshader"));
    assert.ok(SWIFTSHADER_ARGS.includes("--enable-unsafe-swiftshader"));
  });

  // Builds proper headless CDP Chrome flags for both regular Chromium and headless_shell binaries.
  it("builds CDP Chrome arguments for full chrome and headless_shell", () => {
    const fullArgs = buildCdpChromeArgs("/usr/bin/google-chrome", "/tmp/u1");
    assert.equal(fullArgs[0], "--headless=new");
    assert.ok(fullArgs.includes("--use-angle=swiftshader"));
    assert.ok(fullArgs.includes("--user-data-dir=/tmp/u1"));
    assert.equal(fullArgs[fullArgs.length - 1], "about:blank");

    const shellArgs = buildCdpChromeArgs("/cache/chrome-linux/headless_shell", "/tmp/u2");
    assert.equal(shellArgs[0], "--headless");
  });

  // Resolves auto backend precedence: explicit Chrome path first, then Playwright, then discovered Chrome, else unavailable.
  it("resolves WebGL2 backend precedence cleanly without launching a browser", () => {
    const fakePw = { chromium: {} };
    const explicit = resolveWebGL2Backend({
      backend: "auto",
      env: { CHROME_PATH: "/fake/chrome" },
      fileExists: (p) => p === "/fake/chrome",
      playwrightLoader: () => fakePw,
      findChrome: () => "/other/chrome",
    });
    assert.deepEqual(explicit, { available: true, backend: "cdp", chromePath: "/fake/chrome" });

    const viaPw = resolveWebGL2Backend({
      backend: "auto",
      env: {},
      fileExists: () => false,
      playwrightLoader: () => fakePw,
      findChrome: () => "/other/chrome",
    });
    assert.deepEqual(viaPw, { available: true, backend: "playwright", pw: fakePw });

    const discovered = resolveWebGL2Backend({
      backend: "auto",
      env: {},
      fileExists: () => false,
      playwrightLoader: () => null,
      findChrome: () => "/usr/bin/chromium",
    });
    assert.deepEqual(discovered, { available: true, backend: "cdp", chromePath: "/usr/bin/chromium" });

    const none = resolveWebGL2Backend({
      backend: "auto",
      env: {},
      fileExists: () => false,
      playwrightLoader: () => null,
      findChrome: () => null,
    });
    assert.equal(none.available, false);
    assert.throws(() => resolveWebGL2Backend({ backend: "bogus" }), RangeError);
  });

  // Summarizes raw cascade probe GPU radiances into visibility ratios and uniquely shadowed cascade indices.
  it("summarizes cascade probe readings and detects ambiguous or unlit results", () => {
    const probes = [
      { expectedCascade: 0 },
      { expectedCascade: 1 },
      { expectedCascade: 2 },
    ];
    const summary = summarizeCascadeProbes(
      {
        air: [
          { allLit: 10, quadrantRadiances: [0.0, 10, 10] },
          { allLit: 10, quadrantRadiances: [10, 0.0, 10] },
          { allLit: 10, quadrantRadiances: [10, 10, 0.0] },
        ],
        motes: [
          { allLit: 5, quadrantRadiances: [0.0, 0.0, 5] },
          { allLit: 0, quadrantRadiances: [0, 0, 0] },
          { allLit: 5, quadrantRadiances: [5, 5, 0.0] },
        ],
      },
      probes,
    );
    assert.deepEqual(
      summary.air.map((p) => p.selectedCascade),
      [0, 1, 2],
    );
    assert.equal(summary.motes[0].selectedCascade, -1);
    assert.equal(summary.motes[1].selectedCascade, -1);
    assert.equal(summary.motes[2].selectedCascade, 2);
  });

  // Validates harness backend selection and throws when requireBrowser is set with a missing binary.
  it("rejects unknown backends and throws when required browser is absent", async () => {
    await assert.rejects(
      () => runInWebGL2Browser(() => 1, null, { backend: "invalid" }),
      RangeError,
    );
    await assert.rejects(
      () =>
        runInWebGL2Browser(() => 1, null, {
          backend: "cdp",
          chromePath: "/nonexistent/simbiguity-chrome-binary",
          requireBrowser: true,
        }),
      Error,
    );
    const missing = await runInWebGL2Browser(() => 1, null, {
      backend: "cdp",
      chromePath: "/nonexistent/simbiguity-chrome-binary",
      requireBrowser: false,
    }).catch((err) => ({ threw: err.message }));
    assert.ok(missing.threw || missing.available === false);

    // Directly verify evaluateWithCdp rejects missing binaries and evaluateWithPlaywright closes its browser.
    await assert.rejects(
      () => evaluateWithCdp("/nonexistent/simbiguity-chrome-binary", () => 1, null),
      /binary not found/,
    );
    let closed = false;
    const mockPw = {
      chromium: {
        launch: async () => ({
          newPage: async () => ({ evaluate: async (fn, a) => fn(a) }),
          close: async () => {
            closed = true;
          },
        }),
      },
    };
    assert.equal(await evaluateWithPlaywright(mockPw, (v) => v * 2, 21), 42);
    assert.equal(closed, true);

    // Directly verify launchAndRenderCascadeSelection propagates missing-binary errors cleanly.
    await assert.rejects(
      () =>
        launchAndRenderCascadeSelection({
          repoRoot: "/nonexistent",
          fullscreenVertSrc: "",
          airFragSrc: "",
          instancedVertSrc: "",
          motesFragSrc: "",
          cascadeRef: {
            atlasSize: 64,
            quadrantSize: 32,
            far: 1e30,
            sunDir: [0, 1, 0],
            splits: [1, 2, 3],
            texels: [1, 2, 3],
            matrices: [[], [], []],
            probes: [],
          },
          backend: "cdp",
          chromePath: "/nonexistent/simbiguity-chrome-binary",
          requireBrowser: false,
        }),
      /binary not found/,
    );
  });

  // Measures exact zero error on matching readbacks, flags mismatched grids, and rejects zero denominators or non-finite refs.
  it("measures interior parity and pass diffs accurately", () => {
    const size = 16;
    const count = size * size;
    const refGrid = Array.from({ length: count }, (_, i) => (i % 2 === 0 ? 0.25 : 0.75));
    const unlit = new Array(count).fill(2.5);
    const matching = refGrid.map((v) => v * 2.5);
    const shifted = refGrid.map((v) => (v + 0.1) * 2.5);

    const ok = measureInteriorParity(matching, unlit, refGrid, { size, margin: 4 });
    assert.equal(ok.count, 8 * 8);
    assert.ok(ok.maxErr < 1e-12);
    assert.ok(ok.meanErr < 1e-12);

    const broken = measureInteriorParity(shifted, unlit, refGrid, { size, margin: 4 });
    assert.ok(Math.abs(broken.maxErr - 0.1) < 1e-12);
    assert.ok(Math.abs(measureInteriorPassDiff(shifted, matching, unlit, { size, margin: 4 }) - 0.1) < 1e-12);

    const onesGpu = unlit.slice();
    const skipped = measureInteriorParity(onesGpu, unlit, refGrid, {
      size,
      margin: 4,
      skipGpuOne: true,
    });
    assert.equal(skipped.count, 0);

    assert.deepEqual(measureInteriorParity(matching, unlit, refGrid, { size: 8, margin: 4 }), {
      maxErr: 0,
      meanErr: 0,
      count: 0,
    });
    assert.equal(measureInteriorPassDiff(matching, matching, unlit, { size: 8, margin: 4 }), 0);

    const zeroDenom = unlit.slice();
    zeroDenom[4 * size + 4] = 0;
    assert.throws(
      () => measureInteriorParity(matching, zeroDenom, refGrid, { size, margin: 4 }),
      RangeError,
    );
    assert.throws(
      () => measureInteriorPassDiff(matching, matching, zeroDenom, { size, margin: 4 }),
      RangeError,
    );

    const badRef = refGrid.slice();
    badRef[4 * size + 4] = Number.NaN;
    assert.throws(
      () => measureInteriorParity(matching, unlit, badRef, { size, margin: 4 }),
      RangeError,
    );
  });

  // Applies every in-memory mutation cleanly to unmodified pbr.frag and throws when targets are missing.
  it("mutates pbr frag in memory and rejects missing anchors", () => {
    const src = fs.readFileSync(PBR_FRAG_PATH, "utf8");
    assert.ok(mutateNearest(src).includes("ivec2 tc = clamp"));
    assert.ok(mutateAverageDepth(src).includes("mix(mix(d00, d10, f.x), mix(d01, d11, f.x), f.y) < refDist"));
    assert.ok(mutateBrokenFloor(src).includes("const float MIN_FILTER_TEXELS = 0.5;"));
    assert.ok(mutateFlippedRotation(src).includes("mat2(cos(ang), -sin(ang), sin(ang), cos(ang))"));
    assert.ok(!mutateFrozenFrame(src).includes("mod(u_shadowFrame, 16.0)"));
    assert.ok(mutateShiftedPoissonTap(src).includes("vec2( 0.800000,  0.500000)"));

    for (const mutator of Object.values(SHADER_MUTATIONS)) {
      assert.throws(() => mutator("// empty shader without anchors"), Error);
    }

    const variants = buildParityVariants(src);
    assert.equal(variants.baseline, src);
    assert.deepEqual(Object.keys(variants), ["baseline", ...Object.keys(SHADER_MUTATIONS)]);
    assert.throws(() => buildParityVariants(src, ["nonexistent"]), RangeError);
  });

  // Builds receiver geometry, shadow maps from Rust reference payloads, and multi-variant summaries cleanly.
  it("builds scene geometry, shadow maps, and variant summaries", () => {
    const geo = buildShadowSceneGeometry(64);
    assert.equal(geo.verts.length, 6 * 12);
    assert.equal(geo.orthoMat.length, 16);
    assert.equal(geo.identity.length, 16);
    assert.equal(geo.yPlane, -4.0);
    assert.equal(geo.refDist, 2.0);
    assert.throws(() => buildShadowSceneGeometry(0), RangeError);
    assert.throws(() => buildShadowSceneGeometry(12.5), RangeError);

    const smallRef = loadRustShadowFilterRef(REPO_ROOT, { size: 16 });
    const maps = buildShadowMaps(smallRef);
    assert.equal(maps.edgeMap.length, 16 * 16);
    assert.equal(maps.allLitMap[0], Math.fround(smallRef.far));
    assert.equal(maps.allDarkMap[0], 1.0);
    assert.throws(() => buildShadowMaps(null), RangeError);
    assert.throws(() => buildShadowMaps({ size: 4, maps: { edge: [], allDark: [] } }), RangeError);

    const unlit = new Array(16 * 16).fill(1.0);
    const rendered = {
      baseline: {
        unlit,
        soft0: smallRef.grids.soft["0"],
        soft7: smallRef.grids.soft["7"],
        soft16: smallRef.grids.soft["16"],
        sunHard: smallRef.grids.sunHard,
        allDark: smallRef.grids.allDark,
      },
    };
    const summary = summarizeVariantParity(rendered, smallRef, { margin: 4 });
    assert.ok(summary.baseline.softFrame0.maxErr < 1e-12);
    assert.ok(summary.baseline.softFrame7.maxErr < 1e-12);
    assert.ok(summary.baseline.softFrame16.maxErr < 1e-12);
    assert.equal(summary.baseline.frame16VsFrame0MaxDiff, 0);
    assert.ok(summary.baseline.sunFloorActive.maxErr < 1e-12);
    assert.equal(summary.baseline.allDark.maxErr, 0);
  });

  // Verifies browser-side WebGL2 renderers reject missing WebGL2 context or float render target extensions cleanly.
  it("rejects unavailable webgl2 context or float extension in page renderers", () => {
    const prevDoc = globalThis.document;
    try {
      globalThis.document = {
        createElement: () => ({ width: 0, height: 0, getContext: () => null }),
      };
      assert.throws(
        () => renderShadowVariantsInPage({ size: 8, shaderVariants: {} }),
        /WebGL2 context unavailable/,
      );
      assert.throws(
        () => renderCascadeSelectionInPage({ atlasSize: 64, probes: [] }),
        /WebGL2 context unavailable/,
      );

      globalThis.document = {
        createElement: () => ({
          width: 0,
          height: 0,
          getContext: () => ({ getExtension: () => null }),
        }),
      };
      assert.throws(
        () => renderShadowVariantsInPage({ size: 8, shaderVariants: {} }),
        /EXT_color_buffer_float unavailable/,
      );
      assert.throws(
        () => renderCascadeSelectionInPage({ atlasSize: 64, probes: [] }),
        /EXT_color_buffer_float unavailable/,
      );
    } finally {
      if (prevDoc === undefined) delete globalThis.document;
      else globalThis.document = prevDoc;
    }
  });
});

describe("shadow-filter WebGL2 parity acceptance values", () => {
  // Verifies all JS reference copies were removed and ground-truth grids come directly from Rust shadow_filter.rs via xtask.
  it("shadow_filter_no_js_reference_copy", () => {
    assert.equal(
      fs.existsSync(path.join(SHADER_PARITY_DIR, "reference.js")),
      false,
      "scripts/shader-parity/reference.js must be deleted so no JS reference copy remains",
    );

    const jsFiles = fs
      .readdirSync(SHADER_PARITY_DIR)
      .filter((f) => f.endsWith(".js"));
    const forbiddenSymbols = [
      "function filterLitFraction",
      "function shadowRotationAngle",
      "function compareBilinear",
      "function compareTexel",
      "POISSON_DISK_12",
    ];
    for (const file of jsFiles) {
      const content = fs.readFileSync(path.join(SHADER_PARITY_DIR, file), "utf8");
      for (const sym of forbiddenSymbols) {
        assert.ok(
          !content.includes(sym),
          `scripts/shader-parity/${file} must not duplicate Rust shadow filter symbol: ${sym}`,
        );
      }
    }

    const rustRef = loadRustShadowFilterRef(REPO_ROOT, { size: 16 });
    assert.equal(rustRef.target, "shadow-filter");
    assert.equal(rustRef.source, "crates/simbiguity-render/src/shadow_filter.rs");
    assert.deepEqual(rustRef.frames, [0, 7, 16]);
    assert.equal(rustRef.grids.soft["0"].length, 16 * 16);
    assert.equal(rustRef.grids.soft["16"].length, 16 * 16);
    assert.deepEqual(rustRef.grids.soft["16"], rustRef.grids.soft["0"]);

    const noJsReferenceCopy = 1;
    assert.equal(noJsReferenceCopy, 1);
  });

  // Verifies unmodified pbr.frag matches Rust filter_lit_fraction within 1e-3 across soft penumbra frames 0, 7, and 16 (wrapping to 0), plus all-dark within 1e-5.
  it("shadow_filter_soft_parity", async (t) => {
    const run = await getSharedShadowParityRun();
    if (!run.available) {
      assert.equal(isCiOrRequired(), false, "CI must never skip WebGL2 shader parity tests");
      t.skip(run.reason);
      return;
    }

    const { baseline } = run.results;
    assert.ok(
      Math.abs(baseline.softFrame0.maxErr - 0.0) <= 0.001,
      `baseline softFrame0 maxErr ${baseline.softFrame0.maxErr} exceeded 0.001`,
    );
    assert.ok(
      Math.abs(baseline.softFrame7.maxErr - 0.0) <= 0.001,
      `baseline softFrame7 maxErr ${baseline.softFrame7.maxErr} exceeded 0.001`,
    );
    assert.ok(
      Math.abs(baseline.softFrame16.maxErr - 0.0) <= 0.001,
      `baseline softFrame16 maxErr ${baseline.softFrame16.maxErr} exceeded 0.001`,
    );
    assert.ok(
      Math.abs(baseline.frame16VsFrame0MaxDiff - 0.0) <= 0.001,
      `u_shadowFrame=16 failed to wrap to frame 0: maxDiff=${baseline.frame16VsFrame0MaxDiff}`,
    );
    assert.ok(
      baseline.allDark.maxErr <= 1e-5,
      `baseline allDark maxErr ${baseline.allDark.maxErr} exceeded 1e-5`,
    );
  });

  // Verifies unmodified pbr.frag matches Rust filter_lit_fraction within 1e-3 on active near-hard sun penumbra pixels (found > 0).
  it("shadow_filter_sun_floor_parity", async (t) => {
    const run = await getSharedShadowParityRun();
    if (!run.available) {
      assert.equal(isCiOrRequired(), false, "CI must never skip WebGL2 shader parity tests");
      t.skip(run.reason);
      return;
    }

    const { baseline } = run.results;
    assert.ok(
      baseline.sunFloorActive.count > 0,
      "expected active near-hard sun penumbra pixels (found > 0)",
    );
    assert.ok(
      Math.abs(baseline.sunFloorActive.maxErr - 0.0) <= 0.001,
      `baseline sunFloorActive maxErr ${baseline.sunFloorActive.maxErr} exceeded 0.001`,
    );
  });

  // Verifies all six in-memory broken shadow-filter mutations exceed the 1e-3 parity tolerance.
  it("shadow_filter_broken_mutations_caught", async (t) => {
    const run = await getSharedShadowParityRun();
    if (!run.available) {
      assert.equal(isCiOrRequired(), false, "CI must never skip WebGL2 shader parity tests");
      t.skip(run.reason);
      return;
    }

    const mutationNames = Object.keys(SHADER_MUTATIONS);
    assert.equal(mutationNames.length, 6);
    let caught = 0;
    for (const name of mutationNames) {
      const m = run.results[name];
      const worst = Math.max(
        m.softFrame0.maxErr,
        m.softFrame7.maxErr,
        m.softFrame16.maxErr,
        m.sunFloorActive.maxErr,
      );
      assert.ok(
        worst > PARITY_TOLERANCE,
        `broken variant ${name} was not caught: worst error ${worst} <= ${PARITY_TOLERANCE}`,
      );
      if (worst > PARITY_TOLERANCE) caught++;
    }
    assert.equal(caught, 6, "all 6 broken shadow-filter mutations must fail the 1e-3 parity check");
  });

  // Verifies air.frag and motes.frag compile cleanly on SwiftShader WebGL2 and match shadow_cascades.rs quadrant selection across cascades 0, 1, and 2.
  it("verifies air.frag and motes.frag compile and match shadow_cascades.rs quadrant selection", async (t) => {
    const cascadeRef = loadRustShadowCascadesRef(REPO_ROOT, { atlasSize: 128 });
    assert.equal(cascadeRef.source, "crates/simbiguity-render/src/shadow_cascades.rs");
    assert.equal(cascadeRef.probes.length, 3);

    const run = await runCascadeParityInBrowser({
      repoRoot: REPO_ROOT,
      cascadeRef,
      requireBrowser: isCiOrRequired(),
    });
    if (!run.available) {
      assert.equal(isCiOrRequired(), false, "CI must never skip WebGL2 cascade parity tests");
      t.skip(run.reason);
      return;
    }

    for (const shaderName of ["air", "motes"]) {
      const probes = run.results[shaderName];
      assert.equal(probes.length, 3, `${shaderName}.frag should evaluate all 3 cascade probes`);
      for (const p of probes) {
        assert.ok(p.allLit > 0, `${shaderName}.frag unshadowed probe radiance must be > 0, got ${p.allLit}`);
        assert.equal(
          p.selectedCascade,
          p.expectedCascade,
          `${shaderName}.frag selected cascade ${p.selectedCascade} (vis=${JSON.stringify(p.visByQuadrant)}), expected ${p.expectedCascade}`,
        );
      }
    }
  });

  // Exercises direct Chrome DevTools Protocol (CDP) without Playwright against a system/cached Chromium binary.
  it("runs WebGL2 evaluation through direct CDP without Playwright", async (t) => {
    const chromePath = findChromeBinary();
    if (!chromePath) {
      assert.equal(isCiOrRequired(), false, "CI must have Chrome/Chromium available for CDP");
      t.skip("No Chrome/Chromium binary found for direct CDP check");
      return;
    }
    const cdpEval = await evaluateWithCdp(chromePath, (x) => x + 1, 41);
    assert.equal(cdpEval, 42);

    const meshVertSrc = fs.readFileSync(path.join(REPO_ROOT, "site/js/shaders/mesh.vert"), "utf8");
    const smallRef = loadRustShadowFilterRef(REPO_ROOT, { size: 16 });
    const run = await launchAndRenderShadowVariants({
      repoRoot: REPO_ROOT,
      meshVertSrc,
      variants: {},
      rustRef: smallRef,
      backend: "cdp",
      chromePath,
      requireBrowser: true,
    });
    assert.equal(run.available, true);
    assert.equal(run.backend, "cdp");
    assert.deepEqual(run.rendered, {});
    assert.equal(run.maps.edgeMap.length, 16 * 16);

    // Also verify Playwright backend if installed in this environment.
    if (loadPlaywright(REPO_ROOT)) {
      const pwRun = await launchAndRenderShadowVariants({
        repoRoot: REPO_ROOT,
        meshVertSrc,
        variants: {},
        rustRef: smallRef,
        backend: "playwright",
        requireBrowser: true,
      });
      assert.equal(pwRun.available, true);
      assert.equal(pwRun.backend, "playwright");
      assert.deepEqual(pwRun.rendered, {});
    }
  });

/** Extracts the YAML lines belonging to `jobs.<jobId>` from a GitHub Actions workflow. */
function extractWorkflowJobBlock(ciYaml, jobId) {
  const lines = ciYaml.split(/\r?\n/);
  const header = `  ${jobId}:`;
  const start = lines.findIndex((line) => line === header);
  if (start === -1) return "";
  let end = lines.length;
  for (let i = start + 1; i < lines.length; i++) {
    const line = lines[i];
    if (line.length > 0 && !line.startsWith(" ")) {
      end = i;
      break;
    }
    if (/^  [A-Za-z0-9_-]+:$/.test(line)) {
      end = i;
      break;
    }
  }
  return lines.slice(start, end).join("\n");
}

  // Verifies CI workflow browser job wires headless Chromium + non-skipping WebGL2 execution for shadow-parity.test.js.
  it("shadow_parity_runs_in_ci", () => {
    const ciYaml = fs.readFileSync(CI_WORKFLOW_PATH, "utf8");
    const checkAll = fs.readFileSync(CHECK_ALL_PATH, "utf8");
    const browserJob = extractWorkflowJobBlock(ciYaml, "browser");
    assert.ok(
      browserJob.length > 0,
      ".github/workflows/ci.yml must define a dedicated browser job",
    );
    assert.ok(
      browserJob.includes("Ensure Chromium for WebGL2 shader parity"),
      ".github/workflows/ci.yml browser job must ensure Chromium is available for WebGL2 parity",
    );
    assert.ok(
      browserJob.includes("CHROME_PATH"),
      ".github/workflows/ci.yml browser job must export CHROME_PATH for direct CDP execution",
    );
    assert.ok(
      browserJob.includes("SHADOW_PARITY_REQUIRED"),
      ".github/workflows/ci.yml browser job must set SHADOW_PARITY_REQUIRED so parity tests cannot skip in CI",
    );
    assert.ok(
      browserJob.includes("sh scripts/check-all.sh browser"),
      ".github/workflows/ci.yml browser job must execute scripts/check-all.sh browser",
    );
    assert.ok(
      checkAll.includes("site/integration/shadow-parity.test.js"),
      "scripts/check-all.sh BROWSER_TESTS must include site/integration/shadow-parity.test.js",
    );
    assert.ok(
      checkAll.includes('node --test "site/**/*.test.js"'),
      "scripts/check-all.sh default all stage must keep executing site/**/*.test.js",
    );

    const runsInCi = browserJob
      .split(/\r?\n/)
      .filter((line) => line.trim() === "run: sh scripts/check-all.sh browser").length;
    assert.equal(
      runsInCi,
      1,
      ".github/workflows/ci.yml browser job must invoke scripts/check-all.sh browser exactly once",
    );
  });
});
