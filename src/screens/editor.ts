import { invoke, errText, fileUrl } from "../api";
import { backdrop, captionFromTemplate, captionTextEl, templateMini } from "../caption";
import {
  clamp,
  debounce,
  emptyState,
  fmtTime,
  fmtTimeMs,
  h,
  icon,
  selectEl,
} from "../dom";
import { currentClip, currentProject, emit, navigate, store, toast } from "../store";
import type { CaptionAnimation, Clip, Project, Template, Word } from "../types";
import { POSITION_PRESETS, TEMPLATE_CATEGORIES } from "../types";

const FONTS = ["Montserrat", "Hind Siliguri", "Inter", "Arial Black", "JetBrains Mono", "Noto Sans Bengali"];
const SWATCHES = ["#F5C542", "#3BA776", "#ECEEF1", "#D64545", "#4EA8DE"];

const local = {
  category: "All",
  playhead: 0,
  playing: false,
  showGuides: true,
  snap: true,
  lastClipId: "",
  raf: 0,
  lastTick: 0,
};

function clipWords(project: Project, clip: Clip): Word[] {
  return project.transcript.filter(
    (w) => w.endSec >= clip.edit.trimStartSec && w.startSec <= clip.edit.trimEndSec,
  );
}

interface Cue {
  text: string;
  startSec: number;
  endSec: number;
  wordStart: number;
}

function cuesFor(words: Word[]): Cue[] {
  const cues: Cue[] = [];
  for (let i = 0; i < words.length; i += 4) {
    const group = words.slice(i, i + 4);
    cues.push({
      text: group.map((w) => w.text).join(" "),
      startSec: group[0].startSec,
      endSec: group[group.length - 1].endSec,
      wordStart: i,
    });
  }
  return cues;
}

const saveEdit = debounce(async (project: Project, clip: Clip) => {
  try {
    await invoke("update_clip_edit", { projectId: project.id, clipId: clip.id, edit: clip.edit });
  } catch (e) {
    toast(errText(e));
  }
}, 500);

function windowFor(project: Project, clip: Clip): [number, number] {
  const start = Math.max(0, Math.min(clip.startSec, clip.edit.trimStartSec) - 8);
  const dur = project.durationSec > 0 ? project.durationSec : clip.endSec + 8;
  const end = Math.min(dur, Math.max(clip.endSec, clip.edit.trimEndSec) + 8);
  return [start, Math.max(end, start + 1)];
}

/* ---------------- left: templates ---------------- */

function templateList(project: Project, clip: Clip): HTMLElement {
  const cats = h("div", { class: "catrow" });
  for (const c of TEMPLATE_CATEGORIES) {
    const b = h("button", { type: "button", class: local.category === c ? "on" : "" }, c);
    b.addEventListener("click", () => {
      local.category = c;
      emit();
    });
    cats.append(b);
  }

  const filtered = store.templates.filter((t) => {
    if (local.category === "All") return true;
    if (local.category === "My templates") return !t.builtin;
    return t.category === local.category;
  });

  const grid = h("div", { class: "tpl-grid" });
  if (filtered.length === 0) {
    grid.append(
      h("p", { class: "hint", style: "grid-column:1/-1" },
        store.templates.length === 0
          ? "No templates loaded. They appear here once the local engine is running."
          : "No templates in this category."),
    );
  }
  for (const t of filtered) {
    const card = h(
      "button",
      { type: "button", class: `tpl-card${clip.edit.caption.templateId === t.id ? " on" : ""}` },
      templateMini(t, sampleFor(clip), 13),
      h("b", {}, t.name),
      h("small", {}, `${t.category}${t.builtin ? "" : " · Custom"}`),
    );
    card.addEventListener("click", () => {
      clip.edit.caption = captionFromTemplate(t, clip.edit.caption);
      saveEdit(project, clip);
      emit();
    });
    grid.append(card);
  }

  const clipSelect = selectEl(
    project.clips.map((c) => ({ value: c.id, label: `Clip #${c.rank} — ${c.title}` })),
    clip.id,
    (id) => {
      store.currentClipId = id;
      emit();
    },
  );

  const seeAll = h("button", { class: "btn block", type: "button", style: "min-height:42px;margin-top:13px" },
    `All ${store.templates.length} templates`);
  seeAll.addEventListener("click", () => navigate("templates"));

  return h(
    "aside",
    { class: "ed-left" },
    h("h3", {}, "Subtitle templates"),
    h("p", {}, "Word-by-word highlight on every template. Bangla and English fonts bundled."),
    clipSelect,
    h("div", { style: "height:14px" }),
    cats,
    grid,
    seeAll,
  );
}

