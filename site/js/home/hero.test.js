import assert from "node:assert/strict";
import { before, describe, it } from "node:test";

class FakeNode {}
class FakeText extends FakeNode {
  constructor(text) {
    super();
    this.textContent = text;
  }
}
class FakeClassList {
  constructor(element) {
    this.element = element;
  }
  toggle(token, force) {
    const set = new Set(this.element.className.split(/\s+/).filter(Boolean));
    const shouldAdd = force === undefined ? !set.has(token) : Boolean(force);
    if (shouldAdd) set.add(token);
    else set.delete(token);
    this.element.className = [...set].join(" ");
  }
  contains(token) {
    return this.element.className.split(/\s+/).includes(token);
  }
}
class FakeElement extends FakeNode {
  constructor(tag) {
    super();
    this.tagName = tag;
    this.className = "";
    this.attributes = {};
    this.children = [];
    this.listeners = new Map();
    this.hidden = false;
    this.textContent = "";
    this.classList = new FakeClassList(this);
  }
  setAttribute(k, v) {
    this.attributes[k] = String(v);
    if (k === "hidden") this.hidden = true;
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

function findAll(node, predicate) {
  if (Array.isArray(node)) return node.flatMap((n) => findAll(n, predicate));
  if (!(node instanceof FakeElement)) return [];
  const here = predicate(node) ? [node] : [];
  return here.concat(node.children.flatMap((c) => findAll(c, predicate)));
}

const SLIDES = [
  {
    slug: "sea",
    title: "Open sea and lakes",
    caption: "JONSWAP spectral waves",
    hero: "demos/sea/hero.png",
    href: "demos/sea/",
    scenarioHash: "#preset=buoy&t=4.5",
  },
  {
    slug: "flagship-room",
    title: "Flagship period room",
    caption: "Real-dimension joinery",
    hero: "demos/flagship-room/hero.png",
    href: "demos/flagship-room/",
    scenarioHash: "#preset=golden",
  },
];

let heroEmbedUrl;
let renderHeroSlides;
let renderHeroDots;
let renderHeroControls;
let createHeroLiveFrame;
let mountHero;

before(async () => {
  globalThis.window = {};
  globalThis.Node = FakeNode;
  globalThis.document = {
    createElement: (tag) => new FakeElement(tag),
    createTextNode: (text) => new FakeText(text),
  };
  ({
    heroEmbedUrl,
    renderHeroSlides,
    renderHeroDots,
    renderHeroControls,
    createHeroLiveFrame,
    mountHero,
  } = await import("./hero.js"));
});

describe("heroEmbedUrl", () => {
  // Strips status-relative prefixes and preserves scenario hashes in embed URLs.
  it("builds site-root embed URLs with and without scenario hashes", () => {
    assert.equal(heroEmbedUrl(SLIDES[0]), "demos/sea/?embed#preset=buoy&t=4.5");
    assert.equal(heroEmbedUrl({ slug: "caustics" }), "demos/caustics/?embed");
  });
});

describe("hero sub-components", () => {
  // Builds still images, selector dots, stage controls bar, and lazy live iframe.
  it("renders hero slides dots controls and live iframe", () => {
    const imgs = renderHeroSlides(SLIDES);
    assert.equal(imgs.length, 2);
    assert.equal(imgs[0].className, "hero-still active");
    assert.equal(imgs[0].attributes.loading, "eager");
    assert.equal(imgs[1].attributes.loading, "lazy");

    const dots = renderHeroDots(SLIDES);
    assert.equal(dots.length, 2);
    assert.equal(dots[0].attributes["aria-pressed"], "true");
    assert.equal(dots[1].attributes["aria-pressed"], "false");

    const stopBtn = new FakeElement("button");
    const { controlsBar, titleEl, openLinkEl } = renderHeroControls({
      initialSlide: SLIDES[0],
      dotButtons: dots,
      stopLiveBtn: stopBtn,
    });
    assert.equal(controlsBar.className, "hero-stage-bar");
    assert.equal(openLinkEl.attributes.href, "demos/sea/");
    assert.ok(titleEl);

    const frame = createHeroLiveFrame(SLIDES[1]);
    assert.equal(frame.tagName, "iframe");
    assert.equal(frame.attributes["data-src"], "demos/flagship-room/?embed#preset=golden");
  });
});

describe("mountHero", () => {
  // Missing stage element or empty slide list returns null safely.
  it("returns null when stage or slides are missing", () => {
    assert.equal(mountHero(null, SLIDES), null);
    assert.equal(mountHero(new FakeElement("div"), []), null);
  });

  // Clicking dots switches slides and Play live mounts a lazy iframe via observeDemoFn.
  it("switches slides and toggles live embed iframe on demand", () => {
    const stage = new FakeElement("div");
    const observed = [];
    let intervalCallback = null;
    let clearedId = null;
    const fakeWindow = {
      matchMedia: () => ({ matches: false }),
      setInterval: (fn) => {
        intervalCallback = fn;
        return 7;
      },
      clearInterval: (id) => {
        clearedId = id;
      },
    };

    const api = mountHero(stage, SLIDES, {
      windowObj: fakeWindow,
      observeDemoFn: (host, frame) => observed.push({ host, frame }),
    });

    assert.ok(typeof intervalCallback === "function");
    const dots = findAll(stage, (n) => n.tagName === "button" && n.className.includes("hero-dot"));
    dots[1].dispatch("click");
    const imgs = findAll(stage, (n) => n.tagName === "img");
    assert.equal(imgs[1].classList.contains("active"), true);
    assert.equal(imgs[0].classList.contains("active"), false);

    const playBtn = findAll(stage, (n) => n.className === "hero-play-btn")[0];
    playBtn.dispatch("click");
    assert.equal(observed.length, 1);
    assert.equal(observed[0].frame.attributes["data-src"], "demos/flagship-room/?embed#preset=golden");
    assert.equal(playBtn.hidden, true);
    assert.equal(clearedId, 7);

    const stopBtn = findAll(stage, (n) => n.className === "hero-stop-btn")[0];
    stopBtn.dispatch("click");
    assert.equal(playBtn.hidden, false);
    assert.equal(stopBtn.hidden, true);

    api.destroy();
  });

  // Reduced-motion preference prevents automatic slide rotation timers from starting.
  it("honors prefers-reduced-motion by disabling auto-rotation", () => {
    const stage = new FakeElement("div");
    let intervalCalls = 0;
    const fakeWindow = {
      matchMedia: () => ({ matches: true }),
      setInterval: () => {
        intervalCalls += 1;
        return 1;
      },
      clearInterval: () => {},
    };

    mountHero(stage, SLIDES, { windowObj: fakeWindow, observeDemoFn: () => {} });
    assert.equal(intervalCalls, 0);
  });
});
