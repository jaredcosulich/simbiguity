import { fitCanvas } from "./draw-utils.js";

const LAYER_META = [
  { name: "Scalp (5 mm)", depth: 5, fill: "#f3d8c4", text: "#7c3f1d" },
  { name: "Skull (7 mm)", depth: 7, fill: "#e6e0d2", text: "#575041" },
  { name: "CSF (2 mm)", depth: 2, fill: "#dbeafe", text: "#1e40af" },
  { name: "Brain cortex", depth: 12, fill: "#f7c8cf", text: "#9f1239" },
];

export function drawHeadLayers(canvas, data) {
  const { ctx, w, h } = fitCanvas(canvas);
  const padL = 14;
  const padR = 14;
  const padT = 32;
  const padB = 52;
  const plotW = w - padL - padR;
  const plotH = h - padT - padB;
  const totalZ = 26;
  const sz = (z) => padT + (z / totalZ) * plotH;
  const sx = (x) => padL + ((x + 6) / 46) * plotW;

  ctx.clearRect(0, 0, w, h);

  let zAcc = 0;
  for (const layer of LAYER_META) {
    const y0 = sz(zAcc);
    const y1 = sz(zAcc + layer.depth);
    ctx.fillStyle = layer.fill;
    ctx.fillRect(padL, y0, plotW, y1 - y0);
    ctx.fillStyle = layer.text;
    ctx.font = "600 11px system-ui, sans-serif";
    ctx.textAlign = "left";
    ctx.fillText(layer.name, padL + 8, y0 + Math.min(14, (y1 - y0) * 0.72));
    zAcc += layer.depth;
  }

  const drawArc = (rho, peakZ, halfBandPx, stroke, fill) => {
    const x0 = sx(0);
    const x1 = sx(rho);
    const xm = 0.5 * (x0 + x1);
    const y0 = sz(0.4);
    const yPeak = sz(peakZ);
    const yCtrl = 2 * yPeak - y0;
    ctx.save();
    ctx.beginPath();
    ctx.moveTo(x0, y0);
    ctx.quadraticCurveTo(xm, yCtrl + halfBandPx, x1, y0);
    ctx.quadraticCurveTo(xm, Math.max(y0 + 3, yCtrl - halfBandPx), x0, y0);
    ctx.fillStyle = fill;
    ctx.fill();
    ctx.strokeStyle = stroke;
    ctx.lineWidth = 2;
    ctx.stroke();
    ctx.restore();
  };

  const shortRho = data.summary.shortRhoMm;
  const longRho = data.summary.longRhoMm;
  drawArc(longRho, Math.min(22, 0.62 * longRho), 22, "#b91c1c", "rgba(185, 28, 28, 0.24)");
  drawArc(shortRho, Math.min(8, 0.65 * shortRho), 10, "#0f766e", "rgba(15, 118, 110, 0.34)");

  // Optodes along scalp surface
  ctx.font = "bold 11px system-ui, sans-serif";
  ctx.textAlign = "center";
  const markers = [
    { x: 0, color: "#1b1f27", label: "Source" },
    { x: shortRho, color: "#0f766e", label: `Short ${shortRho.toFixed(0)} mm` },
    { x: longRho, color: "#b91c1c", label: `Long ${longRho.toFixed(0)} mm` },
  ];
  for (const m of markers) {
    const px = sx(m.x);
    ctx.fillStyle = m.color;
    ctx.fillRect(px - 5, padT - 9, 10, 9);
    ctx.fillText(m.label, px, padT - 13);
  }

  // Opposite-direction 760 nm & 850 nm detector signal gauges at bottom
  const gaugeY = h - 38;
  const halfW = (plotW - 12) / 2;
  const gauges = [
    {
      x: padL,
      label: "760 nm detector (HbR-sensitive)",
      pct: data.summary.diLong760Pct,
      color: "#2563eb",
    },
    {
      x: padL + halfW + 12,
      label: "850 nm detector (HbO₂-sensitive)",
      pct: data.summary.diLong850Pct,
      color: "#b91c1c",
    },
  ];
  for (const g of gauges) {
    ctx.fillStyle = "#faf9f6";
    ctx.strokeStyle = "#dfddd6";
    ctx.fillRect(g.x, gaugeY, halfW, 30);
    ctx.strokeRect(g.x, gaugeY, halfW, 30);
    ctx.fillStyle = "#5b6170";
    ctx.font = "11px system-ui, sans-serif";
    ctx.textAlign = "left";
    ctx.fillText(g.label, g.x + 8, gaugeY + 12);
    const arrow = g.pct > 0.01 ? "▲" : g.pct < -0.01 ? "▼" : "•";
    const sign = g.pct >= 0 ? "+" : "";
    ctx.fillStyle = g.color;
    ctx.font = "bold 12px system-ui, sans-serif";
    ctx.fillText(`${arrow} ${sign}${g.pct.toFixed(2)}% intensity`, g.x + 8, gaugeY + 25);
  }
}

export function drawHeadSpectra(canvas, data) {
  const { ctx, w, h } = fitCanvas(canvas);
  const padL = 52;
  const padR = 16;
  const padT = 18;
  const padB = 34;
  const plotW = w - padL - padR;
  const plotH = h - padT - padB;
  const sx = (wl) => padL + ((wl - 650) / 300) * plotW;
  const sy = (eps) => padT + (1 - Math.min(1, eps / 4000)) * plotH;

  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#faf9f6";
  ctx.fillRect(padL, padT, plotW, plotH);

  ctx.strokeStyle = "#e6e4dc";
  ctx.fillStyle = "#5b6170";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "right";
  for (const val of [0, 1000, 2000, 3000, 4000]) {
    const y = sy(val);
    ctx.beginPath();
    ctx.moveTo(padL, y);
    ctx.lineTo(padL + plotW, y);
    ctx.stroke();
    ctx.fillText(`${val}`, padL - 6, y + 4);
  }
  ctx.textAlign = "center";
  for (const wl of [650, 700, 760, 800, 850, 900, 950]) {
    const x = sx(wl);
    ctx.fillText(`${wl}`, x, h - 12);
  }

  // Wavelength markers: 760 nm, isosbestic, 850 nm
  const vlines = [
    { wl: 760, color: "#2563eb", label: "760" },
    { wl: data.summary.isosbesticNm, color: "#6b7280", label: `Iso ${data.summary.isosbesticNm.toFixed(0)}` },
    { wl: 850, color: "#b91c1c", label: "850" },
  ];
  for (const v of vlines) {
    const x = sx(v.wl);
    ctx.save();
    ctx.setLineDash([4, 3]);
    ctx.strokeStyle = v.color;
    ctx.beginPath();
    ctx.moveTo(x, padT);
    ctx.lineTo(x, padT + plotH);
    ctx.stroke();
    ctx.restore();
    ctx.fillStyle = v.color;
    ctx.font = "600 10px system-ui, sans-serif";
    ctx.fillText(v.label, x, padT + 11);
  }

  const plotCurve = (key, color) => {
    ctx.strokeStyle = color;
    ctx.lineWidth = 2.2;
    ctx.beginPath();
    data.spectra.forEach((pt, idx) => {
      const x = sx(pt.wavelengthNm);
      const y = sy(pt[key]);
      if (idx === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.stroke();
  };
  plotCurve("hbr", "#2563eb");
  plotCurve("hbo2", "#b91c1c");
  ctx.strokeStyle = "#c9c6bd";
  ctx.strokeRect(padL, padT, plotW, plotH);
}
