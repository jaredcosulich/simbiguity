// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.7  protocol: 1  build: d961b14a21549c26f2b199c7fefc6ad6864d384d  source-sha256: 9b3fe76ed43e6eabf5ce35b765b2a2f1f5f63140af2045ca9f4c4f21459e8f16
// npm/scenario-browser-state.js — the browser state a capture context starts
// with: the scenario's cookies, request headers, and storage seeds, the codeyam
// capture markers stamped on every same-origin request, and the in-page flag
// that tells a chat surface whether its socket may connect. Split out of
// scenario-check.js, which opens the context and drives the capture.
"use strict";

const fs = require("fs");
const path = require("path");

const { isCrossOriginRequest } = require("./scenario-check-run");

// True when the scenario being captured scripts a `/ws/terminal` transcript or
// a WebSocket stream. Such captures need the REAL `WebSocket` so the server can
// replay the scripted agent state into the frame — `getInitScript` keeps its
// reconnect-silencing stub OFF for them (see the comment there). Read from the
// scenario file by slug (`config.scenarioId`), the same cwd-relative path
// `readStackLoadingMarkers` uses. Defaults to `false` (stub stays on, today's
// behavior) for the scenario-less CLI preview path or any unreadable/parse
// failure, so a missing file never accidentally un-stubs a live terminal.
function scenarioScriptsLiveSocket(config) {
  const slug = config && config.scenarioId;
  if (!slug) return false;
  try {
    const raw = fs.readFileSync(
      path.join(".codeyam", "scenarios", `${slug}.json`),
      "utf8",
    );
    const mocks = (JSON.parse(raw) || {}).mocks || {};
    const transcripts = mocks.transcripts || {};
    const streams = mocks.streams || {};
    return Object.keys(transcripts).length > 0 || Object.keys(streams).length > 0;
  } catch (_) {
    return false;
  }
}

// Return a copy of `headers` with every name in `markerNames` removed.
// Names are matched case-insensitively against the (lowercased) header keys
// Playwright reports. Pure — never mutates its input — so unrelated headers
// (Accept, User-Agent, a scenario's own requestHeaders) survive untouched.
function stripMarkerHeaders(headers, markerNames) {
  const out = { ...headers };
  for (const name of markerNames) {
    delete out[name.toLowerCase()];
  }
  return out;
}

