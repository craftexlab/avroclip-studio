<#
.SYNOPSIS
  Download the external tools AvroClip Studio bundles as Tauri sidecars:
  yt-dlp, FFmpeg (+ffprobe), whisper.cpp, and the Hind Siliguri font.

.DESCRIPTION
  Tauri externalBin files must carry the Rust target-triple suffix, e.g.
    src-tauri/binaries/yt-dlp-x86_64-pc-windows-msvc.exe
    src-tauri/binaries/ffmpeg-x86_64-pc-windows-msvc.exe
    src-tauri/binaries/whisper-cli-x86_64-pc-windows-msvc.exe
  and tauri.conf.json must list them under bundle.externalBin as
  "binaries/yt-dlp", "binaries/ffmpeg", "binaries/whisper-cli"
  (Tauri strips the triple when packaging, so next to the installed app
  they are plain yt-dlp.exe / ffmpeg.exe / whisper-cli.exe).

  whisper.cpp also needs its DLLs (ggml*.dll, whisper.dll) beside the exe.
  This script copies them into src-tauri/binaries/; the bundle config must
  ship them next to the app exe, e.g. in tauri.conf.json:
    "resources": { "binaries/*.dll": "./" }
  (verify the exact mapping when packaging — see README "Honest limits").

  Versions: "latest" URLs are used so a fresh build gets current tools
  (important for yt-dlp, which breaks when sites change). If a future
  release renames its assets and this script breaks, pin a known-good
  version by editing the URLs below to a specific release tag.

  A whisper model (ggml-*.bin) is NOT downloaded here — models are large;
  the app downloads the chosen model on first use into the app data folder.

.EXAMPLE
  ./scripts/fetch-sidecars.ps1          # skip files that already exist
  ./scripts/fetch-sidecars.ps1 -Force   # re-download everything
#>
param(
    [switch]$Force
)

$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$ProgressPreference = 'SilentlyContinue'  # much faster Invoke-WebRequest

$RepoRoot   = Split-Path -Parent $PSScriptRoot
$BinDir     = Join-Path $RepoRoot 'src-tauri\binaries'
$FontDir    = Join-Path $RepoRoot 'src-tauri\fonts'
$Triple     = 'x86_64-pc-windows-msvc'
$TempDir    = Join-Path ([IO.Path]::GetTempPath()) ("avroclip-sidecars-" + [Guid]::NewGuid().ToString('N'))

New-Item -ItemType Directory -Force -Path $BinDir, $FontDir, $TempDir | Out-Null

function Get-FileSizeMB($Path) {
    if (Test-Path $Path) { return [Math]::Round((Get-Item $Path).Length / 1MB, 1) }
    return 0
}

function Save-Download($Url, $Destination) {
    Write-Host "Downloading $Url"
    Invoke-WebRequest -Uri $Url -OutFile $Destination -UseBasicParsing
    if (-not (Test-Path $Destination) -or (Get-Item $Destination).Length -eq 0) {
        throw "Download failed or empty: $Url"
    }
}

function Find-InTree($Root, $Name) {
    $hit = Get-ChildItem -Path $Root -Recurse -File -Filter $Name | Select-Object -First 1
    if (-not $hit) { throw "Could not find $Name inside the downloaded archive under $Root" }
    return $hit.FullName
}

