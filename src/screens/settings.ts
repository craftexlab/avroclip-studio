import { invoke, errText } from "../api";
import { field, h, icon, pill, seg, selectEl } from "../dom";
import { emit, navigate, refreshApp, store, toast } from "../store";
import type { Language, Mode, ModelName, Settings } from "../types";

const MODEL_INFO: Record<ModelName, string> = {
  tiny: "Fastest, lowest accuracy. ~75 MB.",
  base: "Fast, decent Bangla/English. ~145 MB.",
  small: "Recommended balance for 8 GB RAM. ~465 MB.",
  medium: "Best accuracy, slower on CPU. ~1.5 GB.",
};

const local = { busy: "", model: "" as ModelName | "" };

function setupChecklist(): HTMLElement {
  const setup = store.app?.setup;
  const rows: [string, boolean, string][] = setup
    ? [
        ["yt-dlp (downloader)", setup.ytdlpReady, setup.ytdlpVersion || ""],
        ["FFmpeg (rendering)", setup.ffmpegReady, "bundled"],
        ["Whisper (transcription)", setup.whisperReady, ""],
        ["Speech model", setup.modelReady, setup.modelName || "not downloaded"],
      ]
    : [];
  return h(
    "section",
    { class: "panel set-card" },
    h("h3", {}, "Engine status"),
    setup
      ? h("div", { style: "display:flex;flex-direction:column;gap:11px" },
          ...rows.map(([name, ok, detail]) =>
            h("div", { class: "check-row" },
              h("span", { class: `dot${ok ? "" : " off"}` }),
              h("span", {}, name),
              detail ? h("span", { class: "hint mono" }, detail) : null,
              h("span", { class: "st" }, pill(ok ? "Ready" : "Missing", ok ? "green" : "red")))))
      : h("p", {}, "Engine status loads from the local app on your PC."),
  );
}

function modelCard(): HTMLElement {
  const settings = store.app?.settings;
  const setup = store.app?.setup;
  const model = (local.model || settings?.model || "small") as ModelName;
  const job = store.job;
  const downloading = job && /model|download/i.test(`${job.stage} ${job.message}`);

  const select = selectEl(
    (Object.keys(MODEL_INFO) as ModelName[]).map((m) => ({
      value: m,
      label: `${m.charAt(0).toUpperCase() + m.slice(1)}${setup?.modelReady && setup.modelName === m ? " (installed)" : ""}`,
    })),
    model,
    (v) => {
      local.model = v as ModelName;
      emit();
    },
  );

  const download = h("button", { class: "btn primary", type: "button" },
    icon("download", 14),
    setup?.modelReady && setup.modelName === model ? "Re-download model" : `Download ${model} model`);
  download.disabled = local.busy === "model";
  download.addEventListener("click", async () => {
    try {
      local.busy = "model";
      emit();
      await invoke("download_model", { model });
      toast("Model download started — progress shows here.");
      await refreshApp();
    } catch (e) {
      toast(errText(e));
    } finally {
      local.busy = "";
      emit();
    }
  });

  const children: (HTMLElement | null)[] = [
    h("h3", {}, "Transcription model"),
    h("p", {}, "Whisper runs fully on this PC. Bigger models transcribe Bangla more accurately but take longer."),
    field("Model", select, MODEL_INFO[model]),
    download,
  ];
  if (downloading) {
    const bar = h("div", { class: "bar" }, h("i"));
    (bar.firstChild as HTMLElement).style.width = `${Math.min(100, job.percent)}%`;
    children.push(
      h("div", { class: "progress-box" },
        h("div", { class: "progress-row" },
          h("span", { class: "stage" }, job.stage || "Downloading"),
          h("span", { class: "msg" }, job.message),
          h("span", { class: "pct" }, `${Math.round(job.percent)}%`)),
        bar),
    );
  }
  return h("section", { class: "panel set-card" }, ...children.filter(Boolean) as HTMLElement[]);
}

