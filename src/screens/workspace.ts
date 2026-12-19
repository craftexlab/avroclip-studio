import { invoke, errText, IN_TAURI, FIXTURE, fileUrl } from "../api";
import { backdrop, captionFromTemplate, captionTextEl } from "../caption";
import { emptyState, field, fmtTime, h, icon, pill, seg, selectEl, statusPill } from "../dom";
import { currentClip, currentProject, emit, navigate, refreshApp, store, toast } from "../store";
import type { Clip, CreateOptions, Language, Mode, Project } from "../types";

const local = {
  url: "",
  clipCount: 10,
  customCount: false,
  clipLengthSec: 45 as number | null,
  language: "auto" as Language,
  mode: "audio-first" as Mode,
  topN: 5,
  outputDir: "",
  busy: "",
  seededFromSettings: false,
};

function options(): CreateOptions {
  return {
    clipCount: local.clipCount,
    clipLengthSec: local.clipLengthSec,
    language: local.language,
    mode: local.mode,
  };
}

async function generate(fromFile: boolean): Promise<void> {
  if (!IN_TAURI && !FIXTURE) {
    toast("Engine not available — open AvroClip Studio on your PC to generate clips.");
    return;
  }
  try {
    local.busy = "generate";
    emit();
    if (fromFile) {
      const path = await invoke<string | null>("pick_video_file");
      if (!path) return;
      await invoke("create_project_from_file", { path, options: options() });
    } else {
      const url = local.url.trim();
      if (!url) {
        toast("Paste a YouTube link first.");
        return;
      }
      await invoke("create_project_from_url", { url, options: options() });
    }
    toast("Generating clips on this PC — progress shows below.");
    await refreshApp(false);
  } catch (e) {
    toast(errText(e));
  } finally {
    local.busy = "";
    emit();
  }
}

async function exportClips(clips: Clip[]): Promise<void> {
  const project = currentProject();
  if (!project || clips.length === 0) {
    toast("Select at least one clip to export.");
    return;
  }
  const outputDir = local.outputDir || store.app?.settings.outputDir || "";
  if (!outputDir) {
    toast("Choose an output folder first.");
    return;
  }
  try {
    local.busy = "export";
    emit();
    await invoke("export_clips", {
      projectId: project.id,
      clipIds: clips.map((c) => c.id),
      outputDir,
    });
    toast(`Exporting ${clips.length} clip${clips.length > 1 ? "s" : ""} to ${outputDir}`);
    await refreshApp();
  } catch (e) {
    toast(errText(e));
  } finally {
    local.busy = "";
    emit();
  }
}

function jobBox(): HTMLElement | null {
  const job = store.job;
  if (!job || job.percent >= 100) return null;
  const cancel = h("button", { class: "btn small danger", type: "button" }, "Cancel job");
  cancel.addEventListener("click", async () => {
    try {
      await invoke("cancel_job", { jobId: job.jobId });
      store.job = null;
      toast("Job cancelled.");
    } catch (e) {
      toast(errText(e));
    }
    emit();
  });
  const bar = h("div", { class: "bar" }, h("i"));
  (bar.firstChild as HTMLElement).style.width = `${Math.min(100, Math.max(0, job.percent))}%`;
  return h(
    "div",
    { class: "panel", style: "padding:14px 16px" },
    h(
      "div",
      { class: "progress-box" },
      h(
        "div",
        { class: "progress-row" },
        h("span", { class: "stage" }, job.stage || "Working"),
        h("span", { class: "msg" }, job.message),
        h("span", { class: "pct" }, `${Math.round(job.percent)}%`),
        cancel,
      ),
      bar,
    ),
  );
}