function sampleFor(clip: Clip): string {
  const text = (clip.title || clip.edit.transcriptText).trim();
  return text.split(/\s+/).slice(0, 4).join(" ") || "Your caption here";
}

/* ---------------- centre: stage ---------------- */

function captionBox(project: Project, clip: Clip, words: Word[]): HTMLElement {
  const cap = clip.edit.caption;
  const cues = cuesFor(words);
  const activeCue = cues.find((c) => local.playhead >= c.startSec && local.playhead <= c.endSec);
  const text = activeCue?.text || sampleFor(clip);
  let highlightIndex: number | undefined;
  if (activeCue) {
    const idx = words.findIndex(
      (w) => local.playhead >= w.startSec && local.playhead <= w.endSec,
    );
    if (idx >= 0) highlightIndex = idx - activeCue.wordStart;
  }
  const tpl: Template | undefined = store.templates.find((t) => t.id === cap.templateId);

  const box = h("div", { class: "capbox", id: "capbox" });
  box.style.left = `${(cap.x / 1080) * 100}%`;
  box.style.top = `${(cap.y / 1920) * 100}%`;
  box.style.width = `${(cap.width / 1080) * 100}%`;
  box.append(
    h("span", { class: "pos-tip", id: "pos-tip" }, `X ${Math.round(cap.x)} · Y ${Math.round(cap.y)}`),
    ...(["h-tl", "h-tr", "h-bl", "h-br", "h-tm", "h-bm"] as const).map((c) =>
      h("span", { class: `handle ${c}`, "data-handle": c }),
    ),
    captionTextEl(text, {
      font: cap.font,
      fontSizePx: 20, // replaced below with container-relative size
      highlightColor: cap.highlightColor,
      primaryColor: tpl?.style.primaryColor,
      strokePx: cap.strokePx,
      uppercase: tpl?.style.uppercase ?? true,
      background: cap.background,
      backgroundColor: tpl?.style.backgroundColor,
      highlightIndex,
    }),
  );
  const textEl = box.querySelector(".caption-text") as HTMLElement;
  textEl.style.fontSize = `${((cap.sizePx * cap.scale) / 1080) * 100}cqw`;

  box.addEventListener("pointerdown", (e) => startDrag(e, project, clip, box));
  return box;
}

function syncNumericInputs(clip: Clip): void {
  const set = (id: string, v: number) => {
    const el = document.getElementById(id) as HTMLInputElement | null;
    if (el && document.activeElement !== el) el.value = String(Math.round(v));
  };
  set("num-x", clip.edit.caption.x);
  set("num-y", clip.edit.caption.y);
  set("num-w", clip.edit.caption.width);
  set("num-scale", clip.edit.caption.scale * 100);
  const tip = document.getElementById("pos-tip");
  if (tip) tip.textContent = `X ${Math.round(clip.edit.caption.x)} · Y ${Math.round(clip.edit.caption.y)}`;
}

function positionBox(box: HTMLElement, clip: Clip): void {
  const cap = clip.edit.caption;
  box.style.left = `${(cap.x / 1080) * 100}%`;
  box.style.top = `${(cap.y / 1920) * 100}%`;
  box.style.width = `${(cap.width / 1080) * 100}%`;
  const textEl = box.querySelector(".caption-text") as HTMLElement | null;
  if (textEl) textEl.style.fontSize = `${((cap.sizePx * cap.scale) / 1080) * 100}cqw`;
  syncNumericInputs(clip);
  updateGuides(clip);
}

function updateGuides(clip: Clip): void {
  const gv = document.getElementById("guide-v");
  const gh = document.getElementById("guide-h");
  if (gv) gv.style.display = local.showGuides && Math.abs(clip.edit.caption.x - 540) <= 30 ? "" : "none";
  if (gh) {
    const near = [360, 960, 1420].find((y) => Math.abs(clip.edit.caption.y - y) <= 30);
    gh.style.display = local.showGuides && near !== undefined ? "" : "none";
    if (near !== undefined) gh.style.top = `${(near / 1920) * 100}%`;
  }
}