// Apply the scenario's merged `browserState` to a Playwright context and
// stamp the codeyam capture markers on every request the context makes.
//
// Cookies need a concrete URL to bind to (Playwright requires either
// `url` or `domain`+`path`); we derive domain/path from the requested
// capture URL when the scenario didn't pin them. Request headers go
// through `setExtraHTTPHeaders` so every navigation and resource
// request in the context carries them.
//
// Every capture-originated request carries `X-Codeyam-Capture: 1` (and
// `X-Codeyam-Scenario: <slug>` when a scenario is active) so a dev-server
// log can tell the headless capture apart from the operator's own browser
// hitting the same route — they are otherwise indistinguishable. These are
// defaults: a scenario's own `requestHeaders` are merged on top and win,
// so a user can override or clear them.
async function applyBrowserState(context, config) {
  const state = (config && config.browserState) || {};
  const cookies = state.cookies || {};
  const cookieEntries = Object.entries(cookies);
  if (cookieEntries.length > 0) {
    let host = "127.0.0.1";
    try {
      host = new URL(config.url).hostname || host;
    } catch (_) {
      /* fall back to localhost if config.url is malformed */
    }
    const playwrightCookies = cookieEntries.map(([name, raw]) => {
      const descriptor =
        raw && typeof raw === "object" && !Array.isArray(raw) ? raw : {};
      const value = typeof raw === "string" ? raw : descriptor.value || "";
      return {
        name,
        value,
        domain: descriptor.domain || host,
        path: descriptor.path || "/",
        sameSite: descriptor.sameSite || "Lax",
        httpOnly: descriptor.httpOnly === true,
        secure: descriptor.secure === true,
      };
    });
    await context.addCookies(playwrightCookies);
  }
  const codeyamHeaders = {
    "X-Codeyam-Capture": "1",
    ...(config && config.scenarioId
      ? { "X-Codeyam-Scenario": config.scenarioId }
      : {}),
  };
  // Scenario `requestHeaders` are merged last so a user value overrides
  // the codeyam default (e.g. setting `X-Codeyam-Capture: "0"` as an
  // escape hatch). `codeyamHeaders` always has at least the capture marker,
  // so this fires on every capture — including ones with no browserState.
  const headers = { ...codeyamHeaders, ...(state.requestHeaders || {}) };
  if (Object.keys(headers).length > 0) {
    await context.setExtraHTTPHeaders(headers);
  }

  // Tell the page it is under capture, before any app script runs. Browsers do
  // not let page JS set headers on a WebSocket handshake, so the
  // `X-Codeyam-Capture` header above cannot reach `/ws/terminal` — this flag is
  // how a chat surface learns to render a placeholder instead of opening a
  // socket, and how it knows to mark the socket it does open. Landing first
  // also means app code cannot spoof it.
  //
  // `liveSocket` mirrors `scenarioScriptsLiveSocket`: the page's WebSocket is
  // only left un-stubbed when the scenario scripts a transcript or a stream.
  // The page needs BOTH bits, because the right behavior differs:
  //
  //   liveSocket true  — connect. The server replays the scripted transcript
  //                      (a real conversation in the screenshot), or refuses
  //                      the spawn if none matched. These are the scenarios
  //                      that could reach a real agent, so they are the ones
  //                      the server-side refusal actually guards.
  //   liveSocket false — the harness stubs the socket, so a connect can never
  //                      reach the server and never gets refused; it just
  //                      retries and bakes a varying "Reconnecting… (attempt N
  //                      of 15)" counter into the screenshot. Don't connect.
  //
  // Registered UNCONDITIONALLY, not inside the storage branch below: every
  // capture needs it, for the same reason `codeyamHeaders` is always present.
  await context.addInitScript(
    (liveSocket) => {
      try {
        window.__codeyamCapture = true;
        window.__codeyamCaptureLiveSocket = liveSocket;
      } catch (_) {
        // Never fail a capture over the marker; the server-side refusal is the
        // load-bearing half and does not depend on this.
      }
    },
    scenarioScriptsLiveSocket(config),
  );

  // Strip the codeyam capture markers (and any scenario request headers) from
  // CROSS-ORIGIN requests. setExtraHTTPHeaders applies context-wide, so the
  // custom `X-Codeyam-*` headers ride along on third-party subresource
  // requests (Google Fonts, CDNs, external APIs) too — and a non-safelisted
  // request header forces a CORS preflight those hosts reject
  // (`Request header field x-codeyam-capture is not allowed`), which fails the
  // whole capture. The markers are only meaningful to the app's OWN dev server
  // (same-origin), so re-send cross-origin requests without them. Same-origin
  // requests are never matched here, so dev-module/HMR loading is untouched.
  let appOrigin = null;
  try {
    appOrigin = new URL(config.url).origin;
  } catch (_) {
    /* malformed capture URL — skip the cross-origin guard entirely */
  }
  if (appOrigin && typeof context.route === "function") {
    // Only the codeyam markers are stripped — a scenario's own requestHeaders
    // are the author's deliberate choice and left intact.
    const markerNames = Object.keys(codeyamHeaders);
    await context.route(
      (url) => isCrossOriginRequest(url, appOrigin),
      async (route) => {
        const reqHeaders = stripMarkerHeaders(route.request().headers(), markerNames);
        await route.continue({ headers: reqHeaders });
      },
    );
  }

  // Seed the scenario's `browserState.localStorage` / `.sessionStorage` into
  // the page before any app JS runs. Storage-gated UI (first-run banners,
  // dismissed-prompt flags, persisted view state) is otherwise
  // uncontrollable at capture time. Playwright serializes the function and
  // its arg into the page context, so the function body must not close over
  // outer variables. Only registered when the scenario actually carries
  // storage, preserving the pre-storage capture context for everyone else.
  const localStorageSeed = state.localStorage || {};
  const sessionStorageSeed = state.sessionStorage || {};
  if (
    Object.keys(localStorageSeed).length > 0 ||
    Object.keys(sessionStorageSeed).length > 0
  ) {
    await context.addInitScript(
      (storage) => {
        try {
          for (const [key, value] of Object.entries(storage.local)) {
            window.localStorage.setItem(key, value);
          }
          for (const [key, value] of Object.entries(storage.session)) {
            window.sessionStorage.setItem(key, value);
          }
        } catch (_) {
          // Storage unavailable (sandboxed/opaque origin) — the seed is
          // best-effort; never fail the capture over it.
        }
      },
      { local: localStorageSeed, session: sessionStorageSeed },
    );
  }
}

module.exports = {
  scenarioScriptsLiveSocket,
  stripMarkerHeaders,
  applyBrowserState,
};

// Pixel-path script: its code and this number both feed the capture pipeline
// id. Bump the number for a change that alters pixels without changing code.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