function importPanel(project: Project | null): HTMLElement {
  const urlInput = h("input", {
    type: "url",
    placeholder: "Paste a YouTube link — youtube.com/watch?v=…",
    value: local.url,
    "aria-label": "YouTube link",
  }) as HTMLInputElement;
  urlInput.addEventListener("input", () => (local.url = urlInput.value));
  urlInput.addEventListener("keydown", (e) => {
    if (e.key === "Enter") void generate(false);
  });

  const openFile = h("button", { class: "btn big", type: "button" }, icon("folder"), "Open file");
  openFile.addEventListener("click", () => void generate(true));
  const gen = h(
    "button",
    { class: "btn primary big", type: "button" },
    local.busy === "generate" ? "Starting…" : "Generate clips",
  );
  gen.disabled = local.busy === "generate";
  gen.addEventListener("click", () => void generate(false));

  const countSeg = seg<number>(
    [
      { value: 5, label: "5" },
      { value: 10, label: "10" },
      { value: 15, label: "15" },
      { value: 20, label: "20" },
      { value: -1, label: "Custom" },
    ],
    local.customCount ? -1 : local.clipCount,
    (v) => {
      if (v === -1) {
        local.customCount = true;
      } else {
        local.customCount = false;
        local.clipCount = v;
      }
      emit();
    },
  );
  const countWrap = h("div", { style: "display:flex;gap:8px;align-items:center" }, countSeg);
  if (local.customCount) {
    const custom = h("input", {
      class: "input custom-count",
      type: "number",
      min: "1",
      max: "50",
      value: String(local.clipCount),
      "aria-label": "Custom clip count",
    }) as HTMLInputElement;
    custom.addEventListener("change", () => {
      local.clipCount = Math.min(50, Math.max(1, Number(custom.value) || 10));
    });
    countWrap.append(custom);
  }

  const sourceInfo = project
    ? `${fmtTime(project.durationSec)} · ${project.language.toUpperCase()} · ${project.clips.length} clips`
    : "No project yet";

  return h(
    "section",
    { class: "panel import" },
    h("h2", {}, "New project"),
    h("p", {}, "Paste a YouTube link or open a video file. Processing runs on this PC — no API cost."),
    h("div", { class: "urlrow" }, h("div", { class: "url" }, icon("link"), urlInput), openFile, gen),
    h(
      "div",
      { class: "opts" },
      h("div", { class: "opt" }, h("span", { class: "label" }, "Clips"), countWrap),
      h(
        "div",
        { class: "opt" },
        h("span", { class: "label" }, "Length"),
        seg<string>(
          [
            { value: "30", label: "30s" },
            { value: "45", label: "45s" },
            { value: "60", label: "60s" },
            { value: "auto", label: "Auto" },
          ],
          local.clipLengthSec === null ? "auto" : String(local.clipLengthSec),
          (v) => (local.clipLengthSec = v === "auto" ? null : Number(v)),
        ),
      ),
      h(
        "div",
        { class: "opt" },
        h("span", { class: "label" }, "Language"),
        seg<Language>(
          [
            { value: "auto", label: "Auto" },
            { value: "bn", label: "Bangla" },
            { value: "en", label: "English" },
          ],
          local.language,
          (v) => (local.language = v),
        ),
      ),
      h(
        "div",
        { class: "opt" },
        h("span", { class: "label" }, "Download mode"),
        seg<Mode>(
          [
            { value: "audio-first", label: "Audio-first" },
            { value: "full", label: "Full video" },
          ],
          local.mode,
          (v) => (local.mode = v),
        ),
      ),
      h(
        "div",
        { class: "opt", style: "margin-left:auto;text-align:right" },
        h("span", { class: "label" }, "Source"),
        h("span", { style: "color:#8b9099;font-size:12px" }, sourceInfo),
      ),
    ),
  );
}