try {
    # ---------------------------------------------------------------- yt-dlp
    $ytDlp = Join-Path $BinDir "yt-dlp-$Triple.exe"
    if ($Force -or -not (Test-Path $ytDlp)) {
        # Official yt-dlp release asset (stable "latest" URL).
        Save-Download 'https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe' $ytDlp
    } else { Write-Host "yt-dlp already present, skipping (use -Force to update)" }

    # ---------------------------------------------------------------- FFmpeg
    $ffmpeg  = Join-Path $BinDir "ffmpeg-$Triple.exe"
    $ffprobe = Join-Path $BinDir "ffprobe-$Triple.exe"
    if ($Force -or -not (Test-Path $ffmpeg)) {
        # BtbN static Windows build (GPL). Alternative: gyan.dev essentials
        # zip at https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip
        $zip = Join-Path $TempDir 'ffmpeg.zip'
        Save-Download 'https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip' $zip
        $extract = Join-Path $TempDir 'ffmpeg'
        Expand-Archive -Path $zip -DestinationPath $extract -Force
        Copy-Item (Find-InTree $extract 'ffmpeg.exe')  $ffmpeg  -Force
        Copy-Item (Find-InTree $extract 'ffprobe.exe') $ffprobe -Force
    } else { Write-Host "FFmpeg already present, skipping (use -Force to update)" }

    # ------------------------------------------------------------- whisper.cpp
    $whisper = Join-Path $BinDir "whisper-cli-$Triple.exe"
    if ($Force -or -not (Test-Path $whisper)) {
        # Official whisper.cpp Windows x64 binary zip. Newer releases ship
        # whisper-cli.exe, older ones main.exe — handle both. The repo moved
        # from ggerganov/whisper.cpp to ggml-org/whisper.cpp; old links
        # redirect, but use the current org.
        # NOTE: do NOT use releases/latest here — the newest release is a
        # version tag (v1.9.6, checked 2026-12-19) with no binary assets, so
        # latest/download/whisper-bin-x64.zip 404s. Binaries ship on the
        # bNNNN build releases; pin a known-good one (b5907, verified
        # 2026-12-19: contains Release/whisper-cli.exe + ggml/whisper DLLs).
        $zip = Join-Path $TempDir 'whisper.zip'
        Save-Download 'https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip' $zip
        $extract = Join-Path $TempDir 'whisper'
        Expand-Archive -Path $zip -DestinationPath $extract -Force
        $exe = Get-ChildItem -Path $extract -Recurse -File -Filter 'whisper-cli.exe' | Select-Object -First 1
        if (-not $exe) {
            $exe = Get-ChildItem -Path $extract -Recurse -File -Filter 'main.exe' | Select-Object -First 1
        }
        if (-not $exe) { throw 'whisper-cli.exe / main.exe not found in whisper-bin-x64.zip' }
        Copy-Item $exe.FullName $whisper -Force
        # Runtime DLLs must sit beside whisper-cli.exe in the installed app.
        Get-ChildItem -Path $exe.DirectoryName -File -Filter '*.dll' | ForEach-Object {
            Copy-Item $_.FullName (Join-Path $BinDir $_.Name) -Force
            Write-Host "  copied DLL $($_.Name)"
        }
    } else { Write-Host "whisper-cli already present, skipping (use -Force to update)" }

    # ------------------------------------------------------- Hind Siliguri font
    # SIL Open Font License 1.1. Used for Bangla subtitle/thumbnail text.
    # google/fonts ships Hind Siliguri as static weights (Regular/Bold/...),
    # not a variable font — HindSiliguri[wght].ttf 404s (checked 2026-12-19).
    # Fetch Regular as the app's HindSiliguri.ttf plus Bold alongside it.
    $font = Join-Path $FontDir 'HindSiliguri.ttf'
    if ($Force -or -not (Test-Path $font)) {
        try {
            Save-Download 'https://github.com/google/fonts/raw/main/ofl/hindsiliguri/HindSiliguri-Regular.ttf' $font
            Save-Download 'https://github.com/google/fonts/raw/main/ofl/hindsiliguri/HindSiliguri-Bold.ttf' (Join-Path $FontDir 'HindSiliguri-Bold.ttf')
            Save-Download 'https://github.com/google/fonts/raw/main/ofl/hindsiliguri/OFL.txt' (Join-Path $FontDir 'HindSiliguri-OFL.txt')
        } catch {
            Write-Warning "Could not download Hind Siliguri font: $_"
            Write-Warning "Download it manually from https://fonts.google.com/specimen/Hind+Siliguri and save as src-tauri/fonts/HindSiliguri.ttf"
            if (Test-Path $font) { Remove-Item $font -Force }
        }
    } else { Write-Host "Hind Siliguri font already present, skipping" }

    # ----------------------------------------------------------------- verify
    Write-Host ''
    Write-Host 'Sidecars in src-tauri/binaries:'
    $required = @($ytDlp, $ffmpeg, $whisper)
    foreach ($file in $required) {
        if (-not (Test-Path $file)) { throw "Missing required sidecar: $file" }
        Write-Host ("  {0}  ({1} MB)" -f (Split-Path $file -Leaf), (Get-FileSizeMB $file))
    }
    if (Test-Path $ffprobe) {
        Write-Host ("  {0}  ({1} MB)  [optional - add binaries/ffprobe to externalBin if used]" -f (Split-Path $ffprobe -Leaf), (Get-FileSizeMB $ffprobe))
    }
    Get-ChildItem -Path $BinDir -File -Filter '*.dll' | ForEach-Object {
        Write-Host ("  {0}  ({1} MB)  [whisper runtime DLL]" -f $_.Name, (Get-FileSizeMB $_.FullName))
    }
    if (Test-Path $font) {
        Write-Host ("  fonts/HindSiliguri.ttf  ({0} MB)" -f (Get-FileSizeMB $font))
    }
    Write-Host ''
    Write-Host 'Done.'
}
finally {
    if (Test-Path $TempDir) { Remove-Item $TempDir -Recurse -Force -ErrorAction SilentlyContinue }
}
