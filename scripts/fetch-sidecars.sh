#!/usr/bin/env bash
# Fetch sidecar binaries for local development on Linux/macOS.
# The shipped product targets Windows — use scripts/fetch-sidecars.ps1
# (or the GitHub Actions workflow) for the real installer. This script
# only makes `npm run tauri dev` work on a Unix dev machine:
#   - yt-dlp: downloaded from the official GitHub releases
#   - ffmpeg/ffprobe: copied from your PATH (install via your package
#     manager first, e.g. `sudo apt install ffmpeg` / `brew install ffmpeg`)
#   - whisper-cli: NOT fetched (no official static Unix binary); build
#     whisper.cpp from source and copy the binary, or develop the
#     transcription parts on Windows/CI.
#   - Hind Siliguri font: downloaded from google/fonts (SIL OFL 1.1)
set -euo pipefail

cd "$(dirname "$0")/.."
BIN_DIR="src-tauri/binaries"
FONT_DIR="src-tauri/fonts"
mkdir -p "$BIN_DIR" "$FONT_DIR"

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)   TRIPLE="x86_64-unknown-linux-gnu";  YTDLP_ASSET="yt-dlp_linux" ;;
  Linux-aarch64)  TRIPLE="aarch64-unknown-linux-gnu"; YTDLP_ASSET="yt-dlp_linux_aarch64" ;;
  Darwin-arm64)   TRIPLE="aarch64-apple-darwin";      YTDLP_ASSET="yt-dlp_macos" ;;
  Darwin-x86_64)  TRIPLE="x86_64-apple-darwin";       YTDLP_ASSET="yt-dlp_macos" ;;
  *) echo "Unsupported platform: $(uname -s)-$(uname -m)" >&2; exit 1 ;;
esac

# yt-dlp ---------------------------------------------------------------------
if [ ! -f "$BIN_DIR/yt-dlp-$TRIPLE" ]; then
  echo "Downloading yt-dlp ($YTDLP_ASSET)..."
  curl -fL "https://github.com/yt-dlp/yt-dlp/releases/latest/download/$YTDLP_ASSET" \
    -o "$BIN_DIR/yt-dlp-$TRIPLE"
  chmod +x "$BIN_DIR/yt-dlp-$TRIPLE"
else
  echo "yt-dlp already present, skipping"
fi

# ffmpeg / ffprobe from PATH ---------------------------------------------------
for tool in ffmpeg ffprobe; do
  if [ ! -f "$BIN_DIR/$tool-$TRIPLE" ]; then
    if command -v "$tool" >/dev/null 2>&1; then
      cp "$(command -v "$tool")" "$BIN_DIR/$tool-$TRIPLE"
      echo "Copied $tool from PATH"
    else
      echo "WARNING: $tool not found on PATH - install it, then re-run." >&2
    fi
  fi
done

# whisper-cli ------------------------------------------------------------------
if [ ! -f "$BIN_DIR/whisper-cli-$TRIPLE" ]; then
  echo "NOTE: whisper-cli not fetched on Unix. Build https://github.com/ggml-org/whisper.cpp"
  echo "      and copy the binary to $BIN_DIR/whisper-cli-$TRIPLE if you need local transcription."
fi

# Hind Siliguri font -------------------------------------------------------------
if [ ! -f "$FONT_DIR/HindSiliguri.ttf" ]; then
  echo "Downloading Hind Siliguri font..."
  # google/fonts ships static weights, not a variable font (checked 2026-12-19).
  curl -fL "https://github.com/google/fonts/raw/main/ofl/hindsiliguri/HindSiliguri-Regular.ttf" \
    -o "$FONT_DIR/HindSiliguri.ttf" || echo "WARNING: font download failed" >&2
  curl -fsL "https://github.com/google/fonts/raw/main/ofl/hindsiliguri/HindSiliguri-Bold.ttf" \
    -o "$FONT_DIR/HindSiliguri-Bold.ttf" || true
  curl -fsL "https://github.com/google/fonts/raw/main/ofl/hindsiliguri/OFL.txt" \
    -o "$FONT_DIR/HindSiliguri-OFL.txt" || true
fi

echo
echo "Sidecars in $BIN_DIR:"
ls -lh "$BIN_DIR" || true
