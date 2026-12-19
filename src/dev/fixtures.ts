// DEV ONLY sample data for screenshot verification (?fixture=1).
// Never imported by the shipped path unless the URL carries ?fixture=1,
// and never mixed into real state. See api.ts.
import type {
  AppState,
  CaptionAnimation,
  Clip,
  Project,
  Template,
  TemplateStyle,
  Word,
} from "../types";
import { POSITION_PRESETS } from "../types";

const SENTENCES: [number, string][] = [
  [724, "3 ta vul jeta sobai kore protidin beshirbhag manush ek-i vul kore"],
  [1711, "Keu ei kothata bole na kintu asol secret-ta ekhanei lukano"],
  [317, "Stop doing this right now because it is killing your growth"],
  [2462, "Shesh kothata mone rakho dhoirjo dhoro fol obosshoi asbe"],
  [2028, "Asol secret-ta ekhanei shuru hoy jekhane sobai theme jay"],
  [905, "Aj theke shuru koro chhoto chhoto step diye boro change ano"],
];

/** Dense word timings across a whole clip, cycling the sentence. */
function wordsFor(start: number, text: string): Word[] {
  const vocab = text.split(" ");
  const words: Word[] = [];
  for (let t = 0, i = 0; t < 41; t += 0.42, i++) {
    words.push({
      text: vocab[i % vocab.length],
      startSec: start + t,
      endSec: start + t + 0.38,
    });
  }
  return words;
}

function style(p: Partial<TemplateStyle>): TemplateStyle {
  return {
    font: "Montserrat",
    sizePx: 64,
    primaryColor: "#FFFFFF",
    highlightColor: "#F5C542",
    strokeColor: "#000000",
    strokePx: 6,
    background: false,
    backgroundColor: "#000000",
    animation: "pop",
    uppercase: true,
    positionPreset: "bottom",
    ...p,
  };
}

export const fixtureTemplates: Template[] = [
  { id: "hormozi-bold", name: "Hormozi Bold", category: "Viral", builtin: true, style: style({}) },
  { id: "beast-pop", name: "Beast Pop", category: "Viral", builtin: true, style: style({ sizePx: 78, highlightColor: "#FFFFFF", animation: "pop" }) },
  { id: "karaoke", name: "Karaoke", category: "Animated", builtin: true, style: style({ highlightColor: "#3BA776", animation: "karaoke", uppercase: false }) },
  { id: "bangla-clean", name: "Bangla Clean", category: "Bangla", builtin: true, style: style({ font: "Hind Siliguri", uppercase: false, animation: "none" }) },
  { id: "podcast-clean", name: "Podcast Clean", category: "Podcast", builtin: true, style: style({ font: "Inter", sizePx: 52, strokePx: 4, uppercase: false, animation: "none" }) },
  { id: "news-box", name: "News Box", category: "News", builtin: true, style: style({ background: true, backgroundColor: "#B3402E", sizePx: 48, animation: "none" }) },
  { id: "minimal", name: "Minimal", category: "Minimal", builtin: true, style: style({ font: "Inter", sizePx: 44, strokePx: 3, highlightColor: "#FFFFFF", uppercase: false, animation: "none" }) },
  { id: "story-bold", name: "Story Bold", category: "Viral", builtin: true, style: style({ positionPreset: "center" }) },
  { id: "typewriter", name: "Typewriter", category: "Animated", builtin: true, style: style({ font: "JetBrains Mono", animation: "typewriter" as CaptionAnimation, uppercase: false }) },
  { id: "islamic-clean", name: "Islamic Clean", category: "Bangla", builtin: true, style: style({ font: "Hind Siliguri", highlightColor: "#FFFFFF", uppercase: false, animation: "none" }) },
  { id: "gaming-pop", name: "Gaming Pop", category: "Viral", builtin: true, style: style({ highlightColor: "#3BA776" }) },
  { id: "quote", name: "Quote", category: "Minimal", builtin: true, style: style({ font: "Inter", uppercase: false, animation: "none", positionPreset: "center" }) },
  { id: "my-template-1", name: "Amar Style", category: "My templates", builtin: false, style: style({ highlightColor: "#F5C542" }) },
];

