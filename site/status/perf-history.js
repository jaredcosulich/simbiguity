// Pure loader, JSONL parser, per-demo series builder, and delta formatter
// for the "Speed & realism by release" status-page section.

/**
 * Resolves `?history=<path>` (same-site relative path only) or `"history/"`,
 * always returning a trailing-slash directory prefix.
 */
export function historyUrl(search = "") {
  const params = new URLSearchParams(String(search || ""));
  const custom = params.get("history");
  let base = "history/";
  if (custom && !/^[a-z]+:|^\/\//i.test(custom)) {
    base = custom;
  }
  return base.endsWith("/") ? base : `${base}/`;
}

/** Reports whether the URL query/hash explicitly focuses Speed & realism by release. */
export function shouldFocusSpeedRealism(search = "", hash = "") {
  const params = new URLSearchParams(String(search || ""));
  return (
    params.has("history") ||
    params.get("view") === "speed-realism" ||
    hash === "#speed-realism"
  );
}

function isValidHeader(h) {
  return (
    h !== null &&
    typeof h === "object" &&
    typeof h.release === "string" &&
    typeof h.commit === "string" &&
    typeof h.at === "string" &&
    typeof h.adapter === "string" &&
    typeof h.viewport === "string"
  );
}

function isNullableFinite(v) {
  return v === null || v === undefined || (typeof v === "number" && Number.isFinite(v));
}

function isValidLine(row) {
  if (row === null || typeof row !== "object" || typeof row.d !== "string" || !row.d) {
    return false;
  }
  if (!isNullableFinite(row.l) || !isNullableFinite(row.p) || !isNullableFinite(row.f)) {
    return false;
  }
  if (row.r !== undefined && !Array.isArray(row.r)) return false;
  if (Array.isArray(row.r) && row.r.some((x) => typeof x !== "string")) return false;
  return true;
}

/**
 * Parses one `site/status/history/<release>.jsonl` document into
 * `{ header, lines }`, returning `null` on any JSON or shape error.
 */
export function parseJsonl(text) {
  if (typeof text !== "string") return null;
  const rawLines = text
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
  if (rawLines.length === 0) return null;

  let header;
  try {
    header = JSON.parse(rawLines[0]);
  } catch {
    return null;
  }
  if (!isValidHeader(header)) return null;

  const lines = [];
  for (let i = 1; i < rawLines.length; i++) {
    let parsed;
    try {
      parsed = JSON.parse(rawLines[i]);
    } catch {
      return null;
    }
    if (!isValidLine(parsed)) return null;
    lines.push({
      d: parsed.d,
      l: parsed.l ?? null,
      p: parsed.p ?? null,
      f: parsed.f ?? null,
      r: Array.isArray(parsed.r) ? parsed.r : [],
    });
  }

  return {
    header: {
      release: header.release,
      commit: header.commit,
      at: header.at,
      adapter: header.adapter,
      viewport: header.viewport,
      runs: Number.isFinite(header.runs) ? header.runs : 0,
      backfilled: Boolean(header.backfilled),
    },
    lines,
  };
}

/** Reports whether two release headers share the same adapter and viewport. */
export function headersComparable(prev, cur) {
  if (!prev || !cur) return false;
  return prev.adapter === cur.adapter && prev.viewport === cur.viewport;
}

/**
 * Fetches `releases.json` and every referenced `<id>.jsonl` file under `base`,
 * returning `{ base, releases, totalBytes }` or `null` on any fetch/shape error.
 */
export async function loadHistory(base = "history/", fetchFn = fetch) {
  const prefix = base.endsWith("/") ? base : `${base}/`;
  try {
    const idxRes = await fetchFn(`${prefix}releases.json`, { cache: "no-store" });
    if (!idxRes || !idxRes.ok) return null;
    const idxText = await idxRes.text();
    const ids = JSON.parse(idxText);
    if (!Array.isArray(ids) || ids.length === 0 || ids.some((id) => typeof id !== "string" || !id)) {
      return null;
    }

    let totalBytes = new TextEncoder().encode(idxText).length;
    const fetched = await Promise.all(
      ids.map(async (id) => {
        const res = await fetchFn(`${prefix}${id}.jsonl`, { cache: "no-store" });
        if (!res || !res.ok) return null;
        const text = await res.text();
        totalBytes += new TextEncoder().encode(text).length;
        const parsed = parseJsonl(text);
        if (!parsed) return null;
        return { id, header: parsed.header, lines: parsed.lines };
      }),
    );

    if (fetched.some((entry) => entry === null)) return null;
    return { base: prefix, releases: fetched, totalBytes };
  } catch {
    return null;
  }
}

