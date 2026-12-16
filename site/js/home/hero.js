// Hero media stage: rotating photoreal stills with reduced-motion support
// and on-demand "Play live" ?embed iframe loading.

import { el } from "../../status/dom.js";
import { observeDemo } from "../../status/lazy-demos.js";
import { demoEmbedUrl } from "../../status/report-view.js";

const ROTATE_MS = 15000;

/** Build the site-root-relative `?embed` URL for a hero slide. */
export function heroEmbedUrl(slide) {
  const demoPath = `demos/${slide.slug}/${slide.scenarioHash || ""}`;
  const raw = demoEmbedUrl({ demo: demoPath });
  return raw ? raw.replace(/^\.\.\//, "") : `demos/${slide.slug}/?embed`;
}

/** Build the stack of hero still image nodes with the first slide active. */
export function renderHeroSlides(slides) {
  return slides.map((slide, i) =>
    el("img", {
      class: i === 0 ? "hero-still active" : "hero-still",
      src: slide.hero,
      alt: `${slide.title} — ${slide.caption}`,
      loading: i === 0 ? "eager" : "lazy",
      decoding: "async",
      "data-slide": slide.slug,
    }),
  );
}

/** Build the slide selector dot buttons for the hero controls bar. */
export function renderHeroDots(slides) {
  return slides.map((slide, i) =>
    el(
      "button",
      {
        type: "button",
        class: i === 0 ? "hero-dot active" : "hero-dot",
        "aria-label": `Show ${slide.title}`,
        "aria-pressed": i === 0 ? "true" : "false",
      },
      el("span", { class: "sr-only" }, slide.title),
    ),
  );
}

/** Build the hero stage caption bar, slide link, dots group, and stop button. */
export function renderHeroControls({ initialSlide, dotButtons, stopLiveBtn }) {
  const titleEl = el("span", { class: "hero-slide-title" }, initialSlide.title);
  const openLinkEl = el(
    "a",
    { class: "hero-slide-open", href: initialSlide.href },
    "Open demo →",
  );
  const controlsBar = el(
    "div",
    { class: "hero-stage-bar" },
    el("div", { class: "hero-stage-caption" }, titleEl, openLinkEl),
    el(
      "div",
      { class: "hero-stage-actions" },
      el("div", { class: "hero-dots", role: "group", "aria-label": "Featured scenes" }, dotButtons),
      stopLiveBtn,
    ),
  );
  return { controlsBar, titleEl, openLinkEl };
}

/** Create a lazy `?embed` iframe element for an active hero slide. */
export function createHeroLiveFrame(slide) {
  return el("iframe", {
    class: "hero-live-frame",
    title: `${slide.title} interactive simulation`,
    "data-src": heroEmbedUrl(slide),
    loading: "lazy",
  });
}

/** Mount the rotating hero still stage and on-demand live iframe switcher. */
export function mountHero(stageEl, slides, {
  windowObj = window,
  observeDemoFn = observeDemo,
} = {}) {
  if (!stageEl || !Array.isArray(slides) || !slides.length) return null;

  let activeIndex = 0;
  let liveActive = false;
  let timer = null;

  const prefersReducedMotion = Boolean(
    windowObj?.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches,
  );

  const imgNodes = renderHeroSlides(slides);
  const liveHost = el("div", { class: "hero-live-host", hidden: true });
  const playBtn = el(
    "button",
    { type: "button", class: "hero-play-btn", "aria-pressed": "false" },
    "▶ Play live",
  );
  const stopLiveBtn = el(
    "button",
    { type: "button", class: "hero-stop-btn", hidden: true },
    "Back to still",
  );
  const dotButtons = renderHeroDots(slides);
  const { controlsBar, titleEl, openLinkEl } = renderHeroControls({
    initialSlide: slides[0],
    dotButtons,
    stopLiveBtn,
  });

  stageEl.replaceChildren(
    el("div", { class: "hero-media-frame" }, ...imgNodes, playBtn, liveHost),
    controlsBar,
  );

  function stopRotation() {
    if (timer !== null) {
      windowObj.clearInterval(timer);
      timer = null;
    }
  }

  function startRotation() {
    if (prefersReducedMotion || slides.length < 2 || liveActive) return;
    stopRotation();
    timer = windowObj.setInterval(() => {
      showSlide((activeIndex + 1) % slides.length);
    }, ROTATE_MS);
  }

  function exitLive() {
    if (!liveActive) return;
    liveActive = false;
    liveHost.replaceChildren();
    liveHost.hidden = true;
    playBtn.hidden = false;
    playBtn.setAttribute("aria-pressed", "false");
    stopLiveBtn.hidden = true;
    startRotation();
  }

  function enterLive() {
    const slide = slides[activeIndex];
    stopRotation();
    liveActive = true;
    const frame = createHeroLiveFrame(slide);
    liveHost.replaceChildren(frame);
    liveHost.hidden = false;
    observeDemoFn(liveHost, frame);
    playBtn.hidden = true;
    playBtn.setAttribute("aria-pressed", "true");
    stopLiveBtn.hidden = false;
  }

  function showSlide(nextIndex) {
    exitLive();
    activeIndex = nextIndex;
    imgNodes.forEach((img, idx) => {
      img.classList.toggle("active", idx === activeIndex);
    });
    dotButtons.forEach((btn, idx) => {
      const isCurrent = idx === activeIndex;
      btn.classList.toggle("active", isCurrent);
      btn.setAttribute("aria-pressed", isCurrent ? "true" : "false");
    });
    const current = slides[activeIndex];
    titleEl.textContent = current.title;
    openLinkEl.setAttribute("href", current.href);
  }

  dotButtons.forEach((btn, idx) => {
    btn.addEventListener("click", () => {
      showSlide(idx);
      startRotation();
    });
  });

  playBtn.addEventListener("click", () => enterLive());
  stopLiveBtn.addEventListener("click", () => exitLive());

  startRotation();

  return {
    showSlide,
    enterLive,
    exitLive,
    destroy: stopRotation,
  };
}
