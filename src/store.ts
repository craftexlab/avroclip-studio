import { invoke, errText } from "./api";
import type {
  AppState,
  Clip,
  JobProgress,
  Project,
  Screen,
  Template,
} from "./types";

export interface Store {
  screen: Screen;
  app: AppState | null;
  templates: Template[];
  currentProjectId: string | null;
  currentClipId: string | null;
  /** Active background job (generate/export/download), from job-progress. */
  job: JobProgress | null;
  loadError: string | null;
  toast: string | null;
}

export const store: Store = {
  screen: "create",
  app: null,
  templates: [],
  currentProjectId: null,
  currentClipId: null,
  job: null,
  loadError: null,
  toast: null,
};

type Listener = () => void;
const listeners = new Set<Listener>();

export function subscribe(fn: Listener): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}

/** Notify shell (sidebar/toolbar/statusbar) + current screen to re-render. */
export function emit(): void {
  for (const fn of [...listeners]) fn();
}

export function navigate(screen: Screen): void {
  store.screen = screen;
  emit();
}

let toastTimer: ReturnType<typeof setTimeout> | undefined;
export function toast(msg: string): void {
  store.toast = msg;
  emit();
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    store.toast = null;
    emit();
  }, 4200);
}

export function currentProject(): Project | null {
  if (!store.app) return null;
  return (
    store.app.projects.find((p) => p.id === store.currentProjectId) ??
    store.app.projects[0] ??
    null
  );
}

export function currentClip(): Clip | null {
  const p = currentProject();
  if (!p) return null;
  return p.clips.find((c) => c.id === store.currentClipId) ?? p.clips[0] ?? null;
}

export async function refreshApp(keepSelection = true): Promise<void> {
  try {
    const app = await invoke<AppState>("get_app_state");
    store.app = app;
    store.loadError = null;
    if (!keepSelection || !app.projects.some((p) => p.id === store.currentProjectId)) {
      store.currentProjectId = app.projects[0]?.id ?? null;
    }
    const proj = currentProject();
    if (!proj?.clips.some((c) => c.id === store.currentClipId)) {
      store.currentClipId = proj?.clips[0]?.id ?? null;
    }
  } catch (e) {
    store.loadError = errText(e);
  }
  emit();
}

export async function refreshTemplates(): Promise<void> {
  try {
    store.templates = await invoke<Template[]>("list_templates");
  } catch {
    store.templates = [];
  }
}

export async function refreshAll(): Promise<void> {
  await Promise.all([refreshTemplates(), refreshApp()]);
}