/**
 * Groups parsed releases into per-demo time series with `null` gaps and
 * adapter-change gap markers.
 *
 * Returns an object keyed by sorted demo slug:
 * `{ [slug]: { slug, load, p95, flip, flags, loadFlags, p95Flags, flipFlags, adapterGaps, regressed } }`.
 */
export function seriesByDemo(releases) {
  if (!Array.isArray(releases) || releases.length === 0) return {};

  const adapterGaps = releases.map((rel, i) =>
    i > 0 ? !headersComparable(releases[i - 1].header, rel.header) : false,
  );

  const byRelease = releases.map((rel) => {
    const map = new Map();
    for (const row of rel.lines || []) {
      map.set(row.d, row);
    }
    return map;
  });

  const slugSet = new Set();
  for (const map of byRelease) {
    for (const slug of map.keys()) slugSet.add(slug);
  }
  const slugs = [...slugSet].sort();

  const out = {};
  for (const slug of slugs) {
    const load = [];
    const p95 = [];
    const flip = [];
    const flags = [];
    const loadFlags = [];
    const p95Flags = [];
    const flipFlags = [];

    for (let i = 0; i < releases.length; i++) {
      const row = byRelease[i].get(slug);
      load.push(row && Number.isFinite(row.l) ? row.l : null);
      p95.push(row && Number.isFinite(row.p) ? row.p : null);
      flip.push(row && Number.isFinite(row.f) ? row.f : null);
      const r = !adapterGaps[i] && row && Array.isArray(row.r) ? row.r : [];
      flags.push(r);
      loadFlags.push(r.includes("l"));
      p95Flags.push(r.includes("p"));
      flipFlags.push(r.includes("f"));
    }

    const regressed = flags.some((f) => f.length > 0);
    out[slug] = {
      slug,
      load,
      p95,
      flip,
      flags,
      loadFlags,
      p95Flags,
      flipFlags,
      adapterGaps,
      regressed,
    };
  }
  return out;
}

/** Formats a single latest metric value for display in a table cell. */
export function formatMetricValue(val, unit) {
  if (typeof val !== "number" || !Number.isFinite(val)) return "—";
  if (unit === "load-ms") {
    return val >= 1000 ? `${(val / 1000).toFixed(1)} s` : `${Math.round(val)} ms`;
  }
  if (unit === "s") return `${val.toFixed(1)} s`;
  if (unit === "ms") return `${val.toFixed(1)} ms`;
  if (unit === "flip") return val.toFixed(3);
  return String(val);
}

/**
 * Formats a regression transition between `prev` and `cur` for a given unit
 * (`"load-ms"`, `"s"`, `"ms"`, or `"flip"`), e.g. `"2.0 s → 2.6 s (+30%)"`.
 */
export function formatDelta(prev, cur, unit) {
  if (typeof cur !== "number" || !Number.isFinite(cur)) return "";
  if (typeof prev !== "number" || !Number.isFinite(prev)) {
    return formatMetricValue(cur, unit);
  }
  if (unit === "flip") {
    const diff = cur - prev;
    const sign = diff >= 0 ? "+" : "";
    return `${prev.toFixed(3)} → ${cur.toFixed(3)} (${sign}${diff.toFixed(3)})`;
  }
  const pct = prev > 0 ? Math.round(((cur - prev) / prev) * 100) : null;
  const pctText = pct === null ? "" : ` (${pct >= 0 ? "+" : ""}${pct}%)`;
  if (unit === "load-ms") {
    if (Math.max(prev, cur) >= 1000) {
      return `${(prev / 1000).toFixed(1)} s → ${(cur / 1000).toFixed(1)} s${pctText}`;
    }
    return `${Math.round(prev)} ms → ${Math.round(cur)} ms${pctText}`;
  }
  if (unit === "s") {
    return `${prev.toFixed(1)} s → ${cur.toFixed(1)} s${pctText}`;
  }
  if (unit === "ms") {
    return `${prev.toFixed(1)} ms → ${cur.toFixed(1)} ms${pctText}`;
  }
  return `${prev} → ${cur}${pctText}`;
}
