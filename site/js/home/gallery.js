// Pure demo filtering and DOM rendering for featured rows and the full gallery.

import { el } from "../../status/dom.js";
import { categoryForSlug, groupDemos } from "./categories.js";
import { heroImageForSlug } from "./featured.js";

/**
 * Filter demos by subject category and case-insensitive search query.
 * Pure function so it can be unit-tested without a DOM.
 */
export function filterDemos(demos, { category = "", query = "" } = {}) {
  const list = Array.isArray(demos) ? demos : [];
  const activeCategory = category && category !== "All" ? category : "";
  const needle = String(query || "").trim().toLowerCase();

  return list.filter((demo) => {
    const subject = categoryForSlug(demo.slug);
    if (activeCategory && subject !== activeCategory) return false;
    if (!needle) return true;
    const haystack = `${demo.title || ""} ${demo.description || ""} ${demo.slug || ""} ${subject}`.toLowerCase();
    return haystack.includes(needle);
  });
}

/** Return the best card image for a demo: its curated `hero.png` if present, else `thumb.png`. */
export function demoImageSrc(demo) {
  return heroImageForSlug(demo.slug) || `demos/${demo.thumbnail}`;
}

/** Parse `#subject=...&q=...` gallery filters from a URL hash string. */
export function parseGalleryHash(hash) {
  const raw = String(hash || "").replace(/^#/, "");
  if (!raw || !raw.includes("=")) return { category: "", query: "" };
  const params = new URLSearchParams(raw);
  return {
    category: params.get("subject") || "",
    query: params.get("q") || "",
  };
}

/** Format gallery filters into a URL hash string, or empty string when cleared. */
export function formatGalleryHash({ category = "", query = "" }) {
  const params = new URLSearchParams();
  if (category && category !== "All") params.set("subject", category);
  const trimmed = String(query || "").trim();
  if (trimmed) params.set("q", trimmed);
  const s = params.toString();
  return s ? `#${s}` : "";
}

/** Render a large showcase card for one of the two Featured rows. */
export function renderFeaturedCard(item) {
  return el(
    "a",
    { class: "featured-card", href: item.href, "data-slug": item.slug },
    el(
      "div",
      { class: "featured-media" },
      el("img", {
        src: item.hero,
        alt: `${item.title} simulation`,
        loading: "lazy",
        decoding: "async",
      }),
    ),
    el(
      "div",
      { class: "featured-body" },
      el("span", { class: "card-subject" }, item.subject || categoryForSlug(item.slug)),
      el("h3", {}, item.title),
      el("p", {}, item.caption),
    ),
  );
}

/** Render a compact gallery card for the full filterable demo catalog. */
export function renderDemoCard(demo) {
  const subject = categoryForSlug(demo.slug);
  return el(
    "a",
    { class: "demo-card", href: `demos/${demo.slug}/`, "data-slug": demo.slug },
    el(
      "div",
      { class: "demo-media" },
      el("img", {
        src: demoImageSrc(demo),
        alt: `${demo.title} preview`,
        loading: "lazy",
        decoding: "async",
      }),
    ),
    el(
      "div",
      { class: "demo-body" },
      el("span", { class: "card-subject" }, subject),
      el("h3", {}, demo.title),
      el("p", {}, demo.description),
    ),
  );
}

/** Format the gallery result count label for filtered or unfiltered views. */
export function formatGalleryCount({ shown, total, hasFilter }) {
  return hasFilter
    ? `Showing ${shown} of ${total} simulations`
    : `${total} interactive simulations`;
}

/** Build the All + subject filter chip buttons and wire click selection. */
export function renderSubjectChips({
  availableSubjects,
  subjectCounts,
  totalCount,
  activeCategory,
  onSelect,
}) {
  const chips = [
    el(
      "button",
      {
        type: "button",
        class: activeCategory === "" ? "chip active" : "chip",
        "aria-pressed": activeCategory === "" ? "true" : "false",
        "data-subject": "",
      },
      `All (${totalCount})`,
    ),
    ...availableSubjects.map((subject) =>
      el(
        "button",
        {
          type: "button",
          class: activeCategory === subject ? "chip active" : "chip",
          "aria-pressed": activeCategory === subject ? "true" : "false",
          "data-subject": subject,
        },
        `${subject} (${subjectCounts.get(subject)})`,
      ),
    ),
  ];

  for (const chip of chips) {
    chip.addEventListener("click", () => {
      onSelect(chip.dataset?.subject ?? chip.getAttribute?.("data-subject") ?? "");
    });
  }
  return chips;
}

/** Build the friendly empty-search message with a Clear filters action button. */
export function renderEmptyGalleryState({ totalCount, onClear }) {
  const clearBtn = el(
    "button",
    { type: "button", class: "clear-filters" },
    "Clear filters",
  );
  clearBtn.addEventListener("click", onClear);

  return el(
    "div",
    { class: "gallery-empty", role: "status" },
    el("p", { class: "empty-title" }, "No simulations match those filters."),
    el(
      "p",
      { class: "empty-hint" },
      "Try another keyword or subject, or ",
      clearBtn,
      " to browse all ",
      String(totalCount),
      " demos.",
    ),
  );
}

/** Build one grouped subject section containing its heading and card grid. */
export function renderSubjectGroupSection({ subject, demos }) {
  return el(
    "div",
    { class: "subject-group", "data-subject-group": subject },
    el(
      "div",
      { class: "subject-group-head" },
      el("h3", {}, subject),
      el("span", { class: "subject-count" }, `${demos.length}`),
    ),
    el("div", { class: "demo-grid" }, demos.map(renderDemoCard)),
  );
}

/** Mount the interactive filter chips, search box, count label and demo grid. */
export function mountGallery({
  demos,
  chipsEl,
  searchEl,
  countEl,
  gridEl,
  initialCategory = "",
  initialQuery = "",
  onFilterChange = null,
}) {
  const groups = groupDemos(demos);
  const subjectCounts = new Map(groups.map((g) => [g.subject, g.demos.length]));
  const availableSubjects = groups.map((g) => g.subject);

  const state = {
    category: availableSubjects.includes(initialCategory) ? initialCategory : "",
    query: initialQuery || "",
  };

  if (searchEl) searchEl.value = state.query;

  function render() {
    if (chipsEl) {
      const chips = renderSubjectChips({
        availableSubjects,
        subjectCounts,
        totalCount: demos.length,
        activeCategory: state.category,
        onSelect: (subject) => {
          state.category = subject;
          render();
        },
      });
      chipsEl.replaceChildren(...chips);
    }

    const matches = filterDemos(demos, state);
    const hasFilter = Boolean(state.category || state.query.trim());

    if (countEl) {
      countEl.textContent = formatGalleryCount({
        shown: matches.length,
        total: demos.length,
        hasFilter,
      });
    }

    if (!matches.length) {
      gridEl.replaceChildren(
        renderEmptyGalleryState({
          totalCount: demos.length,
          onClear: () => {
            state.category = "";
            state.query = "";
            if (searchEl) searchEl.value = "";
            render();
          },
        }),
      );
    } else if (!hasFilter) {
      gridEl.replaceChildren(...groups.map(renderSubjectGroupSection));
    } else {
      gridEl.replaceChildren(
        el("div", { class: "demo-grid" }, matches.map(renderDemoCard)),
      );
    }

    if (onFilterChange) onFilterChange({ ...state });
  }

  if (searchEl) {
    searchEl.addEventListener("input", () => {
      state.query = searchEl.value;
      render();
    });
  }

  render();
  return {
    setFilter({ category = "", query = "" }) {
      state.category = availableSubjects.includes(category) ? category : "";
      state.query = query || "";
      if (searchEl) searchEl.value = state.query;
      render();
    },
  };
}
