// Small DOM helpers. Everything is built with createElement/textContent so
// user data (titles, transcripts) can never inject markup.

type Attrs = Record<string, string | number | boolean | null | undefined>;
type Child = Node | string | null | undefined | false;

export function h<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  attrs: Attrs = {},
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === null || v === undefined || v === false) continue;
    if (k === "class") el.className = String(v);
    else if (k === "text") el.textContent = String(v);
    else if (v === true) el.setAttribute(k, "");
    else el.setAttribute(k, String(v));
  }
  for (const c of children) {
    if (c === null || c === undefined || c === false) continue;
    el.append(c);
  }
  return el;
}

export function on<K extends keyof HTMLElementEventMap>(
  el: HTMLElement,
  type: K,
  fn: (e: HTMLElementEventMap[K]) => void,
): HTMLElement {
  el.addEventListener(type, fn as EventListener);
  return el;
}

const ICON_PATHS: Record<string, string> = {
  plus: "M12 5v14M5 12h14",
  layers: "m12 3 9 5-9 5-9-5 9-5ZM3 13l9 5 9-5",
  scissors:
    "M8.5 7.8 20 19M8.5 16.2 20 5M6 3a3 3 0 1 0 0 6 3 3 0 0 0 0-6Zm0 12a3 3 0 1 0 0 6 3 3 0 0 0 0-6Z",
  upload: "M12 16V4m0 0 4 4m-4-4L8 8M4 16v3a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-3",
  type: "M5 6V4h14v2M12 4v16M9 20h6",
  gear: "M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Zm7-3a7 7 0 0 0-.1-1.2l2-1.6-2-3.4-2.4 1a7 7 0 0 0-2-1.2L14 3h-4l-.5 2.6a7 7 0 0 0-2 1.2l-2.4-1-2 3.4 2 1.6A7 7 0 0 0 5 12c0 .4 0 .8.1 1.2l-2 1.6 2 3.4 2.4-1a7 7 0 0 0 2 1.2L10 21h4l.5-2.6a7 7 0 0 0 2-1.2l2.4 1 2-3.4-2-1.6c.1-.4.1-.8.1-1.2Z",
  link: "M10 14a5 5 0 0 0 7 0l3-3a5 5 0 0 0-7-7l-1.7 1.7M14 10a5 5 0 0 0-7 0l-3 3a5 5 0 0 0 7 7l1.7-1.7",
  folder: "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7Z",
  file: "M6 2h8l5 5v13a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2Zm8 0v5h5",
  check: "m4 12.5 5 5L20 6.5",
  x: "M6 6l12 12M18 6 6 18",
  play: "M7 4.5v15l13-7.5-13-7.5Z",
  pause: "M7 4h4v16H7zM13 4h4v16h-4z",
  search: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14Zm10 17-4.3-4.3",
  trash: "M4 7h16M9 7V4h6v3m-8 0 1 13h8l1-13",
  download: "M12 4v12m0 0 4-4m-4 4-4-4M4 20h16",
  refresh: "M20 12a8 8 0 1 1-2.3-5.6M20 3v5h-5",
  calendar: "M5 5h14a1 1 0 0 1 1 1v13a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1Zm-1 5h16M8 3v4M16 3v4",
  alert: "M12 3 2 20h20L12 3Zm0 7v4m0 3.5v.5",
  chevron: "m6 9 6 6 6-6",
};

export function icon(name: keyof typeof ICON_PATHS, size = 16): SVGSVGElement {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("width", String(size));
  svg.setAttribute("height", String(size));
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "1.8");
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-linejoin", "round");
  svg.setAttribute("aria-hidden", "true");
  const p = document.createElementNS("http://www.w3.org/2000/svg", "path");
  p.setAttribute("d", ICON_PATHS[name]);
  svg.append(p);
  return svg;
}

export function fmtTime(sec: number): string {
  if (!Number.isFinite(sec) || sec < 0) sec = 0;
  const m = Math.floor(sec / 60);
  const s = Math.floor(sec % 60);
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

export function fmtTimeMs(sec: number): string {
  const t = Math.floor(sec % 60);
  const tenth = Math.floor((sec - Math.floor(sec)) * 10);
  return `${fmtTime(sec)}.${tenth}${t < 10 ? "" : ""}`;
}

export function fmtDateTime(iso: string | null): string {
  if (!iso) return "—";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleString(undefined, {
    day: "numeric",
    month: "short",
    hour: "numeric",
    minute: "2-digit",
  });
}

export function clamp(v: number, lo: number, hi: number): number {
  return Math.min(hi, Math.max(lo, v));
}

export function debounce<A extends unknown[]>(fn: (...a: A) => void, ms: number) {
  let t: ReturnType<typeof setTimeout> | undefined;
  return (...a: A) => {
    clearTimeout(t);
    t = setTimeout(() => fn(...a), ms);
  };
}

/** Segmented control; returns element, calls back on change. */
export function seg<T extends string | number>(
  options: { value: T; label: string }[],
  current: T,
  onChange: (v: T) => void,
): HTMLElement {
  const wrap = h("div", { class: "seg", role: "group" });
  const buttons: HTMLButtonElement[] = [];
  for (const o of options) {
    const b = h("button", { type: "button", class: o.value === current ? "on" : "" }, o.label);
    b.addEventListener("click", () => {
      buttons.forEach((x) => x.classList.remove("on"));
      b.classList.add("on");
      onChange(o.value);
    });
    buttons.push(b);
    wrap.append(b);
  }
  return wrap;
}

export function pill(text: string, kind: "green" | "amber" | "grey" | "red"): HTMLElement {
  return h("span", { class: `pill ${kind}` }, text);
}

export function statusPill(status: string): HTMLElement {
  const s = status.toLowerCase();
  if (["ready", "exported", "live", "done", "completed", "published", "connected"].includes(s))
    return pill(cap(status), "green");
  if (["rendering", "processing", "uploading", "downloading", "transcribing", "exporting"].some((k) => s.includes(k)))
    return pill(cap(status), "amber");
  if (["failed", "error", "cancelled"].some((k) => s.includes(k))) return pill(cap(status), "red");
  return pill(cap(status), "grey");
}

export function cap(s: string): string {
  return s ? s.charAt(0).toUpperCase() + s.slice(1).replace(/[-_]/g, " ") : s;
}

export function emptyState(title: string, body: string, action?: HTMLElement): HTMLElement {
  return h(
    "div",
    { class: "empty" },
    h("div", { class: "empty-title" }, title),
    h("p", {}, body),
    action ?? null,
  );
}

export function field(label: string, control: HTMLElement, hint?: string): HTMLElement {
  return h(
    "label",
    { class: "field-wrap" },
    h("span", { class: "label" }, label),
    control,
    hint ? h("span", { class: "hint" }, hint) : null,
  );
}

export function selectEl(
  options: { value: string; label: string }[],
  current: string,
  onChange: (v: string) => void,
): HTMLSelectElement {
  const s = h("select", { class: "input" });
  for (const o of options) {
    const opt = h("option", { value: o.value }, o.label);
    if (o.value === current) opt.selected = true;
    s.append(opt);
  }
  s.addEventListener("change", () => onChange(s.value));
  return s;
}
