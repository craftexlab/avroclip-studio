import "./styles.css";
import { FIXTURE, FIXTURE_SCREEN, IN_TAURI, invoke, errText, onJobProgress, onUploadProgress } from "./api";
import { h, icon, statusPill } from "./dom";
import {
  currentProject,
  emit,
  navigate,
  refreshAll,
  refreshApp,
  store,
  subscribe,
  toast,
} from "./store";
import type { Screen } from "./types";
import { renderWorkspace } from "./screens/workspace";
import { renderEditor } from "./screens/editor";
import { renderTemplates } from "./screens/templates";
import { renderPublish } from "./screens/publish";
import { renderSettings, renderSetup } from "./screens/settings";

const NAV: { screen: Screen; label: string; icon: Parameters<typeof icon>[0]; kbd?: string }[] = [
  { screen: "create", label: "Create", icon: "plus", kbd: "Ctrl+N" },
  { screen: "clips", label: "Clips", icon: "layers" },
  { screen: "editor", label: "Editor", icon: "scissors" },
  { screen: "publish", label: "Publish Queue", icon: "upload" },
  { screen: "templates", label: "Subtitle Templates", icon: "type" },
];

const CRUMBS: Record<Screen, string> = {
  create: "Create",
  clips: "Clips",
  editor: "Editor",
  publish: "Publish Queue",
  templates: "Subtitle Templates",
  settings: "Settings",
  setup: "Setup",
};

function sidebar(): HTMLElement {
  const project = currentProject();
  const clipCount = project?.clips.length ?? 0;
  const queueCount = store.app?.queue.filter((q) =>
    ["queued", "scheduled", "uploading", "pending"].some((k) => q.status.toLowerCase().includes(k)),
  ).length ?? 0;

  const side = h("aside", { class: "side" }, h("h6", {}, "Workspace"));
  for (const item of NAV) {
    const badge =
      item.screen === "clips" && clipCount > 0 ? h("span", { class: "bdg" }, String(clipCount))
      : item.screen === "publish" && queueCount > 0 ? h("span", { class: "bdg" }, String(queueCount))
      : item.kbd ? h("span", { class: "kbd" }, item.kbd)
      : null;
    const btn = h(
      "button",
      { type: "button", class: `nav${store.screen === item.screen ? " on" : ""}` },
      icon(item.icon),
      item.label,
      badge,
    );
    btn.addEventListener("click", () => navigate(item.screen));
    side.append(btn);
  }

  side.append(h("h6", {}, "Recent projects"));
  const projects = store.app?.projects ?? [];
  if (projects.length === 0) {
    side.append(h("div", { class: "side-empty" }, "No projects yet. Create one from a YouTube link or a file."));
  }
  for (const p of projects.slice(0, 8)) {
    const del = h("span", { class: "del", title: "Delete project" }, icon("trash", 13));
    del.addEventListener("click", async (e) => {
      e.stopPropagation();
      try {
        await invoke("delete_project", { id: p.id });
        if (store.currentProjectId === p.id) store.currentProjectId = null;
        await refreshApp(false);
        toast(`Project "${p.title}" deleted.`);
      } catch (err) {
        toast(errText(err));
      }
    });
    const btn = h(
      "button",
      { type: "button", class: `proj${project?.id === p.id ? " on" : ""}`, title: p.title },
      h("i"),
      h("span", {}, p.title),
      del,
    );
    btn.addEventListener("click", async () => {
      store.currentProjectId = p.id;
      store.currentClipId = p.clips[0]?.id ?? null;
      if (store.screen === "setup") store.screen = "clips";
      emit();
      // Refresh full project (clips + transcript) from the engine.
      try {
        const full = await invoke<typeof p | null>("get_project", { id: p.id });
        if (full && store.app) {
          const idx = store.app.projects.findIndex((x) => x.id === p.id);
          if (idx >= 0) store.app.projects[idx] = full;
          if (!full.clips.some((c) => c.id === store.currentClipId)) {
            store.currentClipId = full.clips[0]?.id ?? null;
          }
          emit();
        }
      } catch {
        /* list data is already shown; a failed refresh is not fatal */
      }
    });
    side.append(btn);
  }

  const settingsBtn = h(
    "button",
    { type: "button", class: `nav${store.screen === "settings" ? " on" : ""}`, style: "margin-top:10px" },
    icon("gear"),
    "Settings",
  );
  settingsBtn.addEventListener("click", () => navigate("settings"));
  side.append(settingsBtn);

  const channel = store.app?.channel;
  const setup = store.app?.setup;
  const engineReady = Boolean(setup?.ytdlpReady && setup?.ffmpegReady && setup?.whisperReady && setup?.modelReady);
  side.append(
    h(
      "div",
      { class: "side-foot" },
      h(
        "div",
        { class: "chan" },
        h("span", { class: `avatar${channel?.connected ? "" : " off"}` },
          (channel?.name || "Y").charAt(0).toUpperCase()),
        h(
          "span",
          {},
          h("b", {}, channel?.connected ? channel.name : "No channel"),
          h("small", {},
            h("i", { class: `dot${channel?.connected ? "" : " off"}` }),
            channel?.connected ? "YouTube connected" : "YouTube not connected"),
        ),
      ),
      h(
        "div",
        { class: "engine" },
        engineReady ? "Local engine ready" : "Local engine setup incomplete",
        h("br"),
        setup?.modelName ? `Whisper ${setup.modelName} · CPU` : "Whisper model not downloaded",
      ),
    ),
  );
  return side;
}