function clipsTable(project: Project): HTMLElement {
  const selected = project.clips.filter((c) => c.selected);
  const topSelect = selectEl(
    [3, 5, 10, 15, 20].map((n) => ({ value: String(n), label: `Top ${n}` })),
    String(local.topN),
    (v) => (local.topN = Number(v)),
  );
  topSelect.style.width = "auto";
  const applyTop = h("button", { class: "btn small", type: "button" }, "Select");
  applyTop.addEventListener("click", async () => {
    try {
      await invoke("select_top_clips", { projectId: project.id, count: local.topN });
      await refreshApp();
    } catch (e) {
      toast(errText(e));
    }
  });

  const head = h(
    "div",
    { class: "panel-head" },
    h("b", {}, "Ranked clips"),
    h("span", {}, `${project.clips.length} found · ${selected.length} selected · sorted by score`),
    h("span", { class: "spacer" }),
    topSelect,
    applyTop,
  );

  if (project.clips.length === 0) {
    return h(
      "section",
      { class: "panel clips" },
      head,
      emptyState(
        "No clips yet",
        "Generate clips from a YouTube link or a video file above. Ranked clips will appear here with scores.",
      ),
    );
  }

  const tbody = h("tbody");
  for (const clip of [...project.clips].sort((a, b) => a.rank - b.rank)) {
    const cb = h("input", { class: "cb", type: "checkbox", "aria-label": `Select clip ${clip.rank}` }) as HTMLInputElement;
    cb.checked = clip.selected;
    cb.addEventListener("click", (e) => e.stopPropagation());
    cb.addEventListener("change", async () => {
      clip.selected = cb.checked;
      emit();
      try {
        await invoke("update_clip_selection", {
          projectId: project.id,
          clipId: clip.id,
          selected: cb.checked,
        });
      } catch (e) {
        toast(errText(e));
        await refreshApp();
      }
    });

    const thumb = h("div", { class: "thumb" });
    thumb.style.background = backdrop(clip.id);
    const words = clip.title.split(/\s+/);
    thumb.append(
      h("i", {}, words.slice(0, 3).join(" ").toUpperCase()),
      h("u", {}, words.slice(3, 6).join(" ")),
    );

    const scoreBar = h("span", { class: "bar" }, h("i"));
    (scoreBar.firstChild as HTMLElement).style.width = `${Math.min(100, clip.score)}%`;

    const row = h(
      "tr",
      { class: clip.id === store.currentClipId ? "sel" : "" },
      h("td", { style: "width:36px" }, cb),
      h("td", { class: "mono", style: "width:34px" }, String(clip.rank)),
      h("td", { style: "width:54px" }, thumb),
      h(
        "td",
        {},
        h("div", { class: "clip-title" }, clip.title),
        h(
          "div",
          { class: "clip-sub mono" },
          `${fmtTime(clip.startSec)} – ${fmtTime(clip.endSec)} · ${Math.round(clip.endSec - clip.startSec)}s`,
        ),
      ),
      h("td", { style: "width:150px" }, h("div", { class: "score" }, scoreBar, h("b", {}, String(Math.round(clip.score))))),
      h("td", { style: "width:120px" }, statusPill(clip.status)),
    );
    row.addEventListener("click", () => {
      store.currentClipId = clip.id;
      emit();
    });
    row.addEventListener("dblclick", () => {
      store.currentClipId = clip.id;
      navigate("editor");
    });
    tbody.append(row);
  }

  const table = h(
    "table",
    {},
    h(
      "thead",
      {},
      h(
        "tr",
        {},
        h("th", { style: "width:36px" }),
        h("th", { style: "width:34px" }, "#"),
        h("th", { style: "width:54px" }),
        h("th", {}, "Clip"),
        h("th", { style: "width:150px" }, "Score"),
        h("th", { style: "width:120px" }, "Status"),
      ),
    ),
    tbody,
  );

  const outDir = local.outputDir || store.app?.settings.outputDir || "";
  const pickOut = h("button", { class: "btn small", type: "button" }, icon("folder", 14), "Output folder");
  pickOut.addEventListener("click", async () => {
    try {
      const dir = await invoke<string | null>("pick_output_folder");
      if (dir) {
        local.outputDir = dir;
        emit();
      }
    } catch (e) {
      toast(errText(e));
    }
  });
  const expSel = h(
    "button",
    { class: "btn small primary", type: "button" },
    `Export selected (${selected.length})`,
  );
  expSel.disabled = selected.length === 0 || local.busy === "export";
  expSel.addEventListener("click", () => void exportClips(selected));
  const expAll = h("button", { class: "btn small", type: "button" }, "Export all");
  expAll.disabled = local.busy === "export";
  expAll.addEventListener("click", () => void exportClips(project.clips));

  return h(
    "section",
    { class: "panel clips" },
    head,
    h("div", { class: "table-wrap" }, table),
    h(
      "div",
      { class: "export-row" },
      pickOut,
      h("span", { class: "outdir", title: outDir }, outDir || "No output folder chosen"),
      h("span", { class: "spacer" }),
      expAll,
      expSel,
    ),
  );
}

