// CLI argument parser for scripts/browser-bench-runner.js.

const DEFAULT_OPTIONS = Object.freeze({
  manifest: "site/demos/manifest.json",
  featured: "site/js/home/featured.js",
  out: "site/status/bench.json",
  budget: "site/bench-budget.txt",
  mode: "bench",
  latencyMs: 40,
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
  report: "site/status/report.json",
  realismFloor: "site/realism-floor.txt",
  scorecardOut: "site/status/flagship-scorecard.json",
  baseline: null,
  headed: false,
  allowSoftwareWalk: false,
  demoHealth: false,
  demoHealthOut: "site/status/demo-health.json",
  interactionSeconds: 3,
  repeatVisitDemos: [],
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

/** Parses CLI flags for the browser benchmark runner. */
export function parseCliArgs(argv) {
  const opts = {
    ...DEFAULT_OPTIONS,
    demos: [],
    variants: [...DEFAULT_OPTIONS.variants],
    repeatVisitDemos: [],
  };
  let explicitOut = false;
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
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
        opts.latencyMs = parseNonNegativeNumber("--latency", argv[++i]);
        break;
      case "--manifest":
        opts.manifest = argv[++i];
        if (!opts.manifest) throw new Error("--manifest needs a path");
        break;
      case "--featured":
        opts.featured = argv[++i];
        if (!opts.featured) throw new Error("--featured needs a path");
        break;
      case "--out":
        opts.out = argv[++i];
        if (!opts.out) throw new Error("--out needs a path");
        explicitOut = true;
        break;
      case "--budget":
        opts.budget = argv[++i];
        if (!opts.budget) throw new Error("--budget needs a path");
        break;
      case "--demo": {
        const slug = argv[++i];
        if (!slug || !slug.trim()) throw new Error("--demo needs a slug");
        opts.demos.push(slug.trim());
        break;
      }
      case "--demos": {
        const raw = argv[++i];
        if (!raw || !raw.trim()) throw new Error("--demos needs a comma-separated list");
        for (const slug of raw.split(",").map((s) => s.trim()).filter(Boolean)) {
          opts.demos.push(slug);
        }
        break;
      }
      case "--frames":
        opts.frames = parsePositiveInt("--frames", argv[++i]);
        break;
      case "--rounds":
        opts.rounds = parsePositiveInt("--rounds", argv[++i]);
        break;
      case "--variants":
        opts.variants = parseVariants(argv[++i]);
        break;
      case "--timeout-ms":
        opts.timeoutMs = parsePositiveInt("--timeout-ms", argv[++i]);
        break;
      case "--retries":
        opts.retries = parsePositiveInt("--retries", argv[++i]);
        break;
      case "--concurrency":
        opts.concurrency = parsePositiveInt("--concurrency", argv[++i]);
        break;
      case "--no-gate":
        opts.noGate = true;
        break;
      case "--slow-demo":
        opts.slowDemo = argv[++i];
        if (!opts.slowDemo) throw new Error("--slow-demo needs a slug");
        break;
      case "--slow-ms":
        opts.slowMs = parseNonNegativeNumber("--slow-ms", argv[++i]);
        break;
      case "--history-limit":
        opts.historyLimit = parsePositiveInt("--history-limit", argv[++i]);
        break;
      case "--ref-iters":
        opts.refIters = parsePositiveInt("--ref-iters", argv[++i]);
        break;
      case "--walk":
        opts.walkSeconds = parsePositiveNumber("--walk", argv[++i]);
        break;
      case "--walk-query":
        opts.walkQuery = argv[++i] ?? "";
        break;
      case "--report":
        opts.report = argv[++i];
        if (!opts.report) throw new Error("--report needs a path");
        break;
      case "--realism-floor":
        opts.realismFloor = argv[++i];
        if (!opts.realismFloor) throw new Error("--realism-floor needs a path");
        break;
      case "--scorecard-out":
        opts.scorecardOut = argv[++i];
        if (!opts.scorecardOut) throw new Error("--scorecard-out needs a path");
        break;
      case "--baseline":
        opts.baseline = argv[++i];
        if (!opts.baseline) throw new Error("--baseline needs a path");
        break;
      case "--headed":
        opts.headed = true;
        break;
      case "--allow-software-walk":
        opts.allowSoftwareWalk = true;
        break;
      case "--demo-health":
        opts.demoHealth = true;
        break;
      case "--demo-health-out":
        opts.demoHealthOut = argv[++i];
        if (!opts.demoHealthOut) throw new Error("--demo-health-out needs a path");
        break;
      case "--interaction-seconds":
        opts.interactionSeconds = parsePositiveNumber("--interaction-seconds", argv[++i]);
        break;
      case "--repeat-visit": {
        const raw = argv[++i];
        if (!raw || !raw.trim()) throw new Error("--repeat-visit needs a comma-separated list of demo slugs");
        const slugs = raw.split(",").map((s) => s.trim()).filter(Boolean);
        if (slugs.length === 0) throw new Error("--repeat-visit needs at least one demo slug");
        opts.repeatVisitDemos.push(...slugs);
        break;
      }
      default:
        throw new Error(`unknown argument "${arg}"`);
    }
  }
  if (opts.mode === "load" && !explicitOut) {
    opts.out = "target/browser-bench/load.json";
  }
  return opts;
}