function startDrag(e: PointerEvent, project: Project, clip: Clip, box: HTMLElement): void {
  e.preventDefault();
  const stage = box.parentElement as HTMLElement;
  const rect = stage.getBoundingClientRect();
  const handle = (e.target as HTMLElement).dataset.handle;
  const cap = clip.edit.caption;
  const start = { px: e.clientX, py: e.clientY, x: cap.x, y: cap.y, w: cap.width, scale: cap.scale };
  box.classList.add("dragging");

  const move = (ev: PointerEvent) => {
    const dx = ((ev.clientX - start.px) / rect.width) * 1080;
    const dy = ((ev.clientY - start.py) / rect.height) * 1920;
    if (!handle) {
      cap.x = clamp(start.x + dx, 60, 1020);
      cap.y = clamp(start.y + dy, 60, 1860);
      if (local.snap) {
        if (Math.abs(cap.x - 540) <= 24) cap.x = 540;
        for (const y of [360, 960, 1420]) if (Math.abs(cap.y - y) <= 24) cap.y = y;
      }
    } else if (handle === "h-tm" || handle === "h-bm") {
      const dir = handle === "h-bm" ? 1 : -1;
      cap.scale = clamp(start.scale + (dir * dy) / 600, 0.4, 2.5);
    } else {
      const dir = handle.includes("r") ? 1 : -1;
      cap.width = clamp(start.w + dir * dx * 2, 240, 1040);
      cap.scale = clamp(start.scale * (cap.width / start.w), 0.4, 2.5);
    }
    positionBox(box, clip);
  };
  const up = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    box.classList.remove("dragging");
    saveEdit(project, clip);
    emit();
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
}

function stage(project: Project, clip: Clip, words: Word[]): HTMLElement {
  const preview = h("div", { class: "preview9", id: "stage-preview" });
  preview.style.background = backdrop(clip.id);
  preview.style.setProperty("container-type", "inline-size");

  const src = fileUrl(project.sourcePath);
  if (src) {
    const v = h("video", {
      id: "stage-video",
      src,
      muted: true,
      playsinline: true,
      preload: "auto",
    }) as HTMLVideoElement;
    v.style.objectPosition = `${50 + clip.edit.cropX * 50}% 50%`;
    v.addEventListener("loadedmetadata", () => {
      v.currentTime = local.playhead;
    });
    preview.append(v);
  }
  if (local.showGuides) preview.append(h("span", { class: "safe" }));
  const gv = h("span", { class: "guide-v", id: "guide-v" });
  const gh = h("span", { class: "guide-h", id: "guide-h" });
  gv.style.display = "none";
  gh.style.display = "none";
  preview.append(gv, gh, captionBox(project, clip, words));

  return h(
    "div",
    { class: "stage" },
    h(
      "div",
      { class: "stage-wrap" },
      h("div", { class: "ruler-x" }, ...["0", "270", "540", "810", "1080"].map((n) => h("span", {}, n))),
      preview,
      h("div", { class: "drag-hint" }, "Drag the subtitle box anywhere · corner handles resize"),
    ),
  );
}

/* ---------------- centre: timeline ---------------- */

function drawWave(canvas: HTMLCanvasElement, project: Project, clip: Clip): void {
  const [winStart, winEnd] = windowFor(project, clip);
  const dpr = window.devicePixelRatio || 1;
  const w = canvas.clientWidth;
  const ht = canvas.clientHeight;
  if (!w || !ht) return;
  canvas.width = w * dpr;
  canvas.height = ht * dpr;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  ctx.scale(dpr, dpr);
  const bars = Math.max(40, Math.floor(w / 5));
  const binSec = (winEnd - winStart) / bars;
  const words = project.transcript;
  for (let i = 0; i < bars; i++) {
    const t0 = winStart + i * binSec;
    const t1 = t0 + binSec;
    let energy = 0;
    for (const word of words) {
      if (word.endSec >= t0 && word.startSec <= t1) energy += word.text.length;
    }
    const level = energy === 0 ? 0.08 : clamp(0.25 + energy / 26, 0.25, 1);
    const bh = Math.max(3, level * ht);
    ctx.fillStyle = t1 <= local.playhead ? "#eceef1" : "#3a3e47";
    ctx.fillRect(i * (w / bars), (ht - bh) / 2, Math.max(2, w / bars - 2), bh);
  }
}

