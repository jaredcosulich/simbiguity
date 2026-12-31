// CLI argument parser for scripts/browser-bench-runner.js.

export const DEFAULT_PARTIAL_BENCH_OUT = "target/browser-bench/partial-bench.json";

/** Returns `true` when CLI options select a subset of demos or a single variant. */
export function isSubsetBenchRun(opts) {
  if (!opts || typeof opts !== "object") return false;
  const demos = Array.isArray(opts.demos) ? opts.demos : [];
  const variants = Array.isArray(opts.variants) ? opts.variants : DEFAULT_OPTIONS.variants;
  return demos.length > 0 || variants.length < 2;
}

function resolveDefaultOut(opts, explicitOut) {
  if (explicitOut) return opts.out;
  if (opts.mode === "load") return "target/browser-bench/load.json";
  if (opts.mtParity) return null;
  const isDefaultBenchMode =
    opts.mode === "bench"
    && !opts.worldWalk
    && !opts.healthGallery
    && !opts.demoHealth
    && opts.walkSeconds === 0
    && opts.latencyDemos.length === 0
    && opts.repeatVisitDemos.length === 0;
  if (isDefaultBenchMode && isSubsetBenchRun(opts)) {
    return DEFAULT_PARTIAL_BENCH_OUT;
  }
  return opts.out;
}

const DEFAULT_OPTIONS = Object.freeze({
  manifest: "site/demos/manifest.json",
  featured: "site/js/home/featured.js",
  out: "site/status/bench.json",
  budget: "site/bench-budget.txt",
  mode: "bench",
  latencyMs: 40,
  latencyDemos: [],
  latencyTruth: false,
  latencyOut: "site/status/input-latency.json",
  demos: [],
  frames: 30,
  rounds: 5,
  variants: ["scalar", "simd"],
  timeoutMs: 15000,
  retries: 3,
  concurrency: 4,
  noGate: false,
  slowDemo: null,
  slowMs: 0,
  historyLimit: 10,
  refIters: 500000,
  walkSeconds: 0,
  walkQuery: "",
  tour: false,
  report: "site/status/report.json",
  realismFloor: "site/realism-floor.txt",
  scorecardOut: "site/status/flagship-scorecard.json",
  baseline: null,
  headed: false,
  allowSoftwareWalk: false,
  demoHealth: false,
  demoHealthOut: "site/status/demo-health.json",
  worldWalk: false,
  worldWalkOut: "site/status/world-walk.json",
  healthGallery: null,
  gpuMode: "hardware",
  interactionSeconds: 3,
  repeatVisitDemos: [],
  mtParity: null,
  isolate: false,
  mtSteps: 200,
  mtRes: 64,
});

const PATH_FLAGS = Object.freeze({
  "--latency-out": "latencyOut",
  "--manifest": "manifest",
  "--featured": "featured",
  "--out": "out",
  "--budget": "budget",
  "--report": "report",
  "--realism-floor": "realismFloor",
  "--scorecard-out": "scorecardOut",
  "--baseline": "baseline",
  "--demo-health-out": "demoHealthOut",
  "--world-walk-out": "worldWalkOut",
  "--health-gallery": "healthGallery",
});

const POSITIVE_INT_FLAGS = Object.freeze({
  "--frames": "frames",
  "--rounds": "rounds",
  "--timeout-ms": "timeoutMs",
  "--retries": "retries",
  "--concurrency": "concurrency",
  "--history-limit": "historyLimit",
  "--ref-iters": "refIters",
  "--mt-steps": "mtSteps",
  "--mt-res": "mtRes",
});

const BOOLEAN_FLAGS = Object.freeze({
  "--latency-truth": "latencyTruth",
  "--no-gate": "noGate",
  "--headed": "headed",
  "--allow-software-walk": "allowSoftwareWalk",
  "--demo-health": "demoHealth",
  "--isolate": "isolate",
  "--tour": "tour",
  "--world-walk": "worldWalk",
});

function parsePositiveNumber(flag, raw) {
  const n = Number(raw);
  if (raw === undefined || !Number.isFinite(n) || n <= 0) {
    throw new Error(`${flag} requires a finite positive number, got ${raw}`);
  }
  return n;
}

function parsePositiveInt(flag, raw) {
  if (raw === undefined || !/^\d+$/.test(raw)) {
    throw new Error(`${flag} requires a positive integer, got ${raw}`);
  }
  const n = Number(raw);
  if (!Number.isSafeInteger(n) || n < 1) {
    throw new Error(`${flag} must be at least 1, got ${raw}`);
  }
  return n;
}

