# AvroClip Studio

A local Windows desktop app that turns long videos into vertical Shorts and
publishes them to YouTube. Everything runs on your own PC — no server, no
account with us, no API keys to buy. Paste a video link (or open a local
file), let it find the best moments, style the subtitles, export, and upload
or schedule straight to your channel.

> **Use your own or licensed videos only.** AvroClip Studio is a tool for
> creators clipping their own content (or content they have permission to
> reuse). Downloading and re-uploading other people's videos can violate
> YouTube's policies and copyright law, and can get a channel struck.

## Features

- **Import** — paste a YouTube (or other yt-dlp-supported) link, or open a
  local video file. Downloads are handled by the bundled `yt-dlp`.
- **Transcription** — local speech-to-text with whisper.cpp. Works offline
  after the one-time model download; Bangla and English supported.
- **Clip finding** — ranked candidate Shorts from the transcript, with
  start/end you can adjust by dragging.
- **Subtitle editor** — many templates (categories + your own custom
  template), word-by-word highlighting, drag the caption box anywhere with
  snap guides and X/Y fields, Hind Siliguri font for clean Bangla text.
- **Timeline** — 3-track editor (video / captions / audio) for trimming and
  arranging the clip before export.
- **Export** — vertical 9:16 MP4 rendered locally with FFmpeg.
- **Publish** — official YouTube Data API v3 upload:
  - Connect your channel with Google sign-in (OAuth, in your browser).
  - Title/description/tags/hashtag suggestions from the clip's real
    transcript — you edit everything before anything uploads.
  - 3 thumbnail options generated from real frames of your exported clip.
  - Privacy (public / unlisted / private), playlist, category,
    made-for-kids flag.
  - **Schedule**: the video uploads immediately as private with a publish
    time, so YouTube makes it public at that time even if your PC is off.
  - Upload queue with progress, retry, and cancel. Uploads are resumable —
    a dropped connection continues where it left off.

## Architecture

| Layer | Technology |
|---|---|
| Desktop shell | Tauri v2 (Rust core + web frontend in a native window) |
| Frontend | TypeScript + Vite (plain, no heavy framework) |
| Core | Rust (`src-tauri/src/`): project store, download/transcribe/export pipeline, YouTube publish (`publish.rs`) |
| Sidecars | `yt-dlp`, `ffmpeg`/`ffprobe`, `whisper-cli` bundled next to the app via Tauri `externalBin` |
| YouTube | Official Data API v3, OAuth 2.0 + PKCE with loopback redirect; refresh token in Windows Credential Manager |
| Data | Local JSON in the per-user app-data folder (`%APPDATA%\com.avroclip.studio`): projects, upload queue, quota counter, thumbnails |

There is no backend server. The only network calls are: the video download
you asked for, the one-time whisper model download, and YouTube's own API
when you connect/publish.

## For users: install and first run

1. Download the installer (`AvroClip Studio_..._x64-setup.exe`) from the
   GitHub Actions artifact (steps below) and run it.
   The installer is currently **unsigned**, so Windows SmartScreen may show
   "Windows protected your PC" — click **More info → Run anyway** if you
   built/downloaded it from your own repository.
2. Open AvroClip Studio. On first use it downloads a whisper speech model
   (one time; size depends on the model you pick).
3. To publish, do the one-time YouTube setup — the app walks you through
   it, and the full guide is in [docs/YOUTUBE-SETUP.md](docs/YOUTUBE-SETUP.md).
   Short version: create a free Google Cloud project, enable the YouTube
   Data API v3, create a **Desktop app** OAuth client, download
   `client_secret.json`, import it in the app's Publish screen, and click
   **Connect YouTube**.

### YouTube quota, in plain words

Your Google Cloud project gets a default quota of **100 uploads per day** —
far more than a normal Shorts workflow needs. The app shows how many
uploads you have used today. Since late 2026, uploads from a project that
has not gone through Google's verification can still be **public** (older
guides saying "unverified = locked private" are out of date), though Google
may show an "unverified app" warning during sign-in for your own project —
that is expected; continue with your own account. Google can change quotas
and policies; the Google Cloud Console is the source of truth.