function timeline(project: Project, clip: Clip, words: Word[]): HTMLElement {
  const [winStart, winEnd] = windowFor(project, clip);
  const span = winEnd - winStart;
  const pct = (t: number) => `${((t - winStart) / span) * 100}%`;

  const playBtn = h("button", { class: "play", type: "button", id: "play-btn", "aria-label": "Play or pause" },
    icon(local.playing ? "pause" : "play", 15));
  playBtn.addEventListener("click", () => togglePlay(project, clip));

  const videoLane = h("div", { class: "track-lane", id: "lane-video" });
  const strip = h("div", { class: "track-video" }, ...Array.from({ length: 10 }, () => h("i")));
  const shadeL = h("div", { class: "trim-shade" });
  shadeL.style.left = "0";
  shadeL.style.width = pct(clip.edit.trimStartSec);
  const shadeR = h("div", { class: "trim-shade" });
  shadeR.style.left = pct(clip.edit.trimEndSec);
  shadeR.style.right = "0";
  const trimL = h("div", { class: "trim-handle", title: "Trim start" });
  trimL.style.left = pct(clip.edit.trimStartSec);
  const trimR = h("div", { class: "trim-handle", title: "Trim end" });
  trimR.style.left = pct(clip.edit.trimEndSec);
  trimL.addEventListener("pointerdown", (e) => startTrimDrag(e, project, clip, "start"));
  trimR.addEventListener("pointerdown", (e) => startTrimDrag(e, project, clip, "end"));
  videoLane.append(strip, shadeL, shadeR, trimL, trimR);
  videoLane.addEventListener("pointerdown", (e) => {
    if ((e.target as HTMLElement).classList.contains("trim-handle")) return;
    seekFromEvent(e, project, clip, videoLane);
  });

  const cueLane = h("div", { class: "track-lane cues", id: "lane-cues" });
  for (const cue of cuesFor(words)) {
    const block = h("div", {
      class: `cue-block${local.playhead >= cue.startSec && local.playhead <= cue.endSec ? " on" : ""}`,
      title: "Drag to shift clip timing",
    }, cue.text);
    block.style.left = pct(cue.startSec);
    block.style.width = `calc(${pct(cue.endSec)} - ${pct(cue.startSec)})`;
    block.addEventListener("pointerdown", (e) => startCueDrag(e, project, clip, cueLane));
    cueLane.append(block);
  }
  if (words.length === 0) {
    cueLane.append(h("span", { class: "hint", style: "position:absolute;top:8px" },
      "No transcript words in this clip range."));
  }

  const waveCanvas = h("canvas", { id: "wave-canvas" }) as HTMLCanvasElement;
  const waveLane = h("div", { class: "track-lane wave-lane" }, waveCanvas);
  requestAnimationFrame(() => drawWave(waveCanvas, project, clip));

  const playhead = h("div", { class: "playhead-line", id: "playhead-line" });
  playhead.style.left = `calc(98px + (100% - 98px) * ${(local.playhead - winStart) / span})`;

  const trimStartInput = h("input", {
    class: "input mono", type: "number", step: "0.1", min: "0",
    value: clip.edit.trimStartSec.toFixed(1), "aria-label": "Trim start seconds",
  }) as HTMLInputElement;
  trimStartInput.addEventListener("change", () => {
    clip.edit.trimStartSec = clamp(Number(trimStartInput.value) || clip.startSec, 0, clip.edit.trimEndSec - 1);
    local.playhead = clip.edit.trimStartSec;
    saveEdit(project, clip);
    emit();
  });
  const trimEndInput = h("input", {
    class: "input mono", type: "number", step: "0.1", min: "0",
    value: clip.edit.trimEndSec.toFixed(1), "aria-label": "Trim end seconds",
  }) as HTMLInputElement;
  trimEndInput.addEventListener("change", () => {
    const dur = project.durationSec > 0 ? project.durationSec : clip.endSec + 60;
    clip.edit.trimEndSec = clamp(Number(trimEndInput.value) || clip.endSec, clip.edit.trimStartSec + 1, dur);
    saveEdit(project, clip);
    emit();
  });

  return h(
    "div",
    { class: "tracks" },
    h(
      "div",
      { class: "tc" },
      playBtn,
      h("span", { class: "mono time", id: "tc-time" },
        `${fmtTimeMs(local.playhead - clip.edit.trimStartSec)} / ${fmtTimeMs(clip.edit.trimEndSec - clip.edit.trimStartSec)}`),
      h("span", {}, `Clip #${clip.rank} · ${fmtTime(clip.startSec)} – ${fmtTime(clip.endSec)}`),
      h("span", { class: "spacer" }),
      h("span", {}, "Manual crop"),
      h("span", {}, "1080 × 1920"),
    ),
    h(
      "div",
      { class: "timeline", id: "timeline" },
      h("div", { class: "track" }, h("span", { class: "track-label" }, "Video"), videoLane),
      h("div", { class: "track" }, h("span", { class: "track-label" }, "Subtitles"), cueLane),
      h("div", { class: "track" }, h("span", { class: "track-label" }, "Audio"), waveLane),
      playhead,
    ),
    h(
      "div",
      { class: "trim-inputs" },
      h("label", { class: "field-wrap" }, h("span", { class: "label" }, "Trim start (s)"), trimStartInput),
      h("label", { class: "field-wrap" }, h("span", { class: "label" }, "Trim end (s)"), trimEndInput),
      h("span", { class: "hint" }, "Drag trim handles, or drag a subtitle cue to shift the whole clip window."),
    ),
  );
}

