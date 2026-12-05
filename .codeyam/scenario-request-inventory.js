// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.7  protocol: 1  build: dc66171758a855274591780b01f7bc52da48ad83  source-sha256: 78f9cfb48701b8f9fb3babe21c1e4454212a3c275b51c0c0735bc0435ed38b52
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

  return {
    recordRequest(url, mocked) {
      if (internal.has(originOf(url))) return;
      groupFor(url, mocked).count += 1;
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

module.exports = { originOf, createRequestInventory };

// Pixel-path script: its code and this number both feed the capture pipeline
// id. Bump the number for a change that alters pixels without changing code.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