function toolsCard(): HTMLElement {
  const setup = store.app?.setup;
  const update = h("button", { class: "btn", type: "button" }, icon("refresh", 14), "Update yt-dlp");
  update.disabled = local.busy === "ytdlp";
  update.addEventListener("click", async () => {
    try {
      local.busy = "ytdlp";
      emit();
      await invoke("update_ytdlp");
      toast("yt-dlp updated.");
      await refreshApp();
    } catch (e) {
      toast(errText(e));
    } finally {
      local.busy = "";
      emit();
    }
  });
  const cleanup = h("button", { class: "btn danger", type: "button" }, icon("trash", 14), "Clean up storage");
  cleanup.disabled = local.busy === "cleanup";
  cleanup.addEventListener("click", async () => {
    try {
      local.busy = "cleanup";
      emit();
      await invoke("cleanup_storage");
      toast("Temporary downloads and caches cleaned. Projects and exports are kept.");
      await refreshApp();
    } catch (e) {
      toast(errText(e));
    } finally {
      local.busy = "";
      emit();
    }
  });
  return h(
    "section",
    { class: "panel set-card" },
    h("h3", {}, "Tools & storage"),
    h("p", {}, `yt-dlp version: ${setup?.ytdlpVersion || "unknown"}. YouTube changes often — update yt-dlp if downloads start failing.`),
    h("div", { style: "display:flex;gap:9px;flex-wrap:wrap" }, update, cleanup),
    h("p", { class: "hint" }, "Cleanup removes downloaded source audio/video and render cache. It never deletes projects or exported clips."),
  );
}

function defaultsCard(): HTMLElement {
  const settings = store.app?.settings;
  if (!settings) {
    return h("section", { class: "panel set-card" },
      h("h3", {}, "Defaults"),
      h("p", {}, "Defaults load from the local app on your PC."));
  }
  const draft: Settings = { ...settings };

  const outRow = h("div", { style: "display:flex;gap:9px" });
  const outInput = h("input", { class: "input mono", type: "text", value: draft.outputDir }) as HTMLInputElement;
  outInput.addEventListener("input", () => (draft.outputDir = outInput.value));
  const pick = h("button", { class: "btn", type: "button" }, icon("folder", 14), "Browse");
  pick.addEventListener("click", async () => {
    try {
      const dir = await invoke<string | null>("pick_output_folder");
      if (dir) {
        draft.outputDir = dir;
        outInput.value = dir;
      }
    } catch (e) {
      toast(errText(e));
    }
  });
  outRow.append(outInput, pick);

  const save = h("button", { class: "btn primary", type: "button" }, "Save defaults");
  save.addEventListener("click", async () => {
    try {
      await invoke("update_settings", { settings: draft });
      toast("Defaults saved.");
      await refreshApp();
    } catch (e) {
      toast(errText(e));
    }
  });

  return h(
    "section",
    { class: "panel set-card" },
    h("h3", {}, "Defaults for new projects"),
    field("Output folder", outRow),
    h("div", { class: "grid2" },
      field("Language", seg<Language>(
        [
          { value: "auto", label: "Auto" },
          { value: "bn", label: "Bangla" },
          { value: "en", label: "English" },
        ],
        draft.language,
        (v) => (draft.language = v),
      )),
      field("Download mode", seg<Mode>(
        [
          { value: "audio-first", label: "Audio-first" },
          { value: "full", label: "Full video" },
        ],
        draft.mode,
        (v) => (draft.mode = v),
      ))),
    h("div", { class: "grid2" },
      field("Clips per project", seg<number>(
        [5, 10, 15, 20].map((n) => ({ value: n, label: String(n) })),
        [5, 10, 15, 20].includes(draft.clipCount) ? draft.clipCount : 10,
        (v) => (draft.clipCount = v),
      )),
      field("Clip length", seg<string>(
        [
          { value: "30", label: "30s" },
          { value: "45", label: "45s" },
          { value: "60", label: "60s" },
          { value: "auto", label: "Auto" },
        ],
        draft.clipLengthSec === null ? "auto" : String(draft.clipLengthSec),
        (v) => (draft.clipLengthSec = v === "auto" ? null : Number(v)),
      ))),
    save,
  );
}

function oauthCard(): HTMLElement {
  const steps: (string | HTMLElement)[][] = [
    ["Go to ", h("code", {}, "console.cloud.google.com"), " and create a project (free)."],
    ["Enable ", h("code", {}, "YouTube Data API v3"), " from APIs & Services → Library."],
    ["Open ", h("code", {}, "OAuth consent screen"), ", choose External, add your own email as a test user."],
    ["Create credentials → ", h("code", {}, "OAuth client ID"), " → type ", h("code", {}, "Desktop app"), "."],
    ["Download the ", h("code", {}, "client_secret.json"), " file."],
    ["In AvroClip: Publish Queue → ", h("b", {}, "Import client_secret.json"), ", then ", h("b", {}, "Connect YouTube"), " and approve in your browser."],
  ];
  return h(
    "section",
    { class: "panel set-card" },
    h("h3", {}, "YouTube upload setup (one time)"),
    h("p", {}, "Uploads go through your own free Google API project, so quota is yours alone — about 100 uploads a day. Your secret stays on this PC."),
    h("ol", { class: "steps" },
      ...steps.map((parts) => h("li", {}, h("span", {}, ...parts)))),
  );
}

