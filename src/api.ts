// IPC layer. In Tauri: real invoke/listen. In a plain browser: every call
// fails honestly (UI shows empty state + setup notice) — except ?fixture=1,
// which serves dev fixtures for screenshot verification only.
import { invoke as tauriInvoke, convertFileSrc } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { JobProgress, UploadProgress } from "./types";

const params = new URLSearchParams(location.search);
export const FIXTURE = params.get("fixture") === "1";
export const FIXTURE_SCREEN = params.get("screen");
export const IN_TAURI = "__TAURI_INTERNALS__" in window;

type FixtureBackend = (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
let fixtureBackend: FixtureBackend | null = null;

async function loadFixtureBackend(): Promise<FixtureBackend> {
  if (fixtureBackend) return fixtureBackend;
  const { fixtureState, fixtureTemplates } = await import("./dev/fixtures");
  const state = fixtureState(FIXTURE_SCREEN === "setup");
  let templates = structuredClone(fixtureTemplates);
  fixtureBackend = async (cmd, args = {}) => {
    const a = args as Record<string, any>;
    switch (cmd) {
      case "get_app_state":
        return structuredClone(state);
      case "list_projects":
        return structuredClone(state.projects);
      case "get_project":
        return structuredClone(state.projects.find((p) => p.id === a.id) ?? null);
      case "delete_project":
        state.projects = state.projects.filter((p) => p.id !== a.id);
        return null;
      case "list_templates":
        return structuredClone(templates);
      case "save_custom_template": {
        const t = a.template;
        templates = [...templates.filter((x) => x.id !== t.id), t];
        return structuredClone(t);
      }
      case "delete_custom_template":
        templates = templates.filter((t) => t.id !== a.id);
        return null;
      case "export_templates_json":
        return JSON.stringify(templates.filter((t) => !t.builtin), null, 2);
      case "import_templates_json": {
        const parsed = JSON.parse(a.json as string);
        const list = Array.isArray(parsed) ? parsed : [];
        templates = [...templates, ...list];
        return list.length;
      }
      case "get_settings":
        return structuredClone(state.settings);
      case "update_settings":
        state.settings = a.settings;
        return structuredClone(state.settings);
      case "get_channel":
        return structuredClone(state.channel);
      case "list_playlists":
        return [
          { id: "pl-1", title: "Daily Shorts" },
          { id: "pl-2", title: "Podcast Clips" },
        ];
      case "list_queue":
        return structuredClone(state.queue);
      case "prepare_publish":
        return {
          title: "3 ta vul jeta sobai kore — 2 number-ta sobcheye boro",
          description: "Ei 3 ta vul bondho korlei result change hobe.\n#shorts #bangla #tips",
          tags: ["bangla tips", "common mistakes", "shorts"],
          hashtags: ["#shorts", "#bangla", "#tips"],
          thumbnails: [],
        };
      case "generate_thumbnails":
        return [];
      case "pick_video_file":
      case "pick_output_folder":
        return null;
      default:
        // Mutations that only need to not throw in fixture mode.
        return null;
    }
  };
  return fixtureBackend;
}

export async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (FIXTURE) {
    const backend = await loadFixtureBackend();
    return (await backend(cmd, args)) as T;
  }
  if (!IN_TAURI) {
    throw new Error("AvroClip Studio engine is not available in a plain browser.");
  }
  return tauriInvoke<T>(cmd, args);
}

export async function onJobProgress(fn: (p: JobProgress) => void): Promise<() => void> {
  if (FIXTURE || !IN_TAURI) return () => {};
  return listen<JobProgress>("job-progress", (e) => fn(e.payload));
}

export async function onUploadProgress(fn: (p: UploadProgress) => void): Promise<() => void> {
  if (FIXTURE || !IN_TAURI) return () => {};
  return listen<UploadProgress>("upload-progress", (e) => fn(e.payload));
}

/** Local file path -> webview URL for <video>/<img>. Empty outside Tauri. */
export function fileUrl(path: string | null | undefined): string {
  if (!path || !IN_TAURI || FIXTURE) return "";
  try {
    return convertFileSrc(path);
  } catch {
    return "";
  }
}

export function errText(e: unknown): string {
  if (e instanceof Error) return e.message;
  if (typeof e === "string") return e;
  return "Something went wrong. Check the engine status in Settings.";
}
