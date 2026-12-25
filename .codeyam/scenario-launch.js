// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.30  protocol: 1  build: 2cd6f9e5bb833b6462622f5f8d273d83f2611ae2  source-sha256: 1479f900447d68f19b358a76bd54db1cc99e56623d45794cbd5d1caa563b6e26
// Launching the capture browser: the Chromium flags that keep a headless
// launch alive on dbus-less and containerized hosts, and the self-heal around
// `chromium.launch()` — install a missing browser, retry a transient crash, and
// diagnose (never heal) a host that lacks Chromium's system libraries. Split
// out of scenario-check.js, which owns what happens once the browser is up; the
// warm persistent context launched through this lives in scenario-warm-context.js.

const path = require("path");
const { chromium } = require("playwright");
const {
  PLAYWRIGHT_INSTALL_COMMAND,
  CAPTURE_HOST_UNSUPPORTED_MARKER,
  CAPTURE_BROWSER_DEPS_MISSING_MARKER,
  isMissingSystemLibrary,
  missingLibraryNames,
  missingLibraryRemedy,
  missingSystemLibraryError,
  runPlaywrightInstall,
  installFailureText,
  unsupportedHost,
  hostUnsupportedError,
} = require("./scenario-launch-diagnostics");

// Substring Playwright has emitted across every 1.x release when the
// browser cache is empty. Match the substring (not the full string)
// because Playwright includes the offending path inline.
const PLAYWRIGHT_MISSING_BROWSER_PATTERN = "Executable doesn't exist";

// Substrings Playwright/Chromium emit when the browser process dies on a
// transient launch crash. On the cloud VM the base image has no dbus session,
// so Chromium intermittently aborts at launch with `Received signal 11`
// (SIGSEGV) — an environmental fault, not a scenario fault. Match either form
// because the wording varies across Playwright releases and the OS signal
// reporter.
const PLAYWRIGHT_LAUNCH_CRASH_PATTERNS = ["SIGSEGV", "Received signal 11"];
// A transient SIGSEGV launch crash is environmental, so a bounded retry clears
// it. Keep it small — a genuinely broken environment must still surface loudly
// rather than spin.
const CAPTURE_LAUNCH_SIGSEGV_RETRIES = 2;
// Short backoff between SIGSEGV retries so the transient fault has a moment to
// clear; small enough not to eat the per-slug recapture budget.
const CAPTURE_LAUNCH_SIGSEGV_BACKOFF_MS = 250;

// Pin the headless capture browser's `localhost` resolution to the IPv4
// loopback the editor's listeners bind. The browser-facing preview origin is
// now `localhost` (secure-context apps refuse a bare IP — see
// `BROWSER_FACING_HOST`), but on a dual-stack host `localhost` can resolve to
// `::1` first, which nothing answers on — stalling the capture or paying a
// happy-eyeballs fallback delay. Forcing the map removes that intermittency
// deterministically for capture. The operator's OWN preview browser is covered
// separately by the editor binding `::1` alongside `127.0.0.1` (see start.rs).
const CAPTURE_HOST_RESOLVER_RULES = "MAP localhost 127.0.0.1";
const CAPTURE_LAUNCH_ARGS = [
  `--host-resolver-rules=${CAPTURE_HOST_RESOLVER_RULES}`,
  // Cloud-VM-no-dbus / containerized-launch hardening. Each flag below is
  // inert on a healthy desktop, so the laptop capture path is unchanged; on
  // the dbus-less cloud base image they stop Chromium from SIGSEGV-ing at
  // launch (signal 11). See plan chromium-capture-dbus-crash-hardening.
  // No setuid sandbox in the container (the cloud VM runs capture without the
  // kernel namespaces the sandbox needs).
  "--no-sandbox",
  // /dev/shm is tiny in many containers; route shared memory to /tmp so the
  // renderer doesn't crash allocating it.
  "--disable-dev-shm-usage",
  // No GPU on the headless cloud VM — avoid the GL init path that aborts.
  // Dropped (as `DISABLE_GPU_ARG`) for a `captureGpu: "webgpu"` capture.
  "--disable-gpu",
  // Software WebGL2, asked for EXPLICITLY rather than inherited. Playwright
  // adds this itself on Linux, which is why `--disable-gpu` left canvas apps
  // with working WebGL2 there — and why it did not on macOS, where Playwright
  // does not add it: `getContext("webgl2")` returned null and the WebGL2
  // capture test failed on every mac dev machine while passing in CI. That is
  // the host-capability dependency CLAUDE.md forbids, so the flag is now
  // stated here for every platform. A duplicate on Linux is harmless
  // (last-wins, same value). WebGPU is unavailable here unless the project
  // pins `captureGpu: "webgpu"` (see `captureLaunchOptions`).
  "--enable-unsafe-swiftshader",
];
// The GPU-disabling switch the default capture launches with. With it,
// `navigator.gpu.requestAdapter()` resolves null and a WebGPU app falls back to
// WebGL2.
const DISABLE_GPU_ARG = "--disable-gpu";
// SwiftShader WebGPU: with these (and WITHOUT `--disable-gpu`),
// `requestAdapter()` resolves a `swiftshader` adapter and WebGL2 still works.
// `preview-liveness.js` launches with exactly these, and so does a capture for
// a project that pins `captureGpu: "webgpu"`, so both exercise one renderer.
const WEBGPU_LAUNCH_ARGS = ["--enable-unsafe-webgpu", "--use-webgpu-adapter=swiftshader"];
// The one `captureGpu` value that selects `WEBGPU_LAUNCH_ARGS`.
const CAPTURE_GPU_WEBGPU = "webgpu";