function laneTime(e: PointerEvent, lane: HTMLElement, project: Project, clip: Clip): number {
  const [winStart, winEnd] = windowFor(project, clip);
  const rect = lane.getBoundingClientRect();
  const frac = clamp((e.clientX - rect.left) / rect.width, 0, 1);
  return winStart + frac * (winEnd - winStart);
}

function seekFromEvent(e: PointerEvent, project: Project, clip: Clip, lane: HTMLElement): void {
  local.playhead = clamp(laneTime(e, lane, project, clip), clip.edit.trimStartSec, clip.edit.trimEndSec);
  syncPlaybackDom(project, clip);
  emit();
}

function startTrimDrag(e: PointerEvent, project: Project, clip: Clip, which: "start" | "end"): void {
  e.preventDefault();
  const lane = document.getElementById("lane-video") as HTMLElement;
  const move = (ev: PointerEvent) => {
    const t = laneTime(ev, lane, project, clip);
    if (which === "start") {
      clip.edit.trimStartSec = clamp(t, Math.max(0, clip.startSec - 30), clip.edit.trimEndSec - 1);
      local.playhead = clip.edit.trimStartSec;
    } else {
      const dur = project.durationSec > 0 ? project.durationSec : clip.endSec + 60;
      clip.edit.trimEndSec = clamp(t, clip.edit.trimStartSec + 1, Math.min(dur, clip.endSec + 30));
    }
    redrawTimeline(project, clip);
  };
  const up = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    saveEdit(project, clip);
    emit();
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
}

function startCueDrag(e: PointerEvent, project: Project, clip: Clip, lane: HTMLElement): void {
  e.preventDefault();
  const startT = laneTime(e, lane, project, clip);
  const origStart = clip.edit.trimStartSec;
  const origEnd = clip.edit.trimEndSec;
  const dur = project.durationSec > 0 ? project.durationSec : origEnd + 60;
  const move = (ev: PointerEvent) => {
    let delta = laneTime(ev, lane, project, clip) - startT;
    delta = clamp(delta, -origStart, dur - origEnd);
    clip.edit.trimStartSec = origStart + delta;
    clip.edit.trimEndSec = origEnd + delta;
    local.playhead = clamp(local.playhead, clip.edit.trimStartSec, clip.edit.trimEndSec);
    redrawTimeline(project, clip);
  };
  const up = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    saveEdit(project, clip);
    emit();
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
}

/** Rebuild only the timeline node during drags (keeps stage/video alive). */
function redrawTimeline(project: Project, clip: Clip): void {
  const old = document.querySelector(".tracks");
  if (!old) return;
  old.replaceWith(timeline(project, clip, clipWords(project, clip)));
  syncPlaybackDom(project, clip);
}

