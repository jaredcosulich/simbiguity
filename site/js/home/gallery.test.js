import assert from "node:assert/strict";
import { before, describe, it } from "node:test";

class FakeNode {}
class FakeText extends FakeNode {
  constructor(text) {
    super();
    this.textContent = text;
  }
}
class FakeElement extends FakeNode {
  constructor(tag) {
    super();
    this.tagName = tag;
    this.className = "";
    this.attributes = {};
    this.dataset = {};
    this.children = [];
    this.listeners = new Map();
    this.value = "";
    this.textContent = "";
  }
  setAttribute(k, v) {
    this.attributes[k] = String(v);
    if (k.startsWith("data-")) {
      const key = k.slice(5).replace(/-([a-z])/g, (_, c) => c.toUpperCase());
      this.dataset[key] = String(v);
    }
  }
  getAttribute(k) {
    return this.attributes[k] ?? null;
  }
  append(child) {
    this.children.push(child);
  }
  replaceChildren(...nodes) {
    this.children = nodes.flat();
  }
  addEventListener(type, fn) {
    const list = this.listeners.get(type) || [];
    list.push(fn);
    this.listeners.set(type, list);
  }
  dispatch(type) {
    for (const fn of this.listeners.get(type) || []) fn();
  }
}

function collectText(node) {
  if (Array.isArray(node)) return node.map(collectText).join("");
  if (node instanceof FakeText) return node.textContent;
  if (!(node instanceof FakeElement)) return "";
  return node.children.length ? node.children.map(collectText).join("") : node.textContent;
}

function findAll(node, predicate) {
  if (Array.isArray(node)) return node.flatMap((n) => findAll(n, predicate));
  if (!(node instanceof FakeElement)) return [];
  const here = predicate(node) ? [node] : [];
  return here.concat(node.children.flatMap((c) => findAll(c, predicate)));
}

const SAMPLE_DEMOS = [
  {
    slug: "sea",
    title: "Open sea and lakes",
    description: "JONSWAP spectral ocean waves and foam",
    thumbnail: "sea/thumb.png",
  },
  {
    slug: "lightning",
    title: "Night lightning storm",
    description: "Dielectric breakdown branching leaders",
    thumbnail: "lightning/thumb.png",
  },
  {
    slug: "weather",
    title: "Atmosphere and weather",
    description: "Coriolis wind belts and frontal storms",
    thumbnail: "weather/thumb.png",
  },
  {
    slug: "ciphers",
    title: "Classical ciphers",
    description: "Enigma rotor stepping and frequency analysis",
    thumbnail: "ciphers/thumb.png",
  },
];

let filterDemos;
let demoImageSrc;
let parseGalleryHash;
let formatGalleryHash;
let formatGalleryCount;
let renderFeaturedCard;
let renderDemoCard;
let renderSubjectChips;
let renderEmptyGalleryState;
let renderSubjectGroupSection;
let mountGallery;

before(async () => {
  globalThis.Node = FakeNode;
  globalThis.document = {
    createElement: (tag) => new FakeElement(tag),
    createTextNode: (text) => new FakeText(text),
  };
  ({
    filterDemos,
    demoImageSrc,
    parseGalleryHash,
    formatGalleryHash,
    formatGalleryCount,
    renderFeaturedCard,
    renderDemoCard,
    renderSubjectChips,
    renderEmptyGalleryState,
    renderSubjectGroupSection,
    mountGallery,
  } = await import("./gallery.js"));
});

describe("filterDemos", () => {
  // Unfiltered calls or category All return every demo unchanged.
  it("returns all demos when no filter or All category is active", () => {
    assert.equal(filterDemos(SAMPLE_DEMOS).length, 4);
    assert.equal(filterDemos(SAMPLE_DEMOS, { category: "All", query: "   " }).length, 4);
  });

  // Category filtering returns only demos mapped to that subject.
  it("filters demos by subject category", () => {
    const earth = filterDemos(SAMPLE_DEMOS, { category: "Earth & sky" });
    assert.deepEqual(
      earth.map((d) => d.slug),
      ["lightning", "weather"],
    );
  });

  // Query search matches title, description, slug, and subject case-insensitively.
  it("matches query against title description slug and subject case-insensitively", () => {
    assert.deepEqual(
      filterDemos(SAMPLE_DEMOS, { query: "JONSWAP" }).map((d) => d.slug),
      ["sea"],
    );
    assert.deepEqual(
      filterDemos(SAMPLE_DEMOS, { query: "enigma" }).map((d) => d.slug),
      ["ciphers"],
    );
    assert.deepEqual(
      filterDemos(SAMPLE_DEMOS, { query: "EARTH & SKY" }).map((d) => d.slug),
      ["lightning", "weather"],
    );
  });

  // Combining category and query intersects both predicates and handles non-arrays.
  it("intersects category and query filters and handles invalid lists", () => {
    const hits = filterDemos(SAMPLE_DEMOS, { category: "Earth & sky", query: "coriolis" });
    assert.deepEqual(
      hits.map((d) => d.slug),
      ["weather"],
    );
    assert.deepEqual(filterDemos(null, { query: "sea" }), []);
  });
});

describe("demoImageSrc", () => {
  // Featured demos use their curated hero.png while others use their manifest thumbnail.
  it("prefers curated hero image when present and falls back to thumbnail", () => {
    assert.equal(demoImageSrc(SAMPLE_DEMOS[0]), "demos/sea/hero.png");
    assert.equal(demoImageSrc(SAMPLE_DEMOS[2]), "demos/weather/thumb.png");
  });
});

