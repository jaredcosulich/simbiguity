// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.27  protocol: 1  build: 79c7679df20c0e2640e1aa65b70d3e00844ab2d1  source-sha256: 97dd5612394cd023c2628aead4726a788e04224847318a6fe1c33a15cc714cdd
// Reaching the scenario document: the TCP pre-flight, the iframe harness, and
// the two loaders (iframe and top-level) that navigate a page to a scenario
// URL. Split out of scenario-playwright.js, which keeps the post-load waits,
// interactions and the isolate guard.
const fs = require("fs");
const net = require("net");
const path = require("path");
const { logCaptureTiming } = require("./scenario-capture-timing");

// Resolve a URL to the TCP {host, port} a pre-flight connect should target, or
// null when there is nothing to pre-check — an unparseable URL, or a non-http(s)
// target like `data:`/blank that the capture renders with no network origin.
// Pure (no socket) so the parse, protocol gate, and default-port rules are
// unit-tested without opening a connection.
function resolveTcpTarget(url) {
  let parsed;
  try {
    parsed = new URL(url);
  } catch (_) {
    return null;
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return null;
  return {
    host: parsed.hostname,
    port: Number(parsed.port) || (parsed.protocol === "https:" ? 443 : 80),
  };
}

// Fast pre-flight (improve35): is anything accepting TCP on the app port? A
// refused connection (the editor's reverse proxy is down) fails in milliseconds;
// without this, the iframe's `waitForLoadState("load")` hangs the FULL 30s on a
// dead origin (the observed capture failure — capture-timing showed
// navigate-iframe elapsedMs=30004, status=null). A connection that ACCEPTS is
// good enough to proceed — a slow HTTP response *after* connect is a cold
// compile, handled by the normal load wait + the editor's retry. So we only bail
// on a hard refusal/timeout, never on slowness.
async function assertAppPortReachable(url, { timeoutMs = 2500 } = {}) {
  const target = resolveTcpTarget(url);
  if (!target) return; // non-http target (data:, blank) — nothing to pre-check
  const { host, port } = target;
  const started = Date.now();
  await new Promise((resolve, reject) => {
    const socket = net.connect({ host, port });
    const finish = (err) => {
      socket.destroy();
      const elapsedMs = Date.now() - started;
      logCaptureTiming("app-port-reachable", {
        host,
        port,
        reachable: !err,
        elapsedMs,
        error: err ? err.message : null,
      });
      if (err) reject(err);
      else resolve();
    };
    socket.setTimeout(timeoutMs, () =>
      finish(
        new Error(
          `app port unreachable: TCP connect to ${host}:${port} timed out after ${timeoutMs}ms — the editor's reverse proxy is not accepting connections (proxy down?)`,
        ),
      ),
    );
    socket.once("connect", () => finish());
    socket.once("error", (e) =>
      finish(
        new Error(
          `app port unreachable: ${host}:${port} ${e.code || e.message} — is the editor's reverse proxy up? (a capture cannot render a dead app port)`,
        ),
      ),
    );
  });
}

function escapeHtmlAttribute(value) {
  return String(value).replaceAll("&", "&amp;").replaceAll('"', "&quot;");
}

// The harness background defaults to transparent so the iframe's own
// <body> background paints through — matching what users see in the Live
// Preview. Callers (via scenario-check.js) pass a concrete color when the
// UI has detected a background it wants the capture to paint behind the
// iframe, e.g. `var(--bg-deep)` from the editor shell.
// The iframe is named `codeyam-preview` (CODEYAM_PREVIEW_FRAME_NAME in
// ui/src/helpers/previewMockPolicy.ts) so a framed editor page knows it is
// inside codeyam's own capture, not a hosting IDE's pane.
function buildIframeHarness(url, { background = "transparent" } = {}) {
  const escapedUrl = escapeHtmlAttribute(url);
  const bg = String(background);
  return `<!doctype html>
<html>
  <head>
    <meta charset="utf-8">
    <style>
      html, body {
        margin: 0;
        width: 100%;
        height: 100%;
        overflow: hidden;
        background: ${bg};
      }

      iframe {
        display: block;
        width: 100%;
        height: 100%;
        border: 0;
        background: ${bg};
      }
    </style>
  </head>
  <body>
    <iframe id="scenario-frame" name="codeyam-preview" title="Scenario Preview" src="${escapedUrl}"></iframe>
  </body>
</html>`;
}

// The reserved route the editor serves the secure-context iframe harness from.
// Mirrors `HARNESS_PATH` in crates/control-api/src/preview_proxy_route.rs — the
// canonical source of the harness markup now lives in that Rust handler; the
// `buildIframeHarness` template above survives only as the degraded fallback
// below for when the harness origin can't be resolved.
const HARNESS_PATH = "/__codeyam_harness";

// Read `.codeyam/server-state.json` (cwd is the project dir — see the timing
// log note in scenario-capture-timing.js) and return its parsed object, or
// null when it is absent.
function defaultReadServerState() {
  const statePath = path.join(process.cwd(), ".codeyam", "server-state.json");
  if (!fs.existsSync(statePath)) return null;
  return JSON.parse(fs.readFileSync(statePath, "utf8"));
}

// Resolve the loopback origin that serves the iframe-harness route. The harness
// is mounted on the editor's control-api listener, whose port is recorded in
// `.codeyam/server-state.json` as `controlPort` (the same file the top-level
// loader already reads for `appPort`). Returns `http://127.0.0.1:<controlPort>`
// — a secure context the nested iframe inherits, exactly as `localhost` is — or
// null when the state file is missing/unreadable, in which case the caller falls
// back to the legacy in-page `setContent` harness. `readStateFile` is injectable
// so the resolver is unit-testable without disk.
//
// The HOST is taken from `targetUrl` — the URL the iframe will load — and only
// the port comes from server-state. That mirroring is load-bearing, because the
// two capture modes address the editor by different loopback spellings:
// `/__codeyam_preview` captures are pinned to `127.0.0.1` (PROXY_CAPTURE_LOOPBACK
// in handlers.rs, matching the forwarder's own pinning) while direct app-port
// captures use `localhost`. `localhost` and `127.0.0.1` are DIFFERENT sites to
// the cookie jar, so whenever the harness host and the iframe host disagree the
// nested load is cross-site — and the `cy_session` cookie is `SameSite=Lax`,
// which rides top-level navigations only. It is therefore withheld from the
// iframe request (and from the `/api/*` calls the framed page makes), and the
// token-gated routes answer 401 on a non-loopback bind.
//
// Hardcoding EITHER spelling only moves the failure between the two modes:
// `localhost` 401s every `/__codeyam_preview` capture, `127.0.0.1` 401s the
// framed page's own `/api/scenarios` + `/api/render-environment` calls. Raising
// the cookie to `SameSite=None` fixes neither — Chromium rejects `None` without
// `Secure`, and these origins are plain http. Mirroring the target's host is what
// keeps the harness same-site in both modes, which is also the same-origin model
// the `/__codeyam_preview` subpath proxy exists to provide.
//
// `targetUrl` omitted or unparseable falls back to `127.0.0.1`, the spelling the
// proxy-route capture (the token-gated one) uses.
function resolveHarnessOrigin({
  readStateFile = defaultReadServerState,
  targetUrl = null,
} = {}) {
  try {
    const state = readStateFile();
    const port = state && state.controlPort;
    if (typeof port === "number" && port > 0) {
      let host = "127.0.0.1";
      if (targetUrl) {
        try {
          host = new URL(targetUrl).hostname || host;
        } catch (_) {
          /* unparseable target — keep the proxy-route default */
        }
      }
      return `http://${host}:${port}`;
    }
  } catch (_) {
    /* missing/unreadable state — fall back to setContent */
  }
  return null;
}

// Build the top-level harness URL for a scenario `url` and background. The
// editor-served harness document embeds `src` as the iframe URL, so the nested
// scenario inherits the harness's secure context. The background rides along as
// `bg`. Pure — `URLSearchParams` does the percent-encoding so a scenario URL
// with its own query string survives intact. Pure.
function buildHarnessUrl(harnessOrigin, url, background) {
  const params = new URLSearchParams({ src: url });
  if (background != null && background !== "") {
    params.set("bg", String(background));
  }
  return `${harnessOrigin}${HARNESS_PATH}?${params.toString()}`;
}

// A network response never carries the URL's `#fragment` (Playwright's
// `response.url()` omits it), so the scenario document is identified by its
// URL with the fragment removed on both sides. Comparing raw URLs made every
// fragment URL (`…/deck.html#6`) miss its own response and wait out 30 s.
// The fragment starts at the first `#`, so this also works for relative URLs.
function isScenarioDocumentResponse(response, url) {
  const withoutFragment = (value) => String(value).split("#")[0];
  return (
    response.request().resourceType() === "document" &&
    withoutFragment(response.url()) === withoutFragment(url)
  );
}

// The suffix appended to a static-file URL's path to build a sibling that is
// guaranteed not to exist. Long and codeyam-branded so no real project ships it.
const SPA_FALLBACK_PROBE_SUFFIX = ".__codeyam_missing__";

// The guaranteed-missing sibling of a static-file scenario URL, or null when
// there is nothing to probe: an unparseable or non-http(s) URL, or a last path
// segment with no file extension (`/settings`, `/`). Extension-less paths are
// SPA routes, where answering with `index.html` is the correct behavior, so
// they are never probed. Query and fragment are dropped: the probe asks only
// "does this server invent a body for a path that does not exist". Pure.
function spaFallbackProbeUrl(url) {
  let parsed;
  try {
    parsed = new URL(url);
  } catch (_) {
    return null;
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return null;
  const lastSegment = parsed.pathname.split("/").pop() || "";
  if (!/\.[A-Za-z0-9]+$/.test(lastSegment)) return null;
  parsed.pathname = `${parsed.pathname}${SPA_FALLBACK_PROBE_SUFFIX}`;
  parsed.search = "";
  parsed.hash = "";
  return parsed.href;
}

// Fetch a URL through the page's browser context, so the probe carries the same
// cookies and proxy route as the scenario load. Returns `{status, body}`.
async function fetchThroughPageContext(page, url) {
  const probe = await page.request.get(url, { maxRedirects: 0 });
  return { status: probe.status(), body: await probe.body() };
}

// Was this static-file URL answered by the dev server's SPA fallback (the app's
// `index.html` served with a 200 for a path that does not exist)? Decided by
// probing a guaranteed-missing sibling: if the server answers that with the very
// same body, the scenario URL's body says nothing about the file either. This
// works for any server (trunk, vite, Next, a static host with a catch-all)
// without knowing which one is running. Fails open: a probe that cannot run, a
// probe the server refuses (4xx/5xx), or a missing/erroring scenario response
// all answer false, so the probe can never fail a capture on its own error.
// `fetchProbe(url)` resolves `{status, body}`.
async function detectSpaFallback(response, url, fetchProbe) {
  const probeUrl = spaFallbackProbeUrl(url);
  if (!probeUrl || !response || typeof response.body !== "function") return false;
  try {
    if (response.status() >= 400) return false;
    const [scenarioBody, probe] = await Promise.all([response.body(), fetchProbe(probeUrl)]);
    if (!probe || probe.status >= 400) return false;
    return Buffer.from(scenarioBody).equals(Buffer.from(probe.body));
  } catch (_) {
    return false;
  }
}

// `preflight` is injectable so unit tests that drive a mock page can stay
// network-free; production callers use the default real reachability check.
// `logTiming` is injectable for the same reason: tests read the
// `navigate-iframe` line without writing capture-timing.log.
async function loadScenarioInIframe(
  page,
  url,
  {
    background,
    preflight = assertAppPortReachable,
    harnessOrigin,
    logTiming = logCaptureTiming,
    fetchProbe = (probeUrl) => fetchThroughPageContext(page, probeUrl),
  } = {},
) {
  await preflight(url);
  // `undefined` (the default) means "resolve from server-state"; an explicit
  // value (including `null`) is honored as-is so tests can force either path.
  const resolvedHarnessOrigin =
    harnessOrigin !== undefined ? harnessOrigin : resolveHarnessOrigin();
  const navStarted = Date.now();
  const responsePromise = page
    .waitForResponse((response) => isScenarioDocumentResponse(response, url), {
      timeout: 30000,
    })
    .catch(() => null);

  if (resolvedHarnessOrigin) {
    // Navigate the page TOP-LEVEL to the harness document served from the
    // editor's `localhost` origin, so the ancestor document is a secure context
    // and the nested scenario iframe inherits it (the Sveltia-class fix). The
    // inner iframe `src` is still `url`, so the document-response probe above is
    // unchanged.
    const harnessUrl = buildHarnessUrl(resolvedHarnessOrigin, url, background);
    const harnessResponse = await page.goto(harnessUrl, {
      waitUntil: "domcontentloaded",
    });
    // Fail loudly on a fail-closed harness-auth rejection BEFORE the blind 30s
    // `#scenario-frame` wait below. On a non-loopback (0.0.0.0 / cloud) bind the
    // harness control-API route is session-token-gated; a generated
    // `.codeyam/capture.js` (or an editor binary) that predates the `cy_session`
    // cookie injection navigates without a token -> the server refuses the
    // request with 401 -> the harness document never renders -> every component
    // scenario times out on `#scenario-frame` with a generic Playwright error
    // that hides the real cause. Surfacing the 401 here turns that blind timeout
    // into a one-line root cause on the very first failing capture, naming both
    // fixes. (Route/page scenarios navigate top-level to the un-gated app proxy,
    // so they never hit this path.)
    if (harnessResponse && harnessResponse.status() === 401) {
      throw new Error(
        `Capture harness route ${harnessUrl} returned 401 (fail-closed ` +
          `session-token auth on a non-loopback bind). The capture script did not ` +
          `send the \`cy_session\` token — most often a generated ` +
          `\`.codeyam/capture.js\` (or an editor binary) that predates session-token ` +
          `injection. Fixes: refresh the editor binary on this VM, or set ` +
          `\`CODEYAM_INSECURE_BIND=1\` and restart the editor.`,
      );
    }
  } else {
    // Degraded fallback: no resolvable harness origin (server-state missing), so
    // use the legacy in-page harness. The top-level document is then
    // `about:blank` — NOT a secure context — so a secure-context-gated app may
    // refuse to mount, but every non-secure-context scenario captures exactly as
    // before.
    await page.setContent(buildIframeHarness(url, { background }), {
      waitUntil: "domcontentloaded",
    });
  }

  // A wait that times out names itself in the timing line, so a slow
  // navigate-iframe is diagnosable from capture-timing.log alone.
  const logTimedOutWait = (waitingOn) =>
    logTiming("navigate-iframe", {
      elapsedMs: Date.now() - navStarted,
      status: null,
      url,
      waitingOn,
    });

  let frameHandle;
  try {
    frameHandle = await page.waitForSelector("#scenario-frame", {
      state: "attached",
      timeout: 30000,
    });
  } catch (error) {
    logTimedOutWait("frame-selector");
    throw error;
  }
  const frame = await frameHandle.contentFrame();
  if (!frame) {
    throw new Error("Scenario iframe did not attach");
  }

  try {
    await frame.waitForLoadState("load", { timeout: 30000 });
  } catch (error) {
    logTimedOutWait("load");
    throw error;
  }
  const response = await responsePromise;
  if (response) {
    logTiming("navigate-iframe", {
      elapsedMs: Date.now() - navStarted,
      status: response.status(),
      url,
    });
  } else {
    logTimedOutWait("document-response");
  }
  const spaFallback = await detectSpaFallback(response, url, fetchProbe);
  return { frame, response, spaFallback };
}

// Load the scenario as a top-level navigation instead of embedding it in
// the iframe harness. A top-level document is a first-party context, so a
// `SameSite=Lax` session cookie is sent on the navigation — which is what
// auth-gated application routes need to render the authenticated page
// rather than redirecting to /login. The returned `frame` is the page's
// main frame so callers can treat it uniformly with the iframe path
// (`frame.url()`, `frame.evaluate(...)`, `waitForStablePage(page, frame)`).
async function loadScenarioTopLevel(
  page,
  url,
  {
    preflight = assertAppPortReachable,
    fetchProbe = (probeUrl) => fetchThroughPageContext(page, probeUrl),
  } = {},
) {
  await preflight(url);
  const navStarted = Date.now();
  let response;
  try {
    response = await page.goto(url, {
      waitUntil: "load",
      timeout: 30000,
    });
    logCaptureTiming("navigate-toplevel", {
      elapsedMs: Date.now() - navStarted,
      status: response ? response.status() : null,
      url,
    });
  } catch (error) {
    if (error.message && error.message.toLowerCase().includes("timeout")) {
      let parsed = null;
      try {
        parsed = new URL(url);
      } catch (_) {}
      if (parsed) {
        let appPort = null;
        try {
          const statePath = path.join(process.cwd(), ".codeyam", "server-state.json");
          if (fs.existsSync(statePath)) {
            const state = JSON.parse(fs.readFileSync(statePath, "utf8"));
            appPort = state.appPort;
          }
        } catch (_) {}

        if (appPort) {
          let appHealthy = false;
          try {
            await assertAppPortReachable(`http://127.0.0.1:${appPort}/`, { timeoutMs: 500 });
            appHealthy = true;
          } catch (_) {}

          if (appHealthy) {
            throw new Error(
              `proxy navigation timed out: the proxy at 127.0.0.1:${parsed.port} did not respond within 30000ms. app healthy on :${appPort}, proxy dead on :${parsed.port}.`
            );
          } else {
            throw new Error(
              `proxy navigation timed out: the proxy at 127.0.0.1:${parsed.port} did not respond within 30000ms. app also unresponsive on :${appPort}.`
            );
          }
        } else {
          throw new Error(
            `proxy navigation timed out: the proxy at 127.0.0.1:${parsed.port} did not respond within 30000ms. proxy dead/hung?`
          );
        }
      }
    }
    throw error;
  }
  const spaFallback = await detectSpaFallback(response, url, fetchProbe);
  return { frame: page.mainFrame(), response, spaFallback };
}

module.exports = {
  resolveTcpTarget,
  assertAppPortReachable,
  escapeHtmlAttribute,
  buildIframeHarness,
  HARNESS_PATH,
  defaultReadServerState,
  resolveHarnessOrigin,
  buildHarnessUrl,
  isScenarioDocumentResponse,
  SPA_FALLBACK_PROBE_SUFFIX,
  spaFallbackProbeUrl,
  detectSpaFallback,
  loadScenarioInIframe,
  loadScenarioTopLevel,
};

// Pixel-path script: its code and this number both feed the capture pipeline
// id. Bump the number for a change that alters pixels without changing code.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
