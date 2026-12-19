// IPC contract shared with the Rust core (src-tauri). Field names match the
// serde camelCase output exactly; do not rename without changing Rust too.

export type Language = "auto" | "bn" | "en";
export type Mode = "audio-first" | "full";
export type ModelName = "tiny" | "base" | "small" | "medium";
export type CaptionAnimation = "none" | "pop" | "karaoke" | "typewriter";

export interface CreateOptions {
  clipCount: number;
  clipLengthSec: number | null; // null = auto
  language: Language;
  mode: Mode;
}

export interface Word {
  text: string;
  startSec: number;
  endSec: number;
}

export interface CaptionStyle {
  templateId: string;
  /** Centre X in 1080x1920 output space. */
  x: number;
  /** Centre Y in 1080x1920 output space. */
  y: number;
  /** Box width in 1080x1920 output space. */
  width: number;
  scale: number;
  font: string;
  sizePx: number;
  strokePx: number;
  highlightColor: string;
  background: boolean;
  animation: CaptionAnimation;
}

export interface ClipEdit {
  trimStartSec: number;
  trimEndSec: number;
  /** Manual crop offset, -1 (left) .. 1 (right). */
  cropX: number;
  caption: CaptionStyle;
  transcriptText: string;
}

export interface ScoreBreakdown {
  hook: number;
  retention: number;
  clarity: number;
  shareability: number;
}

export interface Clip {
  id: string;
  rank: number;
  startSec: number;
  endSec: number;
  score: number;
  breakdown: ScoreBreakdown;
  title: string;
  selected: boolean;
  status: string;
  exportPath: string | null;
  edit: ClipEdit;
}

export interface Project {
  id: string;
  title: string;
  sourceUrl: string | null;
  sourcePath: string | null;
  durationSec: number;
  language: string;
  createdAt: string;
  status: string;
  clips: Clip[];
  transcript: Word[];
}

export interface TemplateStyle {
  font: string;
  sizePx: number;
  primaryColor: string;
  highlightColor: string;
  strokeColor: string;
  strokePx: number;
  background: boolean;
  backgroundColor: string;
  animation: CaptionAnimation;
  uppercase: boolean;
  positionPreset: "top" | "center" | "bottom";
}

export interface Template {
  id: string;
  name: string;
  category: string;
  builtin: boolean;
  style: TemplateStyle;
}

export interface Settings {
  outputDir: string;
  model: ModelName;
  language: Language;
  mode: Mode;
  clipCount: number;
  clipLengthSec: number | null;
}

export interface SetupState {
  ytdlpReady: boolean;
  ffmpegReady: boolean;
  whisperReady: boolean;
  modelReady: boolean;
  modelName: string;
  ytdlpVersion: string;
}

export interface Channel {
  name: string;
  handle: string;
  connected: boolean;
}

export interface QueueItem {
  id: string;
  projectId: string;
  clipId: string;
  title: string;
  scheduleAt: string | null;
  status: string;
  percent: number;
  videoId: string | null;
  error: string | null;
  privacy: string;
}

export interface AppState {
  projects: Project[];
  settings: Settings;
  setup: SetupState;
  channel: Channel | null;
  queue: QueueItem[];
  quotaUsedToday: number;
}

export interface PublishItemInput {
  projectId: string;
  clipId: string;
  title: string;
  description: string;
  tags: string[];
  privacy: string;
  playlistId: string | null;
  categoryId: string;
  madeForKids: boolean;
  scheduleAt: string | null;
  thumbnailPath: string | null;
}

export interface PreparedPublish {
  title: string;
  description: string;
  tags: string[];
  hashtags: string[];
  thumbnails: string[];
}

export interface Playlist {
  id: string;
  title: string;
}

export interface JobProgress {
  jobId: string;
  stage: string;
  percent: number;
  message: string;
  projectId: string | null;
}

export interface UploadProgress {
  queueId: string;
  percent: number;
  status: string;
  message: string;
}

export type Screen = "create" | "clips" | "editor" | "publish" | "templates" | "settings" | "setup";

export const TEMPLATE_CATEGORIES = [
  "All",
  "Viral",
  "Podcast",
  "Bangla",
  "News",
  "Minimal",
  "Animated",
  "My templates",
] as const;

/** Caption position presets in 1080x1920 space. */
export const POSITION_PRESETS: Record<"top" | "center" | "bottom", { x: number; y: number }> = {
  top: { x: 540, y: 360 },
  center: { x: 540, y: 960 },
  bottom: { x: 540, y: 1420 },
};