function syncPlaybackDom(project: Project, clip: Clip): void {
  const [winStart, winEnd] = windowFor(project, clip);
  const line = document.getElementById("playhead-line");
  if (line) {
    line.style.left = `calc(98px + (100% - 98px) * ${(local.playhead - winStart) / (winEnd - winStart)})`;
  }
  const tc = document.getElementById("tc-time");
  if (tc) {
    tc.textContent = `${fmtTimeMs(local.playhead - clip.edit.trimStartSec)} / ${fmtTimeMs(clip.edit.trimEndSec - clip.edit.trimStartSec)}`;
  }
  const video = document.getElementById("stage-video") as HTMLVideoElement | null;
  if (video && Math.abs(video.currentTime - local.playhead) > 0.35) {
    video.currentTime = local.playhead;
  }
  const canvas = document.getElementById("wave-canvas") as HTMLCanvasElement | null;
  if (canvas) drawWave(canvas, project, clip);
  document.querySelectorAll(".transcript .w").forEach((el) => {
    const start = Number((el as HTMLElement).dataset.start);
    const end = Number((el as HTMLElement).dataset.end);
    el.classList.toggle("now", local.playhead >= start && local.playhead <= end);
    el.classList.toggle("done", local.playhead > end);
  });
}

function togglePlay(project: Project, clip: Clip): void {
  local.playing = !local.playing;
  const btn = document.getElementById("play-btn");
  if (btn) btn.replaceChildren(icon(local.playing ? "pause" : "play", 15));
  const video = document.getElementById("stage-video") as HTMLVideoElement | null;
  if (!local.playing) {
    cancelAnimationFrame(local.raf);
    video?.pause();
    emit();
    return;
  }
  if (local.playhead >= clip.edit.trimEndSec - 0.05) local.playhead = clip.edit.trimStartSec;
  if (video) {
    video.currentTime = local.playhead;
    void video.play().catch(() => undefined);
  }
  local.lastTick = performance.now();
  const tick = (now: number) => {
    if (!local.playing || !document.getElementById("stage-preview")) {
      local.playing = false;
      return;
    }
    const dt = (now - local.lastTick) / 1000;
    local.lastTick = now;
    local.playhead += dt;
    if (local.playhead >= clip.edit.trimEndSec) {
      local.playhead = clip.edit.trimEndSec;
      local.playing = false;
      video?.pause();
      syncPlaybackDom(project, clip);
      emit();
      return;
    }
    syncPlaybackDom(project, clip);
    local.raf = requestAnimationFrame(tick);
  };
  local.raf = requestAnimationFrame(tick);
}

/* ---------------- right: controls ---------------- */

function numField(id: string, label: string, value: number, onChange: (v: number) => void): HTMLElement {
  const input = h("input", { id, type: "number", value: String(Math.round(value)) }) as HTMLInputElement;
  input.addEventListener("change", () => {
    const v = Number(input.value);
    if (Number.isFinite(v)) onChange(v);
  });
  return h("label", { class: "numfield" }, h("small", {}, label), input);
}

function sliderRow(
  label: string,
  min: number,
  max: number,
  step: number,
  value: number,
  format: (v: number) => string,
  onInput: (v: number) => void,
  onCommit: () => void,
): HTMLElement {
  const val = h("span", { class: "val" }, format(value));
  const input = h("input", {
    type: "range", min: String(min), max: String(max), step: String(step), value: String(value),
    "aria-label": label,
  }) as HTMLInputElement;
  input.addEventListener("input", () => {
    const v = Number(input.value);
    val.textContent = format(v);
    onInput(v);
  });
  input.addEventListener("change", onCommit);
  return h("div", { class: "ctl-row" }, h("span", {}, label), input, val);
}

function toggleRow(label: string, on: boolean, onChange: (v: boolean) => void, disabled = false): HTMLElement {
  const b = h("button", {
    type: "button",
    class: `toggle${on ? "" : " off"}`,
    role: "switch",
    "aria-checked": String(on),
    "aria-label": label,
  });
  b.disabled = disabled;
  b.addEventListener("click", () => onChange(!on));
  return h("div", { class: "ctl-row" }, h("span", {}, label), b);
}

