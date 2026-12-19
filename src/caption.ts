import { h } from "./dom";
import type { CaptionStyle, Template } from "./types";

/** Deterministic flat backdrop colours for clip/template preview blocks. */
const BACKDROPS = ["#33566b", "#5c3a4c", "#3d5a3c", "#5a4a2e", "#44403a", "#2e4a5a", "#6b2e2e", "#274435"];
export function backdrop(seed: string): string {
  let n = 0;
  for (const c of seed) n = (n * 31 + c.charCodeAt(0)) >>> 0;
  return BACKDROPS[n % BACKDROPS.length];
}

/**
 * Caption text with one highlighted word (the current word when playing,
 * otherwise the longest word — matching how the render emphasises a keyword).
 */
export function captionTextEl(
  text: string,
  opts: {
    font: string;
    fontSizePx: number;
    highlightColor: string;
    primaryColor?: string;
    strokePx?: number;
    uppercase?: boolean;
    background?: boolean;
    backgroundColor?: string;
    highlightIndex?: number;
  },
): HTMLElement {
  const words = text.trim().split(/\s+/).filter(Boolean);
  const shown = words.length ? words : ["Your caption"];
  let hi = opts.highlightIndex;
  if (hi === undefined || hi < 0 || hi >= shown.length) {
    hi = shown.reduce((best, w, i) => (w.length > shown[best].length ? i : best), 0);
  }
  const el = h("div", { class: "caption-text" });
  el.style.fontFamily = `"${opts.font}", "Segoe UI", sans-serif`;
  el.style.fontSize = `${opts.fontSizePx}px`;
  el.style.color = opts.primaryColor ?? "#fff";
  if (opts.uppercase) el.style.textTransform = "uppercase";
  const stroke = opts.strokePx ?? 0;
  if (stroke > 0) {
    // strokePx is in 1080-wide output space; scale it to the displayed size
    // so small previews keep a readable fill instead of turning black.
    const displayStroke = Math.min(2.5, (opts.fontSizePx * stroke) / 64);
    el.style.setProperty("-webkit-text-stroke", `${displayStroke.toFixed(2)}px #000`);
    el.style.setProperty("paint-order", "stroke fill");
    el.style.textShadow = `0 ${Math.max(1, opts.fontSizePx / 14).toFixed(1)}px 0 rgba(0,0,0,0.75)`;
  }
  if (opts.background) {
    el.style.background = opts.backgroundColor ?? "rgba(0,0,0,0.75)";
    el.style.borderRadius = "6px";
    el.style.padding = "6px 10px";
  }
  shown.forEach((w, i) => {
    if (i > 0) el.append(document.createTextNode(" "));
    if (i === hi) {
      const em = h("em", {}, w);
      em.style.color = opts.highlightColor;
      el.append(em);
    } else {
      el.append(document.createTextNode(w));
    }
  });
  return el;
}

/** Template card mini preview (flat backdrop + styled caption sample). */
export function templateMini(t: Template, sample: string, fontSizePx: number): HTMLElement {
  const wrap = h("span", { class: "mini" });
  wrap.style.background = backdrop(t.id);
  wrap.append(
    captionTextEl(sample, {
      font: t.style.font,
      fontSizePx,
      highlightColor: t.style.highlightColor,
      primaryColor: t.style.primaryColor,
      strokePx: Math.min(t.style.strokePx, 6),
      uppercase: t.style.uppercase,
      background: t.style.background,
      backgroundColor: t.style.backgroundColor,
    }),
  );
  return wrap;
}

/** Apply a template's style onto a clip caption (position from preset). */
export function captionFromTemplate(t: Template, prev: CaptionStyle): CaptionStyle {
  const y = t.style.positionPreset === "top" ? 360 : t.style.positionPreset === "center" ? 960 : 1420;
  return {
    ...prev,
    templateId: t.id,
    x: 540,
    y,
    font: t.style.font,
    sizePx: t.style.sizePx,
    strokePx: t.style.strokePx,
    highlightColor: t.style.highlightColor,
    background: t.style.background,
    animation: t.style.animation,
  };
}