function parseNonNegativeNumber(flag, raw) {
  const n = Number(raw);
  if (raw === undefined || !Number.isFinite(n) || n < 0) {
    throw new Error(`${flag} requires a finite non-negative number, got ${raw}`);
  }
  return n;
}

function parseVariants(raw) {
  if (!raw) throw new Error("--variants requires scalar, simd, or scalar,simd");
  const list = raw.split(",").map((s) => s.trim()).filter(Boolean);
  if (list.length === 0) throw new Error("--variants must not be empty");
  for (const v of list) {
    if (v !== "scalar" && v !== "simd") {
      throw new Error(`unknown variant "${v}" (expected scalar or simd)`);
    }
  }
  return [...new Set(list)];
}

function parseSlugList(flag, raw, emptyMessage) {
  if (!raw || !raw.trim()) throw new Error(emptyMessage);
  const slugs = raw.split(",").map((s) => s.trim()).filter(Boolean);
  if (slugs.length === 0) throw new Error(emptyMessage);
  return slugs;
}

function parseLatencyOption(raw, opts) {
  if (raw === undefined || !raw.trim()) {
    throw new Error("--latency requires a non-negative number (ms) or comma-separated demo list");
  }
  if (/^-?\d+(?:\.\d+)?$/.test(raw.trim())) {
    opts.latencyMs = parseNonNegativeNumber("--latency", raw.trim());
    return;
  }
  opts.latencyDemos.push(...parseSlugList("--latency", raw, "--latency needs at least one demo slug"));
}

/** Parses CLI flags for the browser benchmark runner. */
export function parseCliArgs(argv) {
  const opts = {
    ...DEFAULT_OPTIONS,
    demos: [],
    variants: [...DEFAULT_OPTIONS.variants],
    repeatVisitDemos: [],
    latencyDemos: [],
  };
  let explicitOut = false;
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (Object.hasOwn(BOOLEAN_FLAGS, arg)) {
      opts[BOOLEAN_FLAGS[arg]] = true;
      continue;
    }
    if (Object.hasOwn(PATH_FLAGS, arg)) {
      const value = argv[++i];
      if (!value) throw new Error(`${arg} needs a path`);
      opts[PATH_FLAGS[arg]] = value;
      if (arg === "--out") explicitOut = true;
      continue;
    }
    if (Object.hasOwn(POSITIVE_INT_FLAGS, arg)) {
      opts[POSITIVE_INT_FLAGS[arg]] = parsePositiveInt(arg, argv[++i]);
      continue;
    }
    switch (arg) {
      case "--mode": {
        const mode = argv[++i];
        if (mode !== "bench" && mode !== "load") {
          throw new Error(`--mode must be bench or load, got ${mode}`);
        }
        opts.mode = mode;
        break;
      }
      case "--latency":
        parseLatencyOption(argv[++i], opts);
        break;
      case "--demo": {
        const slug = argv[++i];
        if (!slug || !slug.trim()) throw new Error("--demo needs a slug");
        opts.demos.push(slug.trim());
        break;
      }
      case "--demos":
        opts.demos.push(...parseSlugList("--demos", argv[++i], "--demos needs a comma-separated list"));
        break;
      case "--variants":
        opts.variants = parseVariants(argv[++i]);
        break;
      case "--slow-demo":
        opts.slowDemo = argv[++i];
        if (!opts.slowDemo) throw new Error("--slow-demo needs a slug");
        break;
      case "--slow-ms":
        opts.slowMs = parseNonNegativeNumber("--slow-ms", argv[++i]);
        break;
      case "--walk":
        opts.walkSeconds = parsePositiveNumber("--walk", argv[++i]);
        break;
      case "--walk-query":
        opts.walkQuery = argv[++i] ?? "";
        break;
      case "--gpu-mode": {
        const mode = argv[++i];
        if (mode !== "hardware" && mode !== "webgl-only" && mode !== "software") {
          throw new Error(`--gpu-mode must be hardware, webgl-only, or software, got ${mode}`);
        }
        opts.gpuMode = mode;
        break;
      }
      case "--interaction-seconds":
        opts.interactionSeconds = parsePositiveNumber("--interaction-seconds", argv[++i]);
        break;
      case "--mt-parity": {
        const slug = argv[++i];
        if (!slug || !slug.trim()) throw new Error("--mt-parity needs a demo slug");
        opts.mtParity = slug.trim();
        break;
      }
      case "--repeat-visit":
        opts.repeatVisitDemos.push(
          ...parseSlugList(
            "--repeat-visit",
            argv[++i],
            "--repeat-visit needs a comma-separated list of demo slugs",
          ),
        );
        break;
      default:
        throw new Error(`unknown argument "${arg}"`);
    }
  }
  opts.out = resolveDefaultOut(opts, explicitOut);
  return opts;
}