export function renderSettings(): HTMLElement {
  return h(
    "div",
    { class: "content settings" },
    h("div", { class: "settings-grid" },
      setupChecklist(),
      modelCard(),
      defaultsCard(),
      toolsCard(),
      oauthCard()),
  );
}

/** First-run setup: shown when the engine/model is not ready. */
export function renderSetup(): HTMLElement {
  const setup = store.app?.setup;
  const ready = setup && setup.ytdlpReady && setup.ffmpegReady && setup.whisperReady && setup.modelReady;
  const model = (local.model || store.app?.settings.model || "small") as ModelName;
  const job = store.job;

  const download = h("button", { class: "btn primary", type: "button" },
    icon("download", 15), `Download ${model} model`);
  download.disabled = local.busy === "model" || Boolean(setup?.modelReady);
  download.addEventListener("click", async () => {
    try {
      local.busy = "model";
      emit();
      await invoke("download_model", { model });
      toast("Model download started.");
      await refreshApp();
    } catch (e) {
      toast(errText(e));
    } finally {
      local.busy = "";
      emit();
    }
  });
  const cont = h("button", { class: "btn", type: "button" },
    ready ? "Open AvroClip Studio" : "Continue anyway");
  cont.addEventListener("click", () => navigate("create"));

  const children: HTMLElement[] = [
    h("h2", {}, ready ? "Setup complete" : "First-run setup"),
    h("p", {},
      ready
        ? "The local engine is ready. Paste a YouTube link and generate your first clips."
        : "AvroClip runs everything on this PC — downloading, transcription, clip ranking and rendering. One speech model download and you are ready. No API keys, no per-video cost."),
    setupChecklistInner(),
  ];
  if (!setup?.modelReady) {
    children.push(
      field("Speech model", selectEl(
        (Object.keys(MODEL_INFO) as ModelName[]).map((m) => ({
          value: m,
          label: `${m.charAt(0).toUpperCase() + m.slice(1)} — ${MODEL_INFO[m]}`,
        })),
        model,
        (v) => {
          local.model = v as ModelName;
          emit();
        },
      )),
    );
  }
  if (job && job.percent < 100) {
    const bar = h("div", { class: "bar" }, h("i"));
    (bar.firstChild as HTMLElement).style.width = `${Math.min(100, job.percent)}%`;
    const cancel = h("button", { class: "btn small danger", type: "button" }, "Cancel");
    cancel.addEventListener("click", async () => {
      try {
        await invoke("cancel_job", { jobId: job.jobId });
        store.job = null;
      } catch (e) {
        toast(errText(e));
      }
      emit();
    });
    children.push(
      h("div", { class: "progress-box" },
        h("div", { class: "progress-row" },
          h("span", { class: "stage" }, job.stage || "Downloading"),
          h("span", { class: "msg" }, job.message),
          h("span", { class: "pct" }, `${Math.round(job.percent)}%`),
          cancel),
        bar),
    );
  }
  children.push(h("div", { class: "setup-actions" }, download, cont));
  return h("div", { class: "content" },
    h("div", { class: "setup-wrap" }, h("section", { class: "panel setup-card" }, ...children)));
}

function setupChecklistInner(): HTMLElement {
  const setup = store.app?.setup;
  if (!setup) {
    return h("p", { class: "hint" },
      "Engine status is unavailable in a plain browser. Open the AvroClip Studio app on your PC.");
  }
  const rows: [string, boolean, string][] = [
    ["yt-dlp downloader", setup.ytdlpReady, setup.ytdlpVersion],
    ["FFmpeg renderer", setup.ffmpegReady, "bundled"],
    ["Whisper transcription", setup.whisperReady, ""],
    ["Speech model", setup.modelReady, setup.modelName || "needs download"],
  ];
  return h("div", { style: "display:flex;flex-direction:column;gap:11px" },
    ...rows.map(([name, ok, detail]) =>
      h("div", { class: "check-row" },
        h("span", { class: `dot${ok ? "" : " off"}` }),
        h("span", {}, name),
        detail ? h("span", { class: "hint mono" }, detail) : null,
        h("span", { class: "st" }, pill(ok ? "Ready" : "Missing", ok ? "green" : "red")))));
}