describe("gallery hash serialization", () => {
  // parseGalleryHash extracts subject and query and ignores non-filter section anchors.
  it("parses subject and query hashes and ignores plain section anchors", () => {
    assert.deepEqual(parseGalleryHash("#subject=Earth+%26+sky&q=storm"), {
      category: "Earth & sky",
      query: "storm",
    });
    assert.deepEqual(parseGalleryHash("#q=waves"), { category: "", query: "waves" });
    assert.deepEqual(parseGalleryHash("#demos"), { category: "", query: "" });
    assert.deepEqual(parseGalleryHash(""), { category: "", query: "" });
  });

  // formatGalleryHash omits All and blank queries and round-trips through parseGalleryHash.
  it("formats and round-trips filter hashes", () => {
    assert.equal(formatGalleryHash({ category: "All", query: "   " }), "");
    const encoded = formatGalleryHash({ category: "Earth & sky", query: "  storm " });
    assert.deepEqual(parseGalleryHash(encoded), { category: "Earth & sky", query: "storm" });
  });
});

describe("formatGalleryCount", () => {
  // Displays total count when unfiltered and shown-of-total when filtered.
  it("formats filtered and unfiltered count copy", () => {
    assert.equal(
      formatGalleryCount({ shown: 76, total: 76, hasFilter: false }),
      "76 interactive simulations",
    );
    assert.equal(
      formatGalleryCount({ shown: 14, total: 76, hasFilter: true }),
      "Showing 14 of 76 simulations",
    );
    assert.equal(
      formatGalleryCount({ shown: 0, total: 76, hasFilter: true }),
      "Showing 0 of 76 simulations",
    );
  });
});

describe("gallery DOM renderers", () => {
  // renderFeaturedCard and renderDemoCard render lazy images, subject labels, and links.
  it("renders featured and catalog cards with lazy images", () => {
    const featured = renderFeaturedCard({
      slug: "sea",
      title: "Open sea",
      caption: "Spectral waves",
      subject: "Water",
      hero: "demos/sea/hero.png",
      href: "demos/sea/",
    });
    assert.equal(featured.tagName, "a");
    assert.equal(featured.attributes.href, "demos/sea/");
    const featImg = findAll(featured, (n) => n.tagName === "img")[0];
    assert.equal(featImg.attributes.src, "demos/sea/hero.png");
    assert.equal(featImg.attributes.loading, "lazy");

    const card = renderDemoCard(SAMPLE_DEMOS[2]);
    assert.equal(card.attributes.href, "demos/weather/");
    const demoImg = findAll(card, (n) => n.tagName === "img")[0];
    assert.equal(demoImg.attributes.src, "demos/weather/thumb.png");
  });

  // Sub-components render chips, empty state with clear callback, and subject groups.
  it("renders subject chips empty state and subject group sections", () => {
    let selected = null;
    const chips = renderSubjectChips({
      availableSubjects: ["Water", "Earth & sky"],
      subjectCounts: new Map([
        ["Water", 1],
        ["Earth & sky", 2],
      ]),
      totalCount: 3,
      activeCategory: "Water",
      onSelect: (subject) => {
        selected = subject;
      },
    });
    assert.equal(chips.length, 3);
    assert.equal(chips[1].className, "chip active");
    chips[2].dispatch("click");
    assert.equal(selected, "Earth & sky");

    let cleared = false;
    const empty = renderEmptyGalleryState({
      totalCount: 4,
      onClear: () => {
        cleared = true;
      },
    });
    const clearBtn = findAll(empty, (n) => n.tagName === "button")[0];
    assert.equal(collectText(clearBtn), "Clear filters");
    clearBtn.dispatch("click");
    assert.equal(cleared, true);

    const group = renderSubjectGroupSection({
      subject: "Earth & sky",
      demos: SAMPLE_DEMOS.slice(1, 3),
    });
    assert.equal(group.attributes["data-subject-group"], "Earth & sky");
    assert.equal(findAll(group, (n) => n.className === "demo-card").length, 2);
  });
});

describe("mountGallery", () => {
  // Mounts grouped demos, filters on chip click and search input, and clears empty states.
  it("mounts interactive filtering empty state and setFilter API", () => {
    const chipsEl = new FakeElement("div");
    const searchEl = new FakeElement("input");
    const countEl = new FakeElement("p");
    const gridEl = new FakeElement("div");
    const filterHistory = [];

    const api = mountGallery({
      demos: SAMPLE_DEMOS,
      chipsEl,
      searchEl,
      countEl,
      gridEl,
      onFilterChange: (state) => filterHistory.push(state),
    });

    assert.equal(countEl.textContent, "4 interactive simulations");
    assert.equal(findAll(gridEl, (n) => n.className === "subject-group").length, 3);

    const earthChip = chipsEl.children.find((c) => c.dataset.subject === "Earth & sky");
    earthChip.dispatch("click");
    assert.equal(countEl.textContent, "Showing 2 of 4 simulations");
    assert.equal(findAll(gridEl, (n) => n.className === "demo-card").length, 2);

    searchEl.value = "zzzz-no-match";
    searchEl.dispatch("input");
    assert.equal(countEl.textContent, "Showing 0 of 4 simulations");
    const clearBtn = findAll(gridEl, (n) => n.className === "clear-filters")[0];
    assert.ok(clearBtn);
    clearBtn.dispatch("click");
    assert.equal(searchEl.value, "");
    assert.equal(countEl.textContent, "4 interactive simulations");

    api.setFilter({ category: "Unknown", query: "enigma" });
    assert.equal(countEl.textContent, "Showing 1 of 4 simulations");
    assert.equal(filterHistory.at(-1).category, "");
    assert.equal(filterHistory.at(-1).query, "enigma");
  });
});