function clip(
  rank: number,
  start: number,
  title: string,
  score: number,
  status: string,
  selected: boolean,
): Clip {
  const end = start + 42;
  const tpl = fixtureTemplates[0];
  return {
    id: `clip-${rank}`,
    rank,
    startSec: start,
    endSec: end,
    score,
    breakdown: {
      hook: Math.min(99, score + 2),
      retention: score - 3,
      clarity: score,
      shareability: score - 5,
    },
    title,
    selected,
    status,
    exportPath: status === "exported" ? `C:\\Users\\User\\Videos\\AvroClip\\clip-${rank}.mp4` : null,
    edit: {
      trimStartSec: start,
      trimEndSec: end,
      cropX: 0,
      caption: {
        templateId: tpl.id,
        x: POSITION_PRESETS.bottom.x,
        y: POSITION_PRESETS.bottom.y,
        width: 880,
        scale: 1.18,
        font: tpl.style.font,
        sizePx: tpl.style.sizePx,
        strokePx: tpl.style.strokePx,
        highlightColor: tpl.style.highlightColor,
        background: tpl.style.background,
        animation: tpl.style.animation,
      },
      transcriptText: SENTENCES[rank - 1][1],
    },
  };
}

const fixtureProject: Project = {
  id: "proj-1",
  title: "Podcast Ep. 42",
  sourceUrl: "https://www.youtube.com/watch?v=fixture",
  sourcePath: null,
  durationSec: 2892,
  language: "bn",
  createdAt: new Date().toISOString(),
  status: "ready",
  clips: [
    clip(1, 724, "3 ta vul jeta sobai kore", 94, "exported", true),
    clip(2, 1711, "Keu ei kothata bole na", 91, "ready", true),
    clip(3, 317, "Stop doing this right now", 88, "ready", true),
    clip(4, 2462, "Shesh kothata mone rakho", 84, "ready", false),
    clip(5, 2028, "Asol secret-ta ekhanei", 81, "ready", false),
    clip(6, 905, "Aj theke shuru koro", 78, "ready", false),
  ],
  transcript: SENTENCES.flatMap(([s, t]) => wordsFor(s, t)),
};

export function fixtureState(setupIncomplete: boolean): AppState {
  return {
    projects: [
      fixtureProject,
      { ...fixtureProject, id: "proj-2", title: "Waz — Surah Al-Kahf", clips: [], transcript: [] },
      { ...fixtureProject, id: "proj-3", title: "Business Talk Ep. 7", clips: [], transcript: [] },
    ],
    settings: {
      outputDir: "C:\\Users\\User\\Videos\\AvroClip",
      model: "small",
      language: "auto",
      mode: "audio-first",
      clipCount: 10,
      clipLengthSec: 45,
    },
    setup: {
      ytdlpReady: true,
      ffmpegReady: true,
      whisperReady: true,
      modelReady: !setupIncomplete,
      modelName: setupIncomplete ? "" : "small",
      ytdlpVersion: "2026.12.01",
    },
    channel: { name: "Tomar Channel", handle: "@tomarchannel", connected: true },
    queue: [
      {
        id: "q1", projectId: "proj-1", clipId: "clip-3", title: "Stop doing this right now",
        scheduleAt: null, status: "live", percent: 100, videoId: "fixture1", error: null, privacy: "public",
      },
      {
        id: "q2", projectId: "proj-1", clipId: "clip-2", title: "Keu ei kothata bole na",
        scheduleAt: null, status: "uploading", percent: 72, videoId: null, error: null, privacy: "public",
      },
      {
        id: "q3", projectId: "proj-1", clipId: "clip-1", title: "3 ta vul jeta sobai kore",
        scheduleAt: new Date(Date.now() + 86400000).toISOString(), status: "scheduled",
        percent: 0, videoId: null, error: null, privacy: "public",
      },
      {
        id: "q4", projectId: "proj-1", clipId: "clip-5", title: "Asol secret-ta ekhanei",
        scheduleAt: null, status: "failed", percent: 0, videoId: null,
        error: "Network interrupted", privacy: "public",
      },
    ],
    quotaUsedToday: 3,
  };
}