## For developers

### Prerequisites

- [Node.js](https://nodejs.org/) 20+
- [Rust](https://rustup.rs/) stable (MSVC toolchain on Windows) plus the
  [Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/)
  (WebView2 is preinstalled on Windows 10/11)
- PowerShell (built into Windows) for the sidecar script

### Run in development

```powershell
npm install
./scripts/fetch-sidecars.ps1   # downloads yt-dlp, FFmpeg, whisper.cpp, font
npm run tauri dev
```

> `@tauri-apps/cli` is already in devDependencies with a `"tauri"` script,
> so `npm run tauri dev` works after `npm install`.

On Linux/macOS, `scripts/fetch-sidecars.sh` sets up what it can for dev
(yt-dlp + FFmpeg from PATH + font); whisper-cli has no official static
Unix binary, so build whisper.cpp from source if you need local
transcription there. The shipped product targets Windows.

### Build the Windows installer

**Option A — GitHub Actions (no local Rust setup, recommended):**

1. Push this repository to GitHub.
2. On github.com, open the repo → **Actions** tab.
3. Click **Build Windows Installer** → **Run workflow** → **Run workflow**
   (it also runs automatically on every push to `main`).
4. Wait for the run to finish with a green check, open the run, and
   download the **avroclip-studio-windows-installer** artifact.
5. Unzip it — inside is the NSIS installer `.exe`. Run it on the PC.

**Option B — build locally on Windows:**

```powershell
npm install
./scripts/fetch-sidecars.ps1
npm run tauri build -- --bundles nsis
# Installer appears in src-tauri/target/release/bundle/nsis/
```

Sidecars must exist before building: `src-tauri/binaries/` needs
`yt-dlp-x86_64-pc-windows-msvc.exe`, `ffmpeg-x86_64-pc-windows-msvc.exe`,
and `whisper-cli-x86_64-pc-windows-msvc.exe` (the fetch script creates
them; they are not committed to git). whisper.cpp's runtime DLLs
(`ggml*.dll`, `whisper.dll`) must ship next to the installed exe — the
fetch script copies them into `src-tauri/binaries/`, and the bundle config
maps them beside the app (see `bundle.resources` in
`src-tauri/tauri.conf.json`).

## Honest limits

- **Face-tracking / auto-reframe is planned, not in v1.** v1 crops to 9:16
  with manual positioning; it does not follow a speaker's face yet.
- **yt-dlp needs updates.** Sites change; when downloads start failing,
  re-run `scripts/fetch-sidecars.ps1 -Force` (or rebuild) to get the newest
  yt-dlp. This is normal for every tool of this kind.
- **Transcription quality depends on the model.** The small model is fast
  on any PC; larger models are more accurate (especially Bangla) but slower
  and need more RAM. Audio quality matters more than anything.
- **YouTube quota and policy are Google's.** 100 uploads/day default,
  possible "unverified app" sign-in warning for your own project, and
  YouTube's community/copyright rules apply to everything you publish.
- **Unsigned installer.** SmartScreen warnings until/unless a code-signing
  certificate is added.
- **Windows-first.** Development can happen on Linux/macOS, but the
  installer and testing target Windows 10/11 x64.
- **Your videos, your responsibility.** Only clip and publish content you
  own or have a licence/permission for.

## Project layout

```
src/                  Frontend (TypeScript)
src-tauri/
  src/                Rust core (commands, pipeline, publish.rs)
  binaries/           Sidecars with target-triple suffix (fetched, not in git)
  fonts/              Hind Siliguri (SIL OFL) for subtitle/thumbnail text
  tauri.conf.json     App + bundle config (externalBin, NSIS)
scripts/              fetch-sidecars.ps1 / .sh
docs/YOUTUBE-SETUP.md Step-by-step Google Cloud + OAuth setup
.github/workflows/    Build Windows Installer (GitHub Actions)
```