// The GPU mode a capture browser is launched in: "webgpu", or null for the
// default GPU-disabled browser. Anything else reads as the default.
function launchGpuOf(gpu) {
  return gpu === CAPTURE_GPU_WEBGPU ? CAPTURE_GPU_WEBGPU : null;
}

// `baseArgs` launched in GPU mode `gpu`: for "webgpu", without
// `DISABLE_GPU_ARG` and with `WEBGPU_LAUNCH_ARGS` appended; otherwise unchanged.
// Returns a new array either way, so a caller may push onto it.
function captureGpuArgs(baseArgs, gpu) {
  if (launchGpuOf(gpu) !== CAPTURE_GPU_WEBGPU) return [...baseArgs];
  return baseArgs.filter((arg) => arg !== DISABLE_GPU_ARG).concat(WEBGPU_LAUNCH_ARGS);
}
// Features the capture browser disables on top of Playwright's own list.
// DBus: stub out the dbus integration Chromium reaches for at launch; the cloud
// base image has no dbus session bus, which is the proximate cause of the
// signal-11 abort.
//
// These are NOT a second `--disable-features=` switch. Chromium keeps only the
// LAST value of a repeated switch (verified empirically: `--disable-features=
// WebHID` hides `navigator.hid`, and a later `--disable-features=DBus` brings it
// back), so appending our own switch silently re-enabled every feature
// Playwright disables. `captureLaunchOptions` merges them into one value.
const CAPTURE_DISABLED_FEATURES = ["DBus"];
const DISABLE_FEATURES_PREFIX = "--disable-features=";

// Playwright's own default `--disable-features=<list>` switch, exactly as it
// will pass it, or null when it cannot be read. Read from playwright-core's
// switch table (not part of its public exports, so it is required by file path
// and any failure degrades to null rather than throwing).
function playwrightDefaultDisableFeaturesArg() {
  try {
    const playwrightDir = path.dirname(require.resolve("playwright/package.json"));
    const coreDir = path.dirname(
      require.resolve("playwright-core/package.json", { paths: [playwrightDir] }),
    );
    const { chromiumSwitches } = require(
      path.join(coreDir, "lib", "server", "chromium", "chromiumSwitches.js"),
    );
    const found = chromiumSwitches(false).find(
      (arg) => typeof arg === "string" && arg.startsWith(DISABLE_FEATURES_PREFIX),
    );
    return found || null;
  } catch (_) {
    return null;
  }
}

// One `--disable-features=` value carrying the default list plus `extra`,
// de-duplicated and order-preserving.
function mergeDisableFeaturesArg(defaultArg, extra) {
  const base =
    typeof defaultArg === "string" && defaultArg.startsWith(DISABLE_FEATURES_PREFIX)
      ? defaultArg.slice(DISABLE_FEATURES_PREFIX.length).split(",")
      : [];
  const merged = [];
  for (const feature of base.concat(extra)) {
    if (feature && !merged.includes(feature)) merged.push(feature);
  }
  return DISABLE_FEATURES_PREFIX + merged.join(",");
}