function inspector(project: Project): HTMLElement {
  const clip = currentClip();
  if (!clip) {
    return h(
      "aside",
      { class: "panel inspector" },
      emptyState("No clip selected", "Generate clips, then select one to inspect its score and preview."),
    );
  }

  const preview = h("div", { class: "preview9" });
  preview.style.background = backdrop(clip.id);
  const videoSrc = fileUrl(project.sourcePath);
  if (videoSrc) {
    const v = h("video", { src: videoSrc, muted: true, playsinline: true, preload: "metadata" });
    v.addEventListener("loadedmetadata", () => {
      v.currentTime = clip.edit.trimStartSec;
    });
    preview.append(v);
  }
  const capLayer = h("div", { class: "cap-layer" });
  const cap = captionTextEl((clip.title || clip.edit.transcriptText).split(/\s+/).slice(0, 6).join(" "), {
    font: clip.edit.caption.font,
    fontSizePx: Math.max(13, (clip.edit.caption.sizePx * 168) / 1080) * clip.edit.caption.scale,
    highlightColor: clip.edit.caption.highlightColor,
    strokePx: clip.edit.caption.strokePx,
    background: clip.edit.caption.background,
    uppercase: true,
  });
  cap.style.position = "absolute";
  cap.style.left = "50%";
  cap.style.top = `${(clip.edit.caption.y / 1920) * 100}%`;
  cap.style.width = `${(clip.edit.caption.width / 1080) * 100}%`;
  cap.style.transform = "translate(-50%, -50%)";
  capLayer.append(cap);
  preview.append(capLayer, h("span", { class: "safe" }));

  const breakdownRows = (
    [
      ["Hook", clip.breakdown.hook],
      ["Retention", clip.breakdown.retention],
      ["Clarity", clip.breakdown.clarity],
      ["Shareability", clip.breakdown.shareability],
    ] as [string, number][]
  ).map(([name, v]) => {
    const bar = h("span", { class: "bar" }, h("i"));
    (bar.firstChild as HTMLElement).style.width = `${Math.min(100, Math.max(0, v))}%`;
    return h("div", {}, h("span", {}, name), bar, h("b", {}, String(Math.round(v))));
  });

  const tplSelect = selectEl(
    store.templates.length
      ? store.templates.map((t) => ({ value: t.id, label: t.name }))
      : [{ value: clip.edit.caption.templateId, label: clip.edit.caption.templateId || "Default" }],
    clip.edit.caption.templateId,
    async (id) => {
      const t = store.templates.find((x) => x.id === id);
      if (!t) return;
      clip.edit.caption = captionFromTemplate(t, clip.edit.caption);
      emit();
      try {
        await invoke("update_clip_edit", { projectId: project.id, clipId: clip.id, edit: clip.edit });
      } catch (e) {
        toast(errText(e));
      }
    },
  );

  const openEditor = h("button", { class: "btn", type: "button" }, icon("scissors", 14), "Open in Editor");
  openEditor.addEventListener("click", () => navigate("editor"));
  const addQueue = h("button", { class: "btn green", type: "button" }, icon("upload", 14), "Add to Queue");
  addQueue.addEventListener("click", async () => {
    if (!clip.selected) {
      clip.selected = true;
      try {
        await invoke("update_clip_selection", { projectId: project.id, clipId: clip.id, selected: true });
      } catch {
        /* selection is also kept locally; publish screen re-reads state */
      }
    }
    navigate("publish");
  });

  return h(
    "aside",
    { class: "panel inspector" },
    preview,
    h(
      "div",
      { style: "display:flex;justify-content:space-between;align-items:center;gap:10px" },
      h("b", { style: "font-size:13.5px" }, `Clip #${clip.rank}`),
      pill(`Score ${Math.round(clip.score)} / 100`, clip.score >= 80 ? "green" : "amber"),
    ),
    h("div", { class: "clip-sub", style: "margin-top:4px" }, clip.title),
    h("div", { class: "breakdown" }, ...breakdownRows),
    field("Subtitle template", tplSelect),
    clip.exportPath
      ? h("p", { class: "hint", style: "margin-top:10px;word-break:break-all" }, `Exported: ${clip.exportPath}`)
      : null,
    h("div", { class: "insp-actions" }, openEditor, addQueue),
  );
}

export function renderWorkspace(): HTMLElement {
  const s = store.app?.settings;
  if (s && !local.seededFromSettings) {
    local.clipCount = s.clipCount;
    local.clipLengthSec = s.clipLengthSec;
    local.language = s.language;
    local.mode = s.mode;
    local.seededFromSettings = true;
  }
  const project = currentProject();
  const wrap = h("div", { class: "content ws" });

  if (store.loadError && !FIXTURE) {
    wrap.append(
      h(
        "div",
        { class: "banner" },
        icon("alert"),
        h("span", {}, "Local engine not connected. Open AvroClip Studio on your PC — projects, clips and settings will load from there."),
      ),
    );
  } else if (store.app && !store.app.setup.modelReady) {
    const go = h("button", { class: "btn small primary", type: "button" }, "Finish setup");
    go.addEventListener("click", () => navigate("setup"));
    wrap.append(
      h(
        "div",
        { class: "banner" },
        icon("alert"),
        h("span", {}, "Setup incomplete — the transcription model is not downloaded yet."),
        h("span", { class: "spacer" }),
        go,
      ),
    );
  }

  wrap.append(importPanel(project));
  const job = jobBox();
  if (job) wrap.append(job);

  if (!project) {
    wrap.append(
      h(
        "section",
        { class: "panel", style: "flex:1;display:flex" },
        emptyState(
          "No projects yet",
          "Paste a YouTube link or open a video file above. AvroClip finds the strongest moments, ranks them, and prepares captioned 9:16 clips — all on this PC.",
        ),
      ),
    );
    return wrap;
  }

  wrap.append(h("div", { class: "ws-split" }, clipsTable(project), inspector(project)));
  return wrap;
}
