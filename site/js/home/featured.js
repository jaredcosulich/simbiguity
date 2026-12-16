// Curated featured simulations for the landing page hero and showcase rows.
// Owned by the home page so demo.toml / manifest.json can evolve independently.

export const PHOTOREAL = [
  {
    slug: "flagship-room",
    title: "Flagship period room",
    caption: "Real-dimension joinery, moving cloth and baked global illumination at golden hour.",
    subject: "Light & rendering",
    hero: "demos/flagship-room/hero.png",
    scenarioHash: "#preset=golden",
  },
  {
    slug: "sea",
    title: "Open sea and lakes",
    caption: "JONSWAP spectral waves, whitecap foam and a bobbing buoy under sunset light.",
    subject: "Water",
    hero: "demos/sea/hero.png",
    scenarioHash: "#preset=buoy&t=4.5",
  },
  {
    slug: "landscape",
    title: "Outdoor worlds to the horizon",
    caption: "4 km clipmap terrain, 10,000 instanced boulders and Rayleigh aerial perspective.",
    subject: "Earth & sky",
    hero: "demos/landscape/hero.png",
    scenarioHash: "#hour=17.75",
  },
  {
    slug: "lightning",
    title: "Night lightning storm",
    caption: "Dielectric breakdown leaders branching toward a village spire and protection rods.",
    subject: "Earth & sky",
    hero: "demos/lightning/hero.png",
    scenarioHash: "#scene=storm&eta=2&seed=42&listenerDist=1029&batch=20",
  },
  {
    slug: "caustics",
    title: "Pool floor caustics",
    caption: "Sunlight refracted through live ripples into bright dancing caustic bands.",
    subject: "Water",
    hero: "demos/caustics/hero.png",
    scenarioHash: "#preset=ripples&depth=1.0&sun=75&steps=170&play=0",
  },
  {
    slug: "forest",
    title: "Forests over centuries",
    caption: "Five hundred years of birch, pine and beech competing for canopy light.",
    subject: "Life",
    hero: "demos/forest/hero.png",
    scenarioHash: "#preset=succession&year=300",
  },
  {
    slug: "house",
    title: "Walk through a house",
    caption: "Ten rooms, ten lamps and portal culling that draws only what doorways reveal.",
    subject: "Light & rendering",
    hero: "demos/house/hero.png",
    scenarioHash: "#at=4,-2,-60,0",
  },
  {
    slug: "materials",
    title: "Materials and light",
    caption: "Wood, brass and plaster lit in real lumens, candela and lux with area lights.",
    subject: "Light & rendering",
    hero: "demos/materials/hero.png",
    scenarioHash: "#scene=arealights",
  },
];

export const UNUSUAL = [
  {
    slug: "patterns",
    title: "Animal coat patterns",
    caption: "One Turing reaction–diffusion equation paints spots on the body and rings on the tail.",
    subject: "Life",
    hero: "demos/patterns/hero.png",
    scenarioHash: "#preset=leopard&play=0",
  },
  {
    slug: "ants",
    title: "Ant trails & slime-mould webs",
    caption: "Pheromone bridges and Physarum networks that find shortest paths without a leader.",
    subject: "Life",
    hero: "demos/ants/hero.png",
    scenarioHash: "#scene=slime-mould&steps=220&play=0",
  },
  {
    slug: "fireflies",
    title: "Synchronising fireflies",
    caption: "Pulse-coupled flashes drifting from chaos into unison across a moonlit meadow.",
    subject: "Life",
    hero: "demos/fireflies/hero.png",
    scenarioHash: "#scene=dusk&t=40.2&play=0",
  },
  {
    slug: "bioelectric",
    title: "EEG, MEG & the silent source",
    caption: "Current dipoles inside a 4-shell head model where radial sources vanish from MEG.",
    subject: "Mind & body",
    hero: "demos/bioelectric/hero.png",
    scenarioHash: "#view=head&model=shells&reference=average&angle=90&depth=62&posAngle=20",
  },
  {
    slug: "dunes",
    title: "Migrating sand dunes",
    caption: "Saltating grains organising a flat desert sheet into moving barchan crescents.",
    subject: "Earth & sky",
    hero: "demos/dunes/hero.png",
    scenarioHash: "#scene=barchans&still=1",
  },
  {
    slug: "glaciers",
    title: "Glaciers carving valleys",
    caption: "Millennia of shallow-ice flow and abrasion turning a V-valley into a U-trough.",
    subject: "Earth & sky",
    hero: "demos/glaciers/hero.png",
    scenarioHash: "#scene=carve&still=1",
  },
  {
    slug: "wildfire",
    title: "Hillside wildfire",
    caption: "Rothermel spread racing uphill with wind, dry fuel and ember-jumping firebreaks.",
    subject: "Earth & sky",
    hero: "demos/wildfire/hero.png",
    scenarioHash: "#preset=landscape&t=180&play=0",
  },
  {
    slug: "quakes",
    title: "Earthquakes & resonance",
    caption: "Cutaway fault slip sending P and S waves into 2-, 6- and 20-storey buildings.",
    subject: "Earth & sky",
    hero: "demos/quakes/hero.png",
    scenarioHash: "#scene=town&mag=6.0&steps=46&play=0",
  },
];

export const HERO_SLUGS = ["sea", "flagship-room", "landscape", "lightning", "caustics"];

const HERO_MAP = new Map(
  [...PHOTOREAL, ...UNUSUAL].map((item) => [item.slug, item.hero]),
);

/** Return the curated hero image path for `slug`, or `null` if none exists. */
export function heroImageForSlug(slug) {
  return HERO_MAP.get(slug) ?? null;
}

/**
 * Join curated entries against `manifest`, returning enriched records and
 * dropping any slug missing from the manifest with a warning.
 */
export function resolveFeatured(manifest, list, warn = console.warn) {
  const bySlug = new Map(
    (Array.isArray(manifest) ? manifest : []).map((entry) => [entry.slug, entry]),
  );
  const resolved = [];
  for (const item of Array.isArray(list) ? list : []) {
    const record = bySlug.get(item.slug);
    if (!record) {
      warn(`Featured demo "${item.slug}" was not found in demos/manifest.json`);
      continue;
    }
    resolved.push({
      ...item,
      title: item.title || record.title,
      caption: item.caption || record.description,
      href: `demos/${item.slug}/`,
      manifest: record,
    });
  }
  return resolved;
}

/** Select the rotating hero slides from the resolved photoreal set. */
export function selectHeroSlides(manifest, warn = console.warn) {
  const curated = HERO_SLUGS
    .map((slug) => PHOTOREAL.find((item) => item.slug === slug))
    .filter(Boolean);
  return resolveFeatured(manifest, curated, warn);
}
