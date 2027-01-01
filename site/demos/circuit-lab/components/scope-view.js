import { bouncePlateaus, findTrigger, toPixels } from '../scope.js';

export class ScopeView {
  constructor(canvas) {
    this.ctx = canvas.getContext("2d");
    this.canvas = canvas;
    this.lastTrace1 = [];
    this.lastTrace2 = [];
  }

  reset() {
    this.lastTrace1 = [];
    this.lastTrace2 = [];
  }
  
  draw(samples1, samples2, settings) {
    const { ctx, canvas } = this;
    const w = canvas.width;
    const h = canvas.height;
    ctx.clearRect(0, 0, w, h);
    
    ctx.strokeStyle = "rgba(255,255,255,0.2)";
    ctx.beginPath();
    for (let i = 1; i < 10; i++) {
      const x = (i / 10) * w;
      ctx.moveTo(x, 0); ctx.lineTo(x, h);
    }
    for (let i = 1; i < 8; i++) {
      const y = (i / 8) * h;
      ctx.moveTo(0, y); ctx.lineTo(w, y);
    }
    ctx.stroke();
    
    ctx.strokeStyle = "rgba(255,255,255,0.5)";
    ctx.beginPath();
    ctx.moveTo(0, h / 2);
    ctx.lineTo(w, h / 2);
    ctx.stroke();
    
    if (settings.triggerMode === "none") {
      this.lastTrace1 = toPixels(samples1, { ...settings, triggerIndex: 0 }, w, h);
      this.lastTrace2 = toPixels(samples2, { ...settings, triggerIndex: 0 }, w, h);
    } else {
      let triggerIdx = findTrigger(samples1, settings.triggerLevel || 0);
      if (triggerIdx === -1 && this.lastTrace1.length > 0) {
        // Hold last trace
      } else {
        if (triggerIdx === -1) triggerIdx = 0;
        this.lastTrace1 = toPixels(samples1, { ...settings, triggerIndex: triggerIdx }, w, h);
        this.lastTrace2 = toPixels(samples2, { ...settings, triggerIndex: triggerIdx }, w, h);
      }
    }
    
    if (this.lastTrace1 && this.lastTrace1.length > 0) {
      ctx.strokeStyle = "cyan";
      ctx.beginPath();
      for (let i = 0; i < this.lastTrace1.length; i += 2) {
        if (i === 0) ctx.moveTo(this.lastTrace1[i], this.lastTrace1[i+1]);
        else ctx.lineTo(this.lastTrace1[i], this.lastTrace1[i+1]);
      }
      ctx.stroke();
    }
    
    if (this.lastTrace2 && this.lastTrace2.length > 0) {
      ctx.strokeStyle = "magenta";
      ctx.beginPath();
      for (let i = 0; i < this.lastTrace2.length; i += 2) {
        if (i === 0) ctx.moveTo(this.lastTrace2[i], this.lastTrace2[i+1]);
        else ctx.lineTo(this.lastTrace2[i], this.lastTrace2[i+1]);
      }
      ctx.stroke();
    }
  }

  drawBounceDiagram(canvas, config) {
    if (!canvas) return;
    if (!config) {
      canvas.hidden = true;
      return;
    }
    canvas.hidden = false;
    const ctx = canvas.getContext("2d");
    const w = canvas.width;
    const h = canvas.height;
    ctx.clearRect(0, 0, w, h);

    const padTop = 24;
    const padBot = 16;
    const xSrc = 54;
    const xLoad = w - 54;
    const maxT = Math.max(1, Math.round(config.totalTime / config.oneWayDelay));
    const yOf = (tUnits) => padTop + (tUnits / maxT) * (h - padTop - padBot);
    const bp = bouncePlateaus(config.vS, config.rS, config.rL, config.z0, Math.ceil(maxT / 2));

    drawBounceAxes(ctx, xSrc, xLoad, padTop, padBot, h);
    drawBounceRays(ctx, bp.rays, xSrc, xLoad, maxT, yOf);
    drawBounceLabels(ctx, bp, xSrc, xLoad, yOf);
  }
}

function drawBounceAxes(ctx, xSrc, xLoad, padTop, padBot, h) {
  ctx.strokeStyle = "rgba(255,255,255,0.45)";
  ctx.lineWidth = 1.5;
  ctx.beginPath();
  ctx.moveTo(xSrc, padTop);
  ctx.lineTo(xSrc, h - padBot);
  ctx.moveTo(xLoad, padTop);
  ctx.lineTo(xLoad, h - padBot);
  ctx.stroke();

  ctx.font = "11px monospace";
  ctx.fillStyle = "cyan";
  ctx.textAlign = "center";
  ctx.fillText("Source", xSrc, 14);
  ctx.fillStyle = "magenta";
  ctx.fillText("Load", xLoad, 14);
}

function drawBounceRays(ctx, rays, xSrc, xLoad, maxT, yOf) {
  ctx.lineWidth = 1.5;
  for (const ray of rays) {
    if (ray.tStart >= maxT || Math.abs(ray.wave) < 1e-4) continue;
    const t1 = Math.min(ray.tEnd, maxT);
    const x0 = ray.from === "source" ? xSrc : xLoad;
    const x1 = ray.to === "load" ? xLoad : xSrc;
    ctx.strokeStyle = ray.from === "source" ? "rgba(0,255,255,0.75)" : "rgba(255,100,255,0.75)";
    ctx.beginPath();
    ctx.moveTo(x0, yOf(ray.tStart));
    ctx.lineTo(x1, yOf(t1));
    ctx.stroke();
  }
}

function drawBounceLabels(ctx, bp, xSrc, xLoad, yOf) {
  ctx.fillStyle = "#d9f9ff";
  ctx.textAlign = "right";
  for (let k = 0; k < Math.min(3, bp.source.length); k++) {
    ctx.fillText(`${bp.source[k].toFixed(3)}V`, xSrc - 4, yOf(2 * k + 0.5) + 3);
  }
  ctx.fillStyle = "#ffd6ff";
  ctx.textAlign = "left";
  for (let k = 0; k < Math.min(3, bp.load.length); k++) {
    ctx.fillText(`${bp.load[k].toFixed(3)}V`, xLoad + 4, yOf(2 * k + 1.5) + 3);
  }
}