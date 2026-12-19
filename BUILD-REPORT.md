# AvroClip Studio v1.0.0 — Build Report

Date: 2026-12-19. Design approved by user; Rust build authorized same day.
No GitHub push was made or authorized.

## What was built

Tauri v2 desktop app (Rust core + Vite/vanilla TypeScript frontend, custom
graphite design system matching the approved previews). ~9,400 lines of
TypeScript + Rust.

- **Workspace** — YouTube link or local file; clip count 5/10/15/20/custom,
  length 30/45/60/Auto, language Auto/Bangla/English, audio-first vs
  full-download mode. yt-dlp sidecar: audio-first downloads audio only for
  transcript/ranking, then only selected segments in HD at export
  (`--download-sections`); full mode downloads the whole video (≤1080p).
  Progress events + cancel; private/age-restricted errors suggest local file.
- **Local Whisper** — whisper.cpp `whisper-cli` sidecar, first-run model
  download in-app with progress (ggml-small default for 8 GB RAM; tiny/base/
  medium/large options in Settings), word-level timestamps (DTW with
  no-DTW retry), transcript stored per project.
- **Ranking (Rust)** — sentence-aware candidate windows, greedy non-overlap,
  score 0–100 with hook/retention/clarity/shareability breakdown; EN +
  romanised Bangla + Bangla-script hook/share word lists. Retention/clarity
  are pace/pause/punctuation proxies (documented in code, not audio energy).
- **Editor** — 9:16 stage (real video via asset protocol when a source file
  exists), subtitle box mouse-drag with 6 handles, snap-to-centre guides,
  safe-area guide, X/Y/width/scale numeric fields, Top/Center/Bottom
  presets, font/size/stroke/highlight/background/animation controls,
  transcript panel (click-to-seek, word highlight, editable text keeping
  timing), 3-track timeline (video strip + trim, draggable subtitle cue
  blocks, waveform), apply style/position to all clips. **Face-track is NOT
  implemented** — manual crop-X offset slider ships instead and face-track is
  labelled "Planned"/disabled in the UI.
- **24 subtitle templates** — 4 each in Viral/Podcast/Bangla/News/Minimal/
  Animated, distinct ASS styles with word-by-word karaoke highlight,
  library screen with search/categories, custom template save +
  import/export JSON, delete custom. Hind Siliguri (OFL) fetched by the
  sidecar script into `src-tauri/fonts/` and bundled as a resource; other
  fonts are named system fonts with libass fallback.
- **Export** — FFmpeg sidecar renders 1080×1920 MP4, 9:16 crop with manual
  cropX, ASS burn-in at the dragged position (`\pos`), progress + cancel,
  export selected/all, output folder picker.
- **Publish** — official YouTube Data API v3 OAuth2 + PKCE (loopback
  redirect), `client_secret.json` import in Settings with in-app guide,
  refresh token in OS keyring (documented file fallback if keyring fails),
  auto title/description/hashtags/tags from the real transcript (editable),
  3 thumbnail options from real ffmpeg frames + title text, privacy/
  playlist/category/made-for-kids, Upload Now + Schedule (private +
  `publishAt`, so the PC can be off after upload), batch schedule rule
  (per-day + times), persisted queue with progress/retry/cancel, resumable
  upload protocol (8 MiB chunks, 308 resume), quota meter (100 uploads/day
  default).
- **Settings** — model manager, one-click yt-dlp update, output folder,
  OAuth guide, storage cleanup, first-run setup screen.
- **Packaging** — Tauri NSIS bundle config (currentUser), sidecar
  declarations (yt-dlp/ffmpeg/whisper-cli), whisper DLL resources mapping,
  app icons, GitHub Actions workflow **"Build Windows Installer"**
  (manual `workflow_dispatch` + push to main) using tauri-action on
  windows-latest; CI fetches sidecars via `scripts/fetch-sidecars.ps1` and
  uploads the NSIS installer as a workflow artifact.