function toolbar(): HTMLElement {
  const project = currentProject();
  const crumbText =
    (store.screen === "clips" || store.screen === "editor") && project
      ? `${project.title} — ${CRUMBS[store.screen]}`
      : CRUMBS[store.screen];
  const exportBtn = h("button", { class: "btn", type: "button" }, "Export");
  exportBtn.addEventListener("click", () => navigate("clips"));
  const publishBtn = h("button", { class: "btn primary", type: "button" }, "Publish");
  publishBtn.addEventListener("click", () => navigate("publish"));
  return h(
    "div",
    { class: "toolbar" },
    h("div", { class: "crumb" }, "Projects / ", h("b", {}, crumbText)),
    h("span", { class: "spacer" }),
    exportBtn,
    publishBtn,
  );
}

function statusbar(): HTMLElement {
  const setup = store.app?.setup;
  const engineReady = Boolean(setup?.ytdlpReady && setup?.ffmpegReady && setup?.whisperReady && setup?.modelReady);
  const queueCount = store.app?.queue.length ?? 0;
  const job = store.job;
  return h(
    "div",
    { class: "statusbar" },
    h("span", {}, h("b", {}, "●"), ` ${engineReady ? "Local engine ready" : IN_TAURI || FIXTURE ? "Setup incomplete" : "Engine not connected"}`),
    setup?.modelName ? h("span", {}, `Whisper ${setup.modelName}`) : null,
    setup?.ffmpegReady ? h("span", {}, "FFmpeg bundled") : null,
    job && job.percent < 100
      ? h("span", {}, `${job.stage} ${Math.round(job.percent)}%`)
      : h("span", {}, `${queueCount} in queue`),
    h(
      "span",
      { class: "right" },
      h("span", {}, `Quota ${store.app?.quotaUsedToday ?? 0} / 100`),
      h("span", { class: "mono" }, "v1.0.0"),
    ),
  );
}

function screenEl(): HTMLElement {
  switch (store.screen) {
    case "create":
    case "clips":
      return renderWorkspace();
    case "editor":
      return renderEditor();
    case "templates":
      return renderTemplates();
    case "publish":
      return renderPublish();
    case "settings":
      return renderSettings();
    case "setup":
      return renderSetup();
  }
}

function render(): void {
  const root = document.getElementById("app");
  if (!root) return;
  const project = currentProject();
  const app = h(
    "div",
    { class: "app" },
    h(
      "div",
      { class: "titlebar" },
      h("div", { class: "logo" }, "A"),
      h("div", { class: "appname" },
        "AvroClip Studio",
        project ? h("span", {}, ` — ${project.title}`) : null),
      h("span", { class: "spacer" }),
      FIXTURE ? h("span", { class: "fixture-badge" }, "FIXTURE DATA — DEV ONLY") : null,
      store.app && !store.app.setup.modelReady && store.screen !== "setup"
        ? statusPill("setup incomplete")
        : null,
    ),
    h(
      "div",
      { class: "body" },
      sidebar(),
      h("div", { class: "main" }, toolbar(), screenEl(), statusbar()),
    ),
    store.toast ? h("div", { class: "toast", role: "status" }, store.toast) : null,
  );
  root.replaceChildren(app);
}

async function boot(): Promise<void> {
  subscribe(render);
  render();

  document.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "n") {
      e.preventDefault();
      navigate("create");
    }
  });

  await onJobProgress((p) => {
    store.job = p;
    if (p.percent >= 100 || /error|cancel|fail|done/i.test(p.stage)) {
      void refreshApp().then(() => {
        setTimeout(() => {
          if (store.job === p) {
            store.job = null;
            emit();
          }
        }, 2500);
      });
    }
    emit();
  });
  await onUploadProgress((p) => {
    const item = store.app?.queue.find((q) => q.id === p.queueId);
    if (item) {
      item.percent = p.percent;
      if (p.status) item.status = p.status;
    }
    // Update in place so an in-progress metadata edit keeps focus.
    const bar = document.querySelector<HTMLElement>(`[data-queue-bar="${CSS.escape(p.queueId)}"] i`);
    if (bar) bar.style.width = `${Math.min(100, p.percent)}%`;
    const cell = document.querySelector<HTMLElement>(`[data-queue-status="${CSS.escape(p.queueId)}"]`);
    if (cell) {
      cell.replaceChildren(
        statusPill(p.percent < 100 ? `Uploading ${Math.round(p.percent)}%` : p.status || "Done"),
      );
    }
    if (p.percent >= 100 || /fail|error|live|done/i.test(p.status)) {
      void refreshApp();
    }
  });

  await refreshAll();

  // First run: incomplete setup goes to the setup screen (fixture can force
  // any screen with ?fixture=1&screen=editor etc. for screenshots).
  const fixtureScreens: Record<string, Screen> = {
    create: "create",
    workspace: "create",
    clips: "clips",
    editor: "editor",
    publish: "publish",
    templates: "templates",
    settings: "settings",
    setup: "setup",
  };
  if (FIXTURE && FIXTURE_SCREEN && fixtureScreens[FIXTURE_SCREEN]) {
    store.screen = fixtureScreens[FIXTURE_SCREEN];
  } else if (store.app && !store.app.setup.modelReady) {
    store.screen = "setup";
  } else if (!IN_TAURI && !FIXTURE) {
    store.screen = "setup";
  }
  emit();
}

void boot();