function rightPanel(project: Project, clip: Clip, words: Word[]): HTMLElement {
  const cap = clip.edit.caption;
  const presetName =
    Math.abs(cap.y - POSITION_PRESETS.top.y) < 40 ? "top"
    : Math.abs(cap.y - POSITION_PRESETS.center.y) < 40 ? "center"
    : Math.abs(cap.y - POSITION_PRESETS.bottom.y) < 40 ? "bottom"
    : "";
  const presets = h("div", { class: "pos-presets" });
  for (const name of ["top", "center", "bottom"] as const) {
    const b = h("button", { type: "button", class: presetName === name ? "on" : "" },
      name.charAt(0).toUpperCase() + name.slice(1));
    b.addEventListener("click", () => {
      cap.x = POSITION_PRESETS[name].x;
      cap.y = POSITION_PRESETS[name].y;
      saveEdit(project, clip);
      emit();
    });
    presets.append(b);
  }

  const applyNum = (fn: (v: number) => void) => (v: number) => {
    fn(v);
    saveEdit(project, clip);
    emit();
  };

  const fontSelect = selectEl(
    [...new Set([cap.font, ...FONTS])].map((f) => ({ value: f, label: f })),
    cap.font,
    (v) => {
      cap.font = v;
      saveEdit(project, clip);
      emit();
    },
  );
  const animSelect = selectEl(
    [
      { value: "none", label: "None" },
      { value: "pop", label: "Pop" },
      { value: "karaoke", label: "Karaoke" },
      { value: "typewriter", label: "Typewriter" },
    ],
    cap.animation,
    (v) => {
      cap.animation = v as CaptionAnimation;
      saveEdit(project, clip);
      emit();
    },
  );

  const swatches = h("span", { class: "swatches" });
  for (const color of SWATCHES) {
    const b = h("button", {
      type: "button",
      class: cap.highlightColor.toLowerCase() === color.toLowerCase() ? "on" : "",
      title: color,
      "aria-label": `Highlight ${color}`,
    });
    b.style.background = color;
    b.addEventListener("click", () => {
      cap.highlightColor = color;
      saveEdit(project, clip);
      emit();
    });
    swatches.append(b);
  }
  const colorInput = h("input", {
    type: "color", class: "color-input", value: cap.highlightColor, "aria-label": "Custom highlight colour",
  }) as HTMLInputElement;
  colorInput.addEventListener("change", () => {
    cap.highlightColor = colorInput.value;
    saveEdit(project, clip);
    emit();
  });
  swatches.append(colorInput);

  const transcript = h("div", { class: "transcript" });
  if (words.length === 0) {
    transcript.append(h("span", { class: "hint" }, "No transcript words in this clip range yet."));
  }
  words.forEach((w, i) => {
    if (i > 0) transcript.append(document.createTextNode(" "));
    const span = h("span", {
      class: `w${local.playhead > w.endSec ? " done" : ""}${local.playhead >= w.startSec && local.playhead <= w.endSec ? " now" : ""}`,
      "data-start": String(w.startSec),
      "data-end": String(w.endSec),
      title: fmtTime(w.startSec),
    }, w.text);
    span.addEventListener("click", () => {
      local.playhead = w.startSec;
      syncPlaybackDom(project, clip);
      emit();
    });
    transcript.append(span);
  });

  const editText = h("textarea", {
    class: "input", rows: "3", "aria-label": "Edit caption text",
  }) as HTMLTextAreaElement;
  editText.value = clip.edit.transcriptText;
  editText.addEventListener("change", () => {
    clip.edit.transcriptText = editText.value;
    saveEdit(project, clip);
    toast("Caption text saved — word timing stays synced.");
    emit();
  });

  const reset = h("button", { class: "btn", type: "button" }, "Reset position");
  reset.addEventListener("click", () => {
    cap.x = POSITION_PRESETS.bottom.x;
    cap.y = POSITION_PRESETS.bottom.y;
    cap.width = 880;
    cap.scale = 1;
    saveEdit(project, clip);
    emit();
  });
  const applyAll = h("button", { class: "btn", type: "button" }, "Apply style to all clips");
  applyAll.addEventListener("click", async () => {
    try {
      await invoke("apply_style_to_all", { projectId: project.id, clipId: clip.id });
      toast("Style applied to every clip in this project.");
    } catch (e) {
      toast(errText(e));
    }
  });
  const saveQueue = h("button", { class: "btn primary", type: "button" }, "Save & Queue");
  saveQueue.addEventListener("click", async () => {
    try {
      await invoke("update_clip_edit", { projectId: project.id, clipId: clip.id, edit: clip.edit });
      if (!clip.selected) {
        clip.selected = true;
        await invoke("update_clip_selection", { projectId: project.id, clipId: clip.id, selected: true });
      }
      navigate("publish");
    } catch (e) {
      toast(errText(e));
    }
  });

  return h(
    "aside",
    { class: "ed-right" },
    h("h3", {}, "Subtitle position"),
    h("p", {}, "Mouse drag, preset, or exact numbers — centre snap guides appear while dragging."),
    h("span", { class: "label" }, "Preset"),
    presets,
    h(
      "div",
      { class: "numrow" },
      numField("num-x", "POSITION X", cap.x, applyNum((v) => (cap.x = clamp(v, 0, 1080)))),
      numField("num-y", "POSITION Y", cap.y, applyNum((v) => (cap.y = clamp(v, 0, 1920)))),
      numField("num-w", "WIDTH", cap.width, applyNum((v) => (cap.width = clamp(v, 240, 1040)))),
      numField("num-scale", "SCALE %", cap.scale * 100, applyNum((v) => (cap.scale = clamp(v / 100, 0.4, 2.5)))),
    ),
    h(
      "div",
      { class: "ctl" },
      h("span", { class: "label" }, "Style"),
      h("div", { class: "ctl-row" }, h("span", {}, "Font"), fontSelect),
      sliderRow("Text size", 32, 110, 1, cap.sizePx, (v) => `${v}px`,
        (v) => {
          cap.sizePx = v;
          const box = document.getElementById("capbox");
          if (box) positionBox(box, clip);
        },
        () => { saveEdit(project, clip); emit(); }),
      sliderRow("Stroke / outline", 0, 14, 1, cap.strokePx, (v) => `${v}px`,
        (v) => (cap.strokePx = v),
        () => { saveEdit(project, clip); emit(); }),
      h("div", { class: "ctl-row" }, h("span", {}, "Highlight colour"), swatches),
      toggleRow("Background box", cap.background, (v) => {
        cap.background = v;
        saveEdit(project, clip);
        emit();
      }),
      h("div", { class: "ctl-row" }, h("span", {}, "Word animation"), animSelect),
      toggleRow("Safe-area guides", local.showGuides, (v) => {
        local.showGuides = v;
        emit();
      }),
      toggleRow("Snap to centre", local.snap, (v) => {
        local.snap = v;
        emit();
      }),
    ),
    h(
      "div",
      { class: "ctl" },
      h("span", { class: "label" }, "Crop"),
      sliderRow("Manual crop offset", -1, 1, 0.05, clip.edit.cropX,
        (v) => (v === 0 ? "Centre" : v < 0 ? `L ${Math.abs(v).toFixed(2)}` : `R ${v.toFixed(2)}`),
        (v) => {
          clip.edit.cropX = v;
          const video = document.getElementById("stage-video") as HTMLVideoElement | null;
          if (video) video.style.objectPosition = `${50 + v * 50}% 50%`;
        },
        () => { saveEdit(project, clip); emit(); }),
      h("div", { class: "ctl-row" },
        h("span", {}, "Face-track crop"),
        h("span", { class: "pill grey" }, "Planned")),
      h("p", { class: "hint" }, "Face tracking is not in this build yet — use the manual crop offset above."),
    ),
    h(
      "div",
      { class: "ctl" },
      h("span", { class: "label" }, "Transcript"),
      h("p", { class: "hint", style: "margin:6px 0 8px" }, "Click any word to jump. Edit text below — timing stays synced."),
      transcript,
      h("div", { style: "height:9px" }),
      editText,
    ),
    h("div", { class: "ed-actions" }, reset, saveQueue),
    h("div", { style: "margin-top:9px" }, (() => { applyAll.classList.add("block"); return applyAll; })()),
  );
}

export function renderEditor(): HTMLElement {
  const project = currentProject();
  const clip = currentClip();
  if (!project || !clip) {
    const go = h("button", { class: "btn primary", type: "button" }, "Create a project");
    go.addEventListener("click", () => navigate("create"));
    return h(
      "div",
      { class: "content" },
      emptyState(
        "Nothing to edit yet",
        "Generate clips from a video first, then open one here to position subtitles, change templates and trim timing.",
        go,
      ),
    );
  }
  if (local.lastClipId !== clip.id) {
    local.lastClipId = clip.id;
    local.playhead = clip.edit.trimStartSec;
    local.playing = false;
  }
  local.playhead = clamp(local.playhead, clip.edit.trimStartSec, clip.edit.trimEndSec);
  const words = clipWords(project, clip);

  return h(
    "div",
    { class: "content ed" },
    templateList(project, clip),
    h("div", { class: "ed-center" }, stage(project, clip, words), timeline(project, clip, words)),
    rightPanel(project, clip, words),
  );
}
