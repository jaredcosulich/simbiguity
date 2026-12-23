// Landing page entry point: fetches demos/manifest.json and status/report.json
// in parallel, then mounts the hero, live stats, realism teaser, featured rows
// and full filterable gallery.

import { renderRealismComparisons } from "../../status/realism-section.js";
import { PHOTOREAL, UNUSUAL, resolveFeatured, selectHeroSlides } from "./featured.js";
import { scheduleFrameHostPrefetch } from "./prefetch-frame.js";
import {
  formatGalleryHash,
  mountGallery,
  parseGalleryHash,
  renderFeaturedCard,
} from "./gallery.js";
import { mountHero } from "./hero.js";
import { renderStatStrip, summariseReport } from "./stats.js";

async function fetchJson(url) {
  try {
    const res = await fetch(url, { cache: "no-store" });
    if (!res || !res.ok) return null;
    return await res.json();
  } catch {
    return null;
  }
}

function renderRealismTeaser(report) {
  const section = document.getElementById("realism-teaser");
  const body = document.getElementById("realism-teaser-body");
  if (!section || !body) return;

  const entries = Array.isArray(report?.realism)
    ? report.realism.filter((e) => e && typeof e.slug === "string" && Number.isFinite(e.flip))
    : [];
  if (!entries.length) {
    section.hidden = true;
    return;
  }

  const comparisons = renderRealismComparisons(entries, { imageBase: "status/" });
  if (!comparisons) {
    section.hidden = true;
    return;
  }

  body.replaceChildren(comparisons);
  section.hidden = false;
}

function renderStats(report) {
  const host = document.getElementById("live-stats");
  if (!host) return;
  const summary = summariseReport(report);
  const strip = renderStatStrip(summary);
  if (!strip) {
    host.hidden = true;
    return;
  }
  host.replaceChildren(strip);
  host.hidden = false;
}

function renderFeaturedRow(containerId, items) {
  const host = document.getElementById(containerId);
  if (!host) return;
  host.replaceChildren(...items.map(renderFeaturedCard));
}

async function init() {
  const [manifest, report] = await Promise.all([
    fetchJson("demos/manifest.json"),
    fetchJson("status/report.json"),
  ]);

  const demos = Array.isArray(manifest) ? manifest : [];

  const heroStage = document.getElementById("hero-stage");
  const heroSlides = selectHeroSlides(demos);
  mountHero(heroStage, heroSlides);

  renderStats(report);
  renderRealismTeaser(report);

  renderFeaturedRow("featured-photoreal", resolveFeatured(demos, PHOTOREAL));
  renderFeaturedRow("featured-unusual", resolveFeatured(demos, UNUSUAL));

  const initial = parseGalleryHash(window.location.hash);
  const gallery = mountGallery({
    demos,
    chipsEl: document.getElementById("subject-chips"),
    searchEl: document.getElementById("gallery-search"),
    countEl: document.getElementById("gallery-count"),
    gridEl: document.getElementById("gallery-grid"),
    initialCategory: initial.category,
    initialQuery: initial.query,
    onFilterChange: (state) => {
      const next = formatGalleryHash(state);
      const current = window.location.hash === "#" ? "" : window.location.hash;
      const isGalleryHash = !current || current.includes("=");
      if (isGalleryHash && next !== current) {
        const url = next || `${window.location.pathname}${window.location.search}`;
        window.history.replaceState(null, "", url);
      }
    },
  });

  if (initial.category || initial.query) {
    document.getElementById("demos")?.scrollIntoView({ behavior: "auto" });
  }

  window.addEventListener("hashchange", () => {
    const parsed = parseGalleryHash(window.location.hash);
    if (window.location.hash.includes("=")) {
      gallery.setFilter(parsed);
    }
  });

  scheduleFrameHostPrefetch();
}

init().catch((err) => {
  console.error("Failed to initialise landing page:", err);
});
