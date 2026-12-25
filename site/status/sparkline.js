// Pure inline SVG sparkline builder for per-release performance history.
// Draws contiguous polylines with gaps at null values or adapter changes,
// red dots on flagged regression points, and an optional end-value label.

export const SVG_NS = "http://www.w3.org/2000/svg";

function svgEl(tag, attrs = {}, text = null) {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === null || v === undefined || v === false) continue;
    node.setAttribute(k, String(v));
  }
  if (text !== null && text !== undefined) {
    node.textContent = String(text);
  }
  return node;
}

function buildScale(list, finite, plotLeft, plotRight, plotTop, plotBottom) {
  let min = finite[0];
  let max = finite[0];
  for (const v of finite) {
    if (v < min) min = v;
    if (v > max) max = v;
  }
  const span = max - min;
  const n = list.length;
  const xAt = (i) =>
    n <= 1 ? (plotLeft + plotRight) / 2 : plotLeft + (i / (n - 1)) * (plotRight - plotLeft);
  const yAt = (v) =>
    span === 0 ? (plotTop + plotBottom) / 2 : plotBottom - ((v - min) / span) * (plotBottom - plotTop);
  return { xAt, yAt };
}

function collectSegmentsAndGaps(svg, list, gaps, xAt, yAt, height) {
  const segments = [];
  let current = [];
  let lastValidIndex = -1;

  for (let i = 0; i < list.length; i++) {
    const v = list[i];
    const hasVal = typeof v === "number" && Number.isFinite(v);
    if (gaps[i] && i > 0) {
      if (current.length > 0) {
        segments.push(current);
        current = [];
      }
      const gapX = ((xAt(i - 1) + xAt(i)) / 2).toFixed(1);
      svg.append(
        svgEl("line", {
          class: "spark-gap",
          x1: gapX,
          y1: "1.5",
          x2: gapX,
          y2: (height - 1.5).toFixed(1),
          "stroke-dasharray": "2 2",
          "data-gap-index": i,
        }),
      );
    }
    if (!hasVal) {
      if (current.length > 0) {
        segments.push(current);
        current = [];
      }
      continue;
    }
    current.push({ i, x: xAt(i), y: yAt(v) });
    lastValidIndex = i;
  }
  if (current.length > 0) segments.push(current);
  return { segments, lastValidIndex };
}

function appendSeriesPaths(svg, segments) {
  for (const seg of segments) {
    if (seg.length >= 2) {
      const points = seg.map((p) => `${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(" ");
      svg.append(svgEl("polyline", { class: "spark-line", fill: "none", points }));
    } else if (seg.length === 1) {
      const p = seg[0];
      svg.append(
        svgEl("circle", {
          class: "spark-point",
          cx: p.x.toFixed(1),
          cy: p.y.toFixed(1),
          r: "1.8",
        }),
      );
    }
  }
}

function appendPlotDots(svg, list, flags, gaps, xAt, yAt, lastValidIndex) {
  for (let i = 0; i < list.length; i++) {
    const v = list[i];
    if (typeof v !== "number" || !Number.isFinite(v)) continue;
    const isRegressed = Boolean(flags[i]) && !gaps[i];
    if (isRegressed) {
      svg.append(
        svgEl("circle", {
          class: "spark-regression",
          cx: xAt(i).toFixed(1),
          cy: yAt(v).toFixed(1),
          r: "3",
          fill: "var(--fail, #e03131)",
          "data-regression-index": i,
        }),
      );
    } else if (i === lastValidIndex) {
      svg.append(
        svgEl("circle", {
          class: "spark-end",
          cx: xAt(i).toFixed(1),
          cy: yAt(v).toFixed(1),
          r: "2",
        }),
      );
    }
  }
}

/**
 * Builds an inline SVG sparkline for `values` (`Array<number | null>`) and
 * parallel `flags` (`Array<boolean>`).
 *
 * Options:
 * - `width` (default 96) and `height` (default 20)
 * - `gaps`: optional boolean array where `gaps[i]` marks an adapter/viewport change before index `i`
 * - `endLabel`: optional string rendered as an SVG `<text class="spark-label">`
 * - `ariaLabel`: accessible label on the `<svg>` element
 */
export function sparkline(
  values,
  flags = [],
  { width = 96, height = 20, gaps = [], endLabel = null, ariaLabel = "" } = {},
) {
  const list = Array.isArray(values) ? values : [];
  const labelSpace = endLabel ? 34 : 0;
  const plotLeft = 4;
  const plotRight = Math.max(plotLeft + 4, width - 4 - labelSpace);
  const plotTop = 3.5;
  const plotBottom = Math.max(plotTop + 2, height - 3.5);

  const svg = svgEl("svg", {
    class: "spark",
    width,
    height,
    viewBox: `0 0 ${width} ${height}`,
    role: "img",
    "aria-label": ariaLabel || (endLabel ? `Trend ending at ${endLabel}` : "Release trend"),
  });

  const finite = list.filter((v) => typeof v === "number" && Number.isFinite(v));
  if (finite.length === 0) {
    svg.append(
      svgEl("line", {
        class: "spark-empty",
        x1: plotLeft,
        y1: (height / 2).toFixed(1),
        x2: plotRight,
        y2: (height / 2).toFixed(1),
      }),
    );
    return svg;
  }

  const { xAt, yAt } = buildScale(list, finite, plotLeft, plotRight, plotTop, plotBottom);
  const { segments, lastValidIndex } = collectSegmentsAndGaps(svg, list, gaps, xAt, yAt, height);
  appendSeriesPaths(svg, segments);
  appendPlotDots(svg, list, flags, gaps, xAt, yAt, lastValidIndex);

  if (endLabel) {
    svg.append(
      svgEl(
        "text",
        {
          class: "spark-label",
          x: (width - 1).toFixed(1),
          y: (height / 2 + 3.5).toFixed(1),
          "text-anchor": "end",
        },
        endLabel,
      ),
    );
  }

  return svg;
}