Empty states stay empty in the shipped UI; sample data exists only in
`src/dev/fixtures.ts`, loaded solely with `?fixture=1` (dev screenshot mode,
badged "FIXTURE DATA — DEV ONLY").

## Tested here (real results)

- Frontend: `npm install` OK; `npx tsc --noEmit` clean; `npm run build`
  passes (JS 75.45 KB / 24.00 KB gzip, CSS 25.16 KB, fixtures split into a
  separate 4.89 KB chunk). Re-run by coordinator after integration fixes.
- Screenshots of the built frontend (headless Chromium, 1600×1000, fixture
  mode): Clips, Editor, Templates, Publish (+ Settings/Setup by frontend
  agent) — compared against approved previews; layout matches, no overlaps
  found. One caption text-stroke bug found and fixed via screenshots.
- Static Rust cross-check (scripted): 35 Tauri commands defined, 35/35
  registered in `generate_handler!`, 31 frontend `invoke()` names all exist
  in the contract, 0 `todo!`/`unimplemented!`, all model structs serde
  camelCase, `tauri.conf.json` + capabilities parse as valid JSON.
- Templates: scripted count = exactly 24 builtins, 4 per category
  (Viral/Podcast/Bangla/News/Minimal/Animated), unique ids.
- Rust unit tests written: 25 (ranking 7, ASS 6, engine 5, templates 4,
  settings 3) — **written and inspection-checked, NOT executed** (no cargo
  on this VM).
- Workflow YAML parses (name "Build Windows Installer", triggers
  workflow_dispatch + push); `bash -n` passes on fetch-sidecars.sh.
- No emoji icons in frontend; no CSS gradients (grep: only a comment).

## NOT tested (honest list)

- **Rust compile** — no cargo/rustc on this Linux VM and RAM was ~0.3–0.7 GiB
  available, so no rustup install/compile was attempted. The Windows CI
  workflow is the compile gate; first `cargo check` may surface small issues
  (highest-risk by inspection: dialog `FilePath::into_path()`, tokio
  Windows `creation_flags`, opener `open_url` signature, keyring 3 API).
- Windows install / NSIS installer run; sidecar fetch script execution
  (PowerShell/Windows).
- Sidecar + font + model download URLs live-checked 2026-12-19 after
  delivery: yt-dlp, BtbN FFmpeg and ggml-small model URLs OK (200), but
  two were broken and are now fixed in `scripts/fetch-sidecars.ps1/.sh` —
  whisper.cpp `releases/latest` is a version tag (v1.9.6) with no binary
  assets (404), so the script now pins build release **b5907**
  (`whisper-bin-x64.zip` downloaded and listed: contains
  `Release/whisper-cli.exe` + ggml/whisper DLLs); google/fonts has no
  `HindSiliguri[wght].ttf` variable font (404), so the script now fetches
  the static `HindSiliguri-Regular.ttf` (+ Bold). Fixed URLs re-checked
  200. The PowerShell script itself still has not run on Windows.
- Real yt-dlp download (audio-first, sections, full), real whisper-cli
  transcription, real FFmpeg export on Windows.
- Real YouTube OAuth connect, upload, schedule, thumbnail/playlist calls.
- GPU paths (none used; CPU whisper small is the default), real-phone
  playback of exports, drag interactions on a real Windows machine
  (headless screenshots only).
- Asset protocol scope is `**` (user videos can live on any drive) — broad
  by necessity; narrow later if desired.

## Next step: Windows installer (not run yet)

1. Create a GitHub repo and push this source (needs user's explicit
   permission — not authorized yet).
2. GitHub → **Actions** → **Build Windows Installer** → **Run workflow**.
3. When green, download the workflow artifact (NSIS `.exe` installer).
4. Install on the Windows PC (unsigned installer: SmartScreen →
   More info → Run anyway), first-run setup downloads the Whisper model,
   then paste a YouTube link. For publishing, follow
   `docs/YOUTUBE-SETUP.md` once to import `client_secret.json`.