// The scale factor a capture browser is launched at: a positive number other
// than 1, or null for the default 1× browser.
function launchScaleOf(deviceScaleFactor) {
  const scale = Number(deviceScaleFactor);
  return Number.isFinite(scale) && scale > 0 && scale !== 1 ? scale : null;
}

// The Chromium switch that gives the browser a REAL device scale factor, or
// null at 1×. Context emulation (`contextOptions.deviceScaleFactor`) alone is
// not enough: headless Chromium then reports `devicePixelRatio` 2 while a
// ResizeObserver's `devicePixelContentBoxSize` still reports CSS pixels. A
// canvas app that sizes its backing store from that box (eframe/egui does)
// gets a store half the size it expects and maps pointer input onto only its
// top-left quarter. With this switch AND the matching emulation, both agree
// and screenshots keep their size. The switch must EQUAL the context's
// factor (a 2× switch under a 1× context breaks the same box the other way),
// so a browser serves one scale factor; see `captureOnSharedBrowser`.
function deviceScaleFactorArg(deviceScaleFactor) {
  const scale = launchScaleOf(deviceScaleFactor);
  return scale ? `--force-device-scale-factor=${scale}` : null;
}

// The `chromium.launch` args for capture. Playwright's default
// `--disable-features` switch is suppressed via `ignoreDefaultArgs` and
// re-supplied merged with ours. Should the suppression ever miss (its match is
// exact-string), our merged switch is still the later one and a superset, so
// the last-wins rule still lands every feature.
//
// `gpu: "webgpu"` launches without `--disable-gpu` and with
// `WEBGPU_LAUNCH_ARGS`; anything else keeps the GPU-disabled default.
function captureLaunchOptions({
  defaultDisableFeaturesArg = playwrightDefaultDisableFeaturesArg(),
  deviceScaleFactor,
  gpu,
} = {}) {
  const args = [
    ...captureGpuArgs(CAPTURE_LAUNCH_ARGS, gpu),
    mergeDisableFeaturesArg(defaultDisableFeaturesArg, CAPTURE_DISABLED_FEATURES),
  ];
  const scaleArg = deviceScaleFactorArg(deviceScaleFactor);
  if (scaleArg) args.push(scaleArg);
  return defaultDisableFeaturesArg
    ? { args, ignoreDefaultArgs: [defaultDisableFeaturesArg] }
    : { args };
}
// Point Chromium's dbus client at a dead address so it never blocks on (or
// crashes against) a missing session bus. Spread over the real env in the
// default launcher so the laptop path keeps its normal environment.
const CAPTURE_LAUNCH_DBUS_ENV = { DBUS_SESSION_BUS_ADDRESS: "/dev/null" };

// Does this launch error look like a transient SIGSEGV browser crash?
// (environmental — e.g. the cloud VM's missing dbus session bus — not a
// scenario fault, so it is safe to retry).
function isTransientLaunchCrash(error) {
  return (
    error &&
    typeof error.message === "string" &&
    PLAYWRIGHT_LAUNCH_CRASH_PATTERNS.some((pattern) =>
      error.message.includes(pattern),
    )
  );
}

