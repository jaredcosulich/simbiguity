// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.30  protocol: 1  build: 2cd6f9e5bb833b6462622f5f8d273d83f2611ae2  source-sha256: e1564e6e1765d045fd2673de67aef52179287e29ecf7585aab5b61081805a7ec
// The capture's request inventory: every request the page made, grouped by
// origin, so a report can say which hosts a scenario actually talked to. Split
// out of `scenario-mocks.js`, which composes it into the mock observer; it is
// purely observational and never changes which requests are intercepted.

// The origin half of a URL, or the raw string when it will not parse. Grouping
// by origin is what turns twenty tile URLs into one readable line.
function originOf(url) {
  try {
    return new URL(url).origin;
  } catch {
    return url;
  }
}

// Every request the page made, collapsed to one row per `(origin, mocked)` pair.
// A full URL list is noise (twenty tile URLs); origin + count + a representative
// URL is the line that ends a "why is this page blank" misdiagnosis.
//
// `internalOrigins` are the capture's own infrastructure (the editor-served
// harness page on the control port). Requests to them are not the app's traffic,
// so they are never recorded: reporting them as unmocked externals buried real
// third-party rows under one false row per scenario, and flagging them
// same-origin instead would hand them to the unmocked-route self-heal.
function createRequestInventory(appOrigin, internalOrigins = []) {
  // Keyed by `origin|mocked` rather than origin alone: an origin serving both a
  // mocked API call and unmocked sub-resources would otherwise collapse into one
  // row whose `mocked` flag is a coin toss.
  const groups = new Map();
  const internal = new Set((internalOrigins || []).filter(Boolean));

  function groupFor(url, mocked) {
    const origin = originOf(url);
    const groupKey = `${origin}|${mocked ? "mocked" : "unmocked"}`;
    let row = groups.get(groupKey);
    if (!row) {
      row = {
        origin,
        count: 0,
        sampleUrl: url,
        mocked: !!mocked,
        failed: false,
        // `false` when the capture URL did not parse — the caller then has no
        // origin to compare against, and treating everything as cross-origin
        // over-reports rather than hiding a request.
        sameOrigin: !!appOrigin && origin === appOrigin,
      };
      groups.set(groupKey, row);
    }
    return row;
  }

  // Same-origin data reads the live server answered, once per path, in the
  // order the page first made them. See `liveServedRouteFrom`.
  const liveServed = new Map();

  return {
    recordRequest(url, mocked) {
      if (internal.has(originOf(url))) return;
      groupFor(url, mocked).count += 1;
    },
    recordResponse({ method, url, status, resourceType, mocked }) {
      const origin = originOf(url);
      if (internal.has(origin)) return;
      const route = liveServedRouteFrom({
        method,
        url,
        status,
        resourceType,
        mocked,
        sameOrigin: !!appOrigin && origin === appOrigin,
      });
      if (route && !liveServed.has(route.path)) liveServed.set(route.path, route);
    },
    get liveServedRoutes() {
      return [...liveServed.values()];
    },
    recordFailure(url, mocked) {
      if (internal.has(originOf(url))) return;
      groupFor(url, mocked).failed = true;
    },
    // Busiest origin first — the one worth explaining leads the report.
    get groups() {
      return [...groups.values()].sort(
        (a, b) => b.count - a.count || a.origin.localeCompare(b.origin),
      );
    },
  };
}

// The browser's own classification of a request that carries app data rather
// than the app's code, styles, media or dev-server channels: `fetch` and `xhr`
// are programmatic calls, while `document`, `script`, `stylesheet`, `image`,
// `font` and `media` are the page and its assets, and `websocket` /
// `eventsource` are what dev servers run HMR over. Keyed on Playwright's
// `resourceType()` instead of a path prefix, because a stack's API prefix is
// not always `/api/`.
const API_RESOURCE_TYPES = new Set(["fetch", "xhr"]);

// The live-served row for one response, or null when it is not one: a
// same-origin, API-shaped `GET` that no declared mock answered and that the
// live server answered with a 2xx/3xx. That answer is this host's state at
// capture time, so the frame depends on it. A 4xx is not a row here; it
// travels in `unmockedRoutes`, the `stub-unmocked-routes` self-heal set, which
// must never start stubbing healthy routes.
function liveServedRouteFrom({ method, url, status, resourceType, mocked, sameOrigin }) {
  if (mocked || !sameOrigin) return null;
  if (String(method).toUpperCase() !== "GET") return null;
  if (!API_RESOURCE_TYPES.has(resourceType)) return null;
  if (!(status >= 200 && status < 400)) return null;
  let path = url;
  try {
    path = new URL(url).pathname;
  } catch {
    /* malformed URL — fall back to the raw string for the mock key */
  }
  return { method: "GET", path, status };
}

module.exports = { originOf, createRequestInventory, liveServedRouteFrom };

// Pixel-path script: its code and this number both feed the capture pipeline
// id. Bump the number for a change that alters pixels without changing code.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