// Self-heal around `chromium.launch()`. Two recoverable classes:
//
//   1. "missing browser" — run `npx playwright install chromium` (echoing its
//      output so the user sees progress) and retry once. An install that fails
//      because Playwright does not support this host OS is rethrown as
//      `hostUnsupportedError`; any other install failure is rethrown with the
//      install's own reason — the launch's "Executable doesn't exist" would
//      point at a download that was just attempted and failed.
//   2. transient SIGSEGV launch crash — retry the launch up to
//      `CAPTURE_LAUNCH_SIGSEGV_RETRIES` times with a short backoff, since the
//      crash is environmental (dbus-less cloud VM) and clears on a retry.
//
// A third class is diagnosed but deliberately NOT healed: a host missing a
// system library Chromium links against. Installing system packages changes
// the user's environment (replit.nix, apt, often root), so it is rethrown —
// with no retry and no browser install — as `missingSystemLibraryError`,
// naming the library and the platform's remedy.
//
// For any unrecognized error, or after exhausting retries, rethrow the
// ORIGINAL Playwright error so the existing `Scenario check failed: <stderr>`
// path keeps showing the actionable message — looping would hide a real ops
// failure under a slow timeout.
async function launchChromiumWithSelfHeal({
  deviceScaleFactor,
  gpu,
  launch = () =>
    chromium.launch({
      ...captureLaunchOptions({ deviceScaleFactor, gpu }),
      env: { ...process.env, ...CAPTURE_LAUNCH_DBUS_ENV },
    }),
  stderr = process.stderr,
  install = () => runPlaywrightInstall({ stderr }),
  sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
  env = process.env,
  platform = process.platform,
} = {}) {
  try {
    return await launch();
  } catch (error) {
    if (isMissingSystemLibrary(error)) {
      throw missingSystemLibraryError(error, { env, platform });
    }
    const isMissingBrowser =
      error &&
      typeof error.message === "string" &&
      error.message.includes(PLAYWRIGHT_MISSING_BROWSER_PATTERN);
    const isTransientCrash = isTransientLaunchCrash(error);
    if (!isMissingBrowser && !isTransientCrash) throw error;

    if (isTransientCrash) {
      for (let attempt = 1; attempt <= CAPTURE_LAUNCH_SIGSEGV_RETRIES; attempt++) {
        stderr.write(
          `Chromium crashed at launch (transient, likely a dbus-less environment) — retry ${attempt}/${CAPTURE_LAUNCH_SIGSEGV_RETRIES}.\n`,
        );
        await sleep(CAPTURE_LAUNCH_SIGSEGV_BACKOFF_MS);
        try {
          return await launch();
        } catch (retryError) {
          if (!isTransientLaunchCrash(retryError)) throw retryError;
        }
      }
      throw error;
    }

    stderr.write(
      "Playwright's Chromium browser is missing — installing it now (one-time ~150 MB download). Subsequent runs will be instant.\n",
    );
    try {
      await install();
    } catch (installError) {
      const host = unsupportedHost(installError);
      if (host) throw hostUnsupportedError(host, installError);
      const wrapped = new Error(
        `Playwright's Chromium browser is missing and installing it failed: ` +
          `${installFailureText(installError).trim()}\n${error.message}`,
      );
      wrapped.cause = installError;
      throw wrapped;
    }
    try {
      return await launch();
    } catch (retryError) {
      // A fresh download onto a host without Chromium's system libraries
      // (the common first-capture shape on Replit) fails HERE, and the
      // original "missing browser" error would now be a lie.
      if (isMissingSystemLibrary(retryError)) {
        throw missingSystemLibraryError(retryError, { env, platform });
      }
      throw error;
    }
  }
}

module.exports = {
  launchChromiumWithSelfHeal,
  CAPTURE_LAUNCH_DBUS_ENV,
  isTransientLaunchCrash,
  isMissingSystemLibrary,
  missingLibraryNames,
  missingLibraryRemedy,
  CAPTURE_BROWSER_DEPS_MISSING_MARKER,
  CAPTURE_HOST_UNSUPPORTED_MARKER,
  CAPTURE_LAUNCH_ARGS,
  CAPTURE_DISABLED_FEATURES,
  CAPTURE_GPU_WEBGPU,
  DISABLE_GPU_ARG,
  WEBGPU_LAUNCH_ARGS,
  launchGpuOf,
  captureGpuArgs,
  captureLaunchOptions,
  deviceScaleFactorArg,
  launchScaleOf,
  mergeDisableFeaturesArg,
  playwrightDefaultDisableFeaturesArg,
  CAPTURE_HOST_RESOLVER_RULES,
  CAPTURE_LAUNCH_SIGSEGV_RETRIES,
  PLAYWRIGHT_INSTALL_COMMAND,
  PLAYWRIGHT_MISSING_BROWSER_PATTERN,
  PLAYWRIGHT_LAUNCH_CRASH_PATTERNS,
};

// Pixel-path script: its code and this number both feed the capture pipeline
// id. Bump the number for a change that alters pixels without changing code.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
