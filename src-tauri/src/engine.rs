//! Sidecar orchestration (yt-dlp / whisper-cli / FFmpeg) and the core
//! Tauri commands. Publish commands live in publish.rs.
//!
//! Job model: `create_project_from_url` / `create_project_from_file`
//! return the new project immediately with status "processing" and run
//! the pipeline in a background Tokio task. Progress is emitted on
//! "job-progress" (jobId == projectId for creation); the frontend polls
//! `get_project` until status is "ready" or "error". Export, model
//! download and yt-dlp update run inside their command (also emitting
//! "job-progress") so their result can be returned directly.
//! `cancel_job { jobId }` sets a flag the runners poll; child processes
//! are killed, partial downloads removed where practical.
//!
//! Sidecars are Tauri `externalBin` binaries (yt-dlp, ffmpeg,
//! whisper-cli). Resolution order: a user-updated copy in
//! `<app-data>/bin/`, next to the app executable / resources (bundled),
//! then PATH (developer machines). If a tool is missing the error says
//! so plainly - nothing is simulated.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

use crate::ass;
use crate::models::{
    AppStateView, CaptionStyle, Clip, ClipEdit, JobProgress, Options, Project, Settings,
    SetupStatus, Template, UploadProgress, Word,
};
use crate::ranking;
use crate::settings;
use crate::store::Store;
use crate::templates;
use crate::AppState;

// ---- shared helpers (also used by publish.rs) ---------------------------

pub(crate) fn emit_job_progress(
    app: &AppHandle,
    job_id: &str,
    stage: &str,
    percent: u32,
    message: &str,
    project_id: Option<&str>,
) {
    let _ = app.emit(
        "job-progress",
        JobProgress {
            job_id: job_id.to_string(),
            stage: stage.to_string(),
            percent: percent.min(100),
            message: message.to_string(),
            project_id: project_id.map(|id| id.to_string()),
        },
    );
}

pub(crate) fn emit_upload_progress(
    app: &AppHandle,
    queue_id: &str,
    percent: u32,
    status: &str,
    message: &str,
) {
    let _ = app.emit(
        "upload-progress",
        UploadProgress {
            queue_id: queue_id.to_string(),
            percent: percent.min(100),
            status: status.to_string(),
            message: message.to_string(),
        },
    );
}

fn exe_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

fn sidecar_candidates(app: &AppHandle, data_dir: &Path, name: &str) -> Vec<PathBuf> {
    let file = exe_name(name);
    let mut candidates = vec![data_dir.join("bin").join(&file)];
    if let Ok(resource_dir) = app.path().resource_dir() {
        candidates.push(resource_dir.join(&file));
        candidates.push(resource_dir.join("binaries").join(&file));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(&file));
            candidates.push(dir.join("binaries").join(&file));
        }
    }
    candidates
}

/// Resolve a bundled tool: updated copy in app-data first, then the
/// bundled sidecar location, then bare name (PATH lookup by the OS).
pub(crate) fn sidecar_path(app: &AppHandle, state: &AppState, name: &str) -> PathBuf {
    sidecar_path_in(app, &state.data_dir, name)
}

fn sidecar_path_in(app: &AppHandle, data_dir: &Path, name: &str) -> PathBuf {
    for candidate in sidecar_candidates(app, data_dir, name) {
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from(exe_name(name))
}

fn tool_ready(app: &AppHandle, data_dir: &Path, name: &str) -> bool {
    sidecar_candidates(app, data_dir, name)
        .iter()
        .any(|candidate| candidate.is_file())
        || find_in_path(name).is_some()
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let file = exe_name(name);
    let path_var = std::env::var_os("PATH")?;
    std::env::split_paths(&path_var)
        .map(|dir| dir.join(&file))
        .find(|candidate| candidate.is_file())
}

pub(crate) fn project_cache_dir(state: &AppState, project_id: &str) -> PathBuf {
    state.cache_dir.join(project_id)
}

fn model_path(data_dir: &Path, model: &str) -> PathBuf {
    data_dir.join("models").join(format!("ggml-{model}.bin"))
}

fn model_ready(data_dir: &Path, model: &str) -> bool {
    // A partial download is renamed into place only when complete, but a
    // size floor also guards against a truncated manual copy.
    std::fs::metadata(model_path(data_dir, model))
        .map(|meta| meta.len() > 10_000_000)
        .unwrap_or(false)
}

pub(crate) fn sanitize_filename(title: &str) -> String {
    let mut cleaned = String::new();
    let mut last_dash = false;
    for ch in title.chars() {
        if ch.is_alphanumeric() || ch == '_' {
            cleaned.push(ch);
            last_dash = false;
        } else if !last_dash && !cleaned.is_empty() {
            cleaned.push('-');
            last_dash = true;
        }
        if cleaned.chars().count() >= 60 {
            break;
        }
    }
    let trimmed = cleaned.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "clip".to_string()
    } else {
        trimmed
    }
}

fn now_rfc3339() -> String {
    chrono::Local::now().to_rfc3339()
}

// ---- child process runner ------------------------------------------------

struct ProcOutput {
    success: bool,
    stdout: String,
    stderr: String,
}

/// Run a child process, streaming stdout/stderr lines to `on_line`
/// (used for progress parsing), honouring cancellation and an optional
/// timeout by killing the child. Never leaves a zombie behind.
async fn run_streaming<F>(
    program: &Path,
    args: &[String],
    cancel: &AtomicBool,
    timeout: Option<Duration>,
    mut on_line: F,
) -> Result<ProcOutput, String>
where
    F: FnMut(&str),
{
    let mut command = tokio::process::Command::new(program);
    command
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW

    let mut child = command.spawn().map_err(|e| {
        format!(
            "Could not start {}: {e}. The tool may be missing from the app bundle.",
            program.display()
        )
    })?;

    let (tx, mut rx) = mpsc::unbounded_channel::<(bool, String)>();
    let mut readers = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        let tx = tx.clone();
        readers.push(tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = tx.send((false, line));
            }
        }));
    }
    if let Some(stderr) = child.stderr.take() {
        let tx = tx.clone();
        readers.push(tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = tx.send((true, line));
            }
        }));
    }
    drop(tx);

    let started = Instant::now();
    let mut stdout = String::new();
    let mut stderr = String::new();
    let status = loop {
        while let Ok((is_stderr, line)) = rx.try_recv() {
            on_line(&line);
            if is_stderr {
                stderr.push_str(&line);
                stderr.push('\n');
            } else {
                stdout.push_str(&line);
                stdout.push('\n');
            }
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if cancel.load(Ordering::SeqCst) {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    return Err("Cancelled.".to_string());
                }
                if let Some(limit) = timeout {
                    if started.elapsed() > limit {
                        let _ = child.kill().await;
                        let _ = child.wait().await;
                        return Err(format!(
                            "{} timed out after {}s.",
                            program.display(),
                            limit.as_secs()
                        ));
                    }
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(e) => return Err(format!("Failed waiting for {}: {e}", program.display())),
        }
    };

    // Drain whatever the readers flushed after exit.
    for reader in readers {
        let _ = tokio::time::timeout(Duration::from_secs(2), reader).await;
    }
    while let Ok((is_stderr, line)) = rx.try_recv() {
        if is_stderr {
            stderr.push_str(&line);
            stderr.push('\n');
        } else {
            stdout.push_str(&line);
            stdout.push('\n');
        }
    }

    Ok(ProcOutput {
        success: status.success(),
        stdout,
        stderr,
    })
}

async fn run_capture(
    program: &Path,
    args: &[String],
    cancel: &AtomicBool,
    timeout: Option<Duration>,
) -> Result<ProcOutput, String> {
    run_streaming(program, args, cancel, timeout, |_| {}).await
}

/// Extract "42.3%" style progress from a yt-dlp / whisper output line.
fn parse_percent(line: &str) -> Option<u32> {
    let idx = line.find('%')?;
    let before = &line[..idx];
    let number: String = before
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    number.parse::<f64>().ok().map(|v| v.round().clamp(0.0, 100.0) as u32)
}

fn tail(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    let count = trimmed.chars().count();
    if count <= max_chars {
        trimmed.to_string()
    } else {
        trimmed.chars().skip(count - max_chars).collect()
    }
}

/// Map common yt-dlp failures to a message a non-technical user can act on.
fn friendly_ytdlp_error(stderr: &str) -> String {
    let lower = stderr.to_lowercase();
    if lower.contains("private video") {
        "This video is private, so it cannot be downloaded. If it is your video, download the file yourself and use 'From file' instead.".to_string()
    } else if lower.contains("age") && (lower.contains("restrict") || lower.contains("confirm")) {
        "This video is age-restricted and needs a signed-in account. Download the file yourself and use 'From file' instead.".to_string()
    } else if lower.contains("video unavailable") || lower.contains("has been removed") {
        "This video is unavailable (removed or blocked in your region). Check the link, or use 'From file' with a local copy.".to_string()
    } else if lower.contains("sign in to confirm") || lower.contains("not a bot") {
        "YouTube is blocking the download right now (bot check). Try updating yt-dlp in Settings, wait a while, or use 'From file'.".to_string()
    } else if lower.contains("requested format is not available") {
        "No downloadable format was found for this video. Try 'Full video' mode, or use 'From file'.".to_string()
    } else if lower.contains("unable to download") || lower.contains("network") || lower.contains("timed out") {
        "Network problem while talking to YouTube. Check your connection and try again.".to_string()
    } else {
        format!("yt-dlp failed: {}", tail(stderr, 400))
    }
}

// ---- job context ----------------------------------------------------------

/// Everything a background job needs, owned so it can move into a task.
#[derive(Clone)]
struct JobCtx {
    app: AppHandle,
    store: Arc<Store>,
    data_dir: PathBuf,
    cache_dir: PathBuf,
    jobs: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    cancel: Arc<AtomicBool>,
    job_id: String,
}

impl JobCtx {
    fn from_state(app: &AppHandle, state: &AppState, job_id: String) -> Self {
        let cancel = state.register_job(&job_id);
        Self {
            app: app.clone(),
            store: state.store.clone(),
            data_dir: state.data_dir.clone(),
            cache_dir: state.cache_dir.clone(),
            jobs: state.jobs.clone(),
            cancel,
            job_id,
        }
    }

    fn emit(&self, stage: &str, percent: u32, message: &str, project_id: Option<&str>) {
        emit_job_progress(&self.app, &self.job_id, stage, percent, message, project_id);
    }

    fn sidecar(&self, name: &str) -> PathBuf {
        sidecar_path_in(&self.app, &self.data_dir, name)
    }

    fn tool_ready(&self, name: &str) -> bool {
        tool_ready(&self.app, &self.data_dir, name)
    }

    fn project_cache(&self, project_id: &str) -> PathBuf {
        self.cache_dir.join(project_id)
    }

    fn check_cancelled(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::SeqCst) {
            Err("Cancelled.".to_string())
        } else {
            Ok(())
        }
    }

    fn finish(&self) {
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.remove(&self.job_id);
        }
    }
}

async fn setup_status(app: &AppHandle, state: &AppState) -> SetupStatus {
    let settings = state.store.settings();
    let ytdlp_ready = tool_ready(app, &state.data_dir, "yt-dlp");
    let ytdlp_version = if ytdlp_ready {
        let cancel = AtomicBool::new(false);
        let program = sidecar_path(app, state, "yt-dlp");
        match run_capture(
            &program,
            &["--version".to_string()],
            &cancel,
            Some(Duration::from_secs(10)),
        )
        .await
        {
            Ok(output) if output.success => {
                output.stdout.lines().next().map(|line| line.trim().to_string())
            }
            _ => None,
        }
    } else {
        None
    };
    SetupStatus {
        ytdlp_ready,
        ffmpeg_ready: tool_ready(app, &state.data_dir, "ffmpeg"),
        whisper_ready: tool_ready(app, &state.data_dir, "whisper-cli"),
        model_ready: model_ready(&state.data_dir, &settings.model),
        model_name: settings.model,
        ytdlp_version,
    }
}

// ---- commands: app state / projects CRUD ---------------------------------

#[tauri::command]
pub async fn get_app_state(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<AppStateView, String> {
    Ok(AppStateView {
        projects: state.store.projects(),
        settings: state.store.settings(),
        setup: setup_status(&app, &state).await,
        channel: state.store.channel(),
        queue: state.store.queue(),
        quota_used_today: state.store.quota_used_today(),
    })
}

#[tauri::command]
pub async fn list_projects(state: State<'_, AppState>) -> Result<Vec<Project>, String> {
    Ok(state.store.projects())
}

#[tauri::command]
pub async fn get_project(state: State<'_, AppState>, id: String) -> Result<Project, String> {
    state
        .store
        .project(&id)
        .ok_or_else(|| format!("Project not found: {id}"))
}

#[tauri::command]
pub async fn delete_project(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    let deleted = state.store.delete_project(&id)?;
    if deleted {
        // Best-effort cache cleanup; the record is already gone.
        let _ = std::fs::remove_dir_all(project_cache_dir(&state, &id));
    }
    Ok(deleted)
}

#[tauri::command]
pub async fn update_clip_selection(
    state: State<'_, AppState>,
    project_id: String,
    clip_id: String,
    selected: bool,
) -> Result<Project, String> {
    let mut found = false;
    let project = state.store.update_project(&project_id, |project| {
        if let Some(clip) = project.clips.iter_mut().find(|c| c.id == clip_id) {
            clip.selected = selected;
            found = true;
        }
    })?;
    if found {
        Ok(project)
    } else {
        Err(format!("Clip not found: {clip_id}"))
    }
}

/// Select the top `count` clips by rank, deselect the rest.
#[tauri::command]
pub async fn select_top_clips(
    state: State<'_, AppState>,
    project_id: String,
    count: u32,
) -> Result<Project, String> {
    state.store.update_project(&project_id, |project| {
        for clip in &mut project.clips {
            clip.selected = clip.rank <= count;
        }
    })
}

#[tauri::command]
pub async fn update_clip_edit(
    state: State<'_, AppState>,
    project_id: String,
    clip_id: String,
    edit: ClipEdit,
) -> Result<Project, String> {
    let mut found = false;
    let mut problem: Option<String> = None;
    let project = state.store.update_project(&project_id, |project| {
        let duration = project.duration_sec;
        if let Some(clip) = project.clips.iter_mut().find(|c| c.id == clip_id) {
            found = true;
            let mut clean = edit.clone();
            clean.trim_start_sec = clean.trim_start_sec.clamp(0.0, duration.max(0.0));
            clean.trim_end_sec = clean.trim_end_sec.clamp(0.0, duration.max(0.0));
            if clean.trim_end_sec <= clean.trim_start_sec {
                problem = Some("Clip end must be after clip start.".to_string());
                return;
            }
            clean.crop_x = clean.crop_x.clamp(-1.0, 1.0);
            clean.caption.x = clean.caption.x.clamp(0.0, ass::PLAY_RES_X as f64);
            clean.caption.y = clean.caption.y.clamp(0.0, ass::PLAY_RES_Y as f64);
            clean.caption.width = clean.caption.width.clamp(200.0, ass::PLAY_RES_X as f64);
            clean.caption.scale = clean.caption.scale.clamp(0.3, 2.5);
            clip.start_sec = clean.trim_start_sec;
            clip.end_sec = clean.trim_end_sec;
            clip.edit = clean;
        }
    })?;
    if let Some(problem) = problem {
        return Err(problem);
    }
    if found {
        Ok(project)
    } else {
        Err(format!("Clip not found: {clip_id}"))
    }
}

/// Copy one clip's caption style (template, position, size, colours) to
/// every clip in the project. Trims/crop/text stay per-clip.
#[tauri::command]
pub async fn apply_style_to_all(
    state: State<'_, AppState>,
    project_id: String,
    clip_id: String,
) -> Result<Project, String> {
    let project = state
        .store
        .project(&project_id)
        .ok_or_else(|| format!("Project not found: {project_id}"))?;
    let caption = project
        .clips
        .iter()
        .find(|c| c.id == clip_id)
        .map(|c| c.edit.caption.clone())
        .ok_or_else(|| format!("Clip not found: {clip_id}"))?;
    state.store.update_project(&project_id, |project| {
        for clip in &mut project.clips {
            clip.edit.caption = caption.clone();
        }
    })
}

#[tauri::command]
pub async fn cancel_job(state: State<'_, AppState>, job_id: String) -> Result<bool, String> {
    Ok(state.cancel_job(&job_id))
}

// ---- commands: templates --------------------------------------------------

fn all_templates(state: &AppState) -> Vec<Template> {
    let mut templates = templates::builtin_templates();
    templates.extend(state.store.custom_templates());
    templates
}

#[tauri::command]
pub async fn list_templates(state: State<'_, AppState>) -> Result<Vec<Template>, String> {
    Ok(all_templates(&state))
}

#[tauri::command]
pub async fn save_custom_template(
    state: State<'_, AppState>,
    template: Template,
) -> Result<Template, String> {
    let clean = templates::validate_custom_template(&template)?;
    state.store.upsert_custom_template(clean)
}

#[tauri::command]
pub async fn delete_custom_template(
    state: State<'_, AppState>,
    id: String,
) -> Result<bool, String> {
    if templates::find_builtin(&id).is_some() {
        return Err("Builtin templates cannot be deleted.".to_string());
    }
    state.store.delete_custom_template(&id)
}

/// Import a JSON array of templates (as produced by
/// `export_templates_json`). Every entry is validated; ids colliding
/// with builtins are rejected. Returns the full template list.
#[tauri::command]
pub async fn import_templates_json(
    state: State<'_, AppState>,
    json: String,
) -> Result<Vec<Template>, String> {
    let parsed: Vec<Template> = serde_json::from_str(&json)
        .map_err(|e| format!("That file is not a valid templates JSON array: {e}"))?;
    if parsed.len() > 200 {
        return Err("Too many templates in one import (max 200).".to_string());
    }
    let mut cleaned = Vec::with_capacity(parsed.len());
    for template in &parsed {
        cleaned.push(templates::validate_custom_template(template)?);
    }
    for template in cleaned {
        state.store.upsert_custom_template(template)?;
    }
    Ok(all_templates(&state))
}

/// Export the user's custom templates as pretty JSON (builtins excluded).
#[tauri::command]
pub async fn export_templates_json(state: State<'_, AppState>) -> Result<String, String> {
    serde_json::to_string_pretty(&state.store.custom_templates())
        .map_err(|e| format!("Could not serialise templates: {e}"))
}

// ---- commands: settings ---------------------------------------------------

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Result<Settings, String> {
    Ok(state.store.settings())
}

#[tauri::command]
pub async fn update_settings(
    state: State<'_, AppState>,
    settings: Settings,
) -> Result<Settings, String> {
    let clean = settings::validate_settings(&settings)?;
    state.store.set_settings(clean)
}

// ---- commands: native pickers ---------------------------------------------
// Blocking dialog calls run on a blocking thread so the async runtime
// (and progress events) never stall behind the picker.

#[tauri::command]
pub async fn pick_video_file(app: AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose a video file")
            .add_filter(
                "Video",
                &["mp4", "mkv", "mov", "webm", "avi", "m4v", "ts", "flv", "wmv"],
            )
            .blocking_pick_file()
    })
    .await
    .map_err(|e| format!("File picker failed: {e}"))?;
    match picked {
        Some(path) => path
            .into_path()
            .map(|p| Some(p.to_string_lossy().into_owned()))
            .map_err(|e| format!("Picked path is not a local file: {e}")),
        None => Ok(None),
    }
}

#[tauri::command]
pub async fn pick_output_folder(app: AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose an output folder")
            .blocking_pick_folder()
    })
    .await
    .map_err(|e| format!("Folder picker failed: {e}"))?;
    match picked {
        Some(path) => path
            .into_path()
            .map(|p| Some(p.to_string_lossy().into_owned()))
            .map_err(|e| format!("Picked path is not a local folder: {e}")),
        None => Ok(None),
    }
}

// ---- commands: storage cleanup --------------------------------------------

fn dir_size(path: &Path) -> u64 {
    let mut total = 0_u64;
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let entry_path = entry.path();
            if entry_path.is_dir() {
                total += dir_size(&entry_path);
            } else if let Ok(meta) = entry.metadata() {
                total += meta.len();
            }
        }
    }
    total
}

/// Delete cached audio/segments/subtitles for all projects and return
/// the number of bytes freed. Projects, settings, models and exported
/// files are untouched. (Exporting an audio-first clip afterwards will
/// simply re-download its segment.)
#[tauri::command]
pub async fn cleanup_storage(state: State<'_, AppState>) -> Result<u64, String> {
    let freed = dir_size(&state.cache_dir);
    if state.cache_dir.exists() {
        std::fs::remove_dir_all(&state.cache_dir)
            .map_err(|e| format!("Could not clear the cache folder: {e}"))?;
    }
    std::fs::create_dir_all(&state.cache_dir)
        .map_err(|e| format!("Could not recreate the cache folder: {e}"))?;
    Ok(freed)
}

// ---- project creation pipeline --------------------------------------------

fn caption_from_template(template: &Template) -> CaptionStyle {
    CaptionStyle {
        template_id: template.id.clone(),
        x: 540.0,
        y: ass::preset_y(&template.style.position_preset),
        width: 920.0,
        scale: 1.0,
        font: template.style.font.clone(),
        size_px: template.style.size_px,
        stroke_px: template.style.stroke_px,
        highlight_color: template.style.highlight_color.clone(),
        background: template.style.background,
        animation: template.style.animation.clone(),
    }
}

fn new_project(
    title: String,
    source_url: Option<String>,
    source_path: Option<String>,
    language: &str,
) -> Project {
    Project {
        id: uuid::Uuid::new_v4().to_string(),
        title,
        source_url,
        source_path,
        duration_sec: 0.0,
        language: language.to_string(),
        created_at: now_rfc3339(),
        status: "processing".to_string(),
        clips: Vec::new(),
        transcript: Vec::new(),
    }
}

/// Create a project from a URL. Returns immediately with status
/// "processing"; listen to "job-progress" (jobId == project id) and poll
/// `get_project` for the finished clips.
#[tauri::command]
pub async fn create_project_from_url(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
    options: Options,
) -> Result<Project, String> {
    let options = settings::validate_options(&options)?;
    let url = url.trim().to_string();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Paste a full video link starting with https://".to_string());
    }
    let project = new_project(
        "Loading video info...".to_string(),
        Some(url.clone()),
        None,
        &options.language,
    );
    state.store.upsert_project(project.clone())?;
    let ctx = JobCtx::from_state(&app, &state, project.id.clone());
    let project_id = project.id.clone();
    tokio::spawn(async move {
        run_pipeline(&ctx, &project_id, PipelineSource::Url(url), &options).await;
        ctx.finish();
    });
    Ok(project)
}

/// Create a project from a local video file. Same async contract as
/// `create_project_from_url`.
#[tauri::command]
pub async fn create_project_from_file(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    options: Options,
) -> Result<Project, String> {
    let options = settings::validate_options(&options)?;
    let file_path = PathBuf::from(path.trim());
    if !file_path.is_file() {
        return Err(format!("File not found: {}", file_path.display()));
    }
    let title = file_path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Local video".to_string());
    let project = new_project(
        title,
        None,
        Some(file_path.to_string_lossy().into_owned()),
        &options.language,
    );
    state.store.upsert_project(project.clone())?;
    let ctx = JobCtx::from_state(&app, &state, project.id.clone());
    let project_id = project.id.clone();
    tokio::spawn(async move {
        run_pipeline(&ctx, &project_id, PipelineSource::File(file_path), &options).await;
        ctx.finish();
    });
    Ok(project)
}

enum PipelineSource {
    Url(String),
    File(PathBuf),
}

async fn run_pipeline(ctx: &JobCtx, project_id: &str, source: PipelineSource, options: &Options) {
    match pipeline_inner(ctx, project_id, source, options).await {
        Ok(()) => {
            ctx.emit("done", 100, "Clips are ready.", Some(project_id));
        }
        Err(message) => {
            let cancelled = message == "Cancelled.";
            let _ = ctx.store.update_project(project_id, |project| {
                project.status = "error".to_string();
            });
            if cancelled {
                ctx.emit("cancelled", 0, "Cancelled.", Some(project_id));
            } else {
                ctx.emit("error", 0, &message, Some(project_id));
            }
        }
    }
}

async fn pipeline_inner(
    ctx: &JobCtx,
    project_id: &str,
    source: PipelineSource,
    options: &Options,
) -> Result<(), String> {
    let cache = ctx.project_cache(project_id);
    std::fs::create_dir_all(&cache)
        .map_err(|e| format!("Could not create the project cache folder: {e}"))?;
    let audio_wav = cache.join("audio.wav");

    let duration_hint = match &source {
        PipelineSource::Url(url) => {
            prepare_url_audio(ctx, project_id, url, options, &cache, &audio_wav).await?
        }
        PipelineSource::File(path) => {
            prepare_file_audio(ctx, project_id, path, &audio_wav).await?
        }
    };

    ctx.check_cancelled()?;
    let words = transcribe(ctx, project_id, &cache, &audio_wav, &options.language).await?;
    if words.is_empty() {
        return Err(
            "No speech was found in this video, so no clips can be made from it.".to_string(),
        );
    }

    ctx.emit("rank", 92, "Picking the best moments...", Some(project_id));
    let ranked = ranking::rank_clips(&words, options.clip_count, options.clip_length_sec);
    if ranked.is_empty() {
        return Err("Could not find any usable clip in the transcript.".to_string());
    }

    let duration = duration_hint
        .filter(|d| *d > 0.0)
        .unwrap_or_else(|| words.last().map(|w| w.end_sec).unwrap_or(0.0));
    let default_template_id = if options.language == "bn" {
        "bangla-hind-bold"
    } else {
        "viral-pop-yellow"
    };
    let default_template = templates::find_builtin(default_template_id)
        .unwrap_or_else(|| templates::builtin_templates()[0].clone());

    let clips: Vec<Clip> = ranked
        .into_iter()
        .enumerate()
        .map(|(index, ranked)| Clip {
            id: uuid::Uuid::new_v4().to_string(),
            rank: index as u32 + 1,
            start_sec: ranked.start_sec,
            end_sec: ranked.end_sec,
            score: ranked.score,
            breakdown: ranked.breakdown,
            title: ranked.title,
            selected: true,
            status: "ready".to_string(),
            export_path: None,
            edit: ClipEdit {
                trim_start_sec: ranked.start_sec,
                trim_end_sec: ranked.end_sec,
                crop_x: 0.0,
                caption: caption_from_template(&default_template),
                transcript_text: ranked.transcript_text,
            },
        })
        .collect();

    ctx.store.update_project(project_id, |project| {
        project.duration_sec = duration;
        project.transcript = words;
        project.clips = clips;
        project.status = "ready".to_string();
    })?;
    Ok(())
}

/// yt-dlp metadata + audio (or full video) download, then 16 kHz mono WAV.
async fn prepare_url_audio(
    ctx: &JobCtx,
    project_id: &str,
    url: &str,
    options: &Options,
    cache: &Path,
    audio_wav: &Path,
) -> Result<Option<f64>, String> {
    if !ctx.tool_ready("yt-dlp") {
        return Err(
            "yt-dlp is missing from the app bundle, so links cannot be downloaded. Reinstall the app, or use 'From file'.".to_string(),
        );
    }
    let ytdlp = ctx.sidecar("yt-dlp");

    ctx.emit("metadata", 5, "Reading video info...", Some(project_id));
    let info = run_capture(
        &ytdlp,
        &[
            "--no-playlist".to_string(),
            "--no-warnings".to_string(),
            "--dump-json".to_string(),
            url.to_string(),
        ],
        &ctx.cancel,
        Some(Duration::from_secs(120)),
    )
    .await?;
    if !info.success {
        return Err(friendly_ytdlp_error(&info.stderr));
    }
    let meta: serde_json::Value = serde_json::from_str(info.stdout.trim())
        .map_err(|_| "Could not read this video's info. Check the link and try again.".to_string())?;
    let title = meta
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("Untitled video")
        .to_string();
    let duration = meta.get("duration").and_then(|v| v.as_f64());
    let _ = ctx.store.update_project(project_id, |project| {
        project.title = title;
        if let Some(duration) = duration {
            project.duration_sec = duration;
        }
    });

    if options.mode == "full" {
        let source_mp4 = cache.join("source.mp4");
        if !source_mp4.is_file() {
            ctx.emit("download", 10, "Downloading video (max 1080p)...", Some(project_id));
            let ctx_clone = ctx.clone();
            let project_owned = project_id.to_string();
            let output = run_streaming(
                &ytdlp,
                &[
                    "--no-playlist".to_string(),
                    "--newline".to_string(),
                    "-f".to_string(),
                    "bv*[height<=1080]+ba/b[height<=1080]/b".to_string(),
                    "--merge-output-format".to_string(),
                    "mp4".to_string(),
                    "-o".to_string(),
                    source_mp4.to_string_lossy().into_owned(),
                    url.to_string(),
                ],
                &ctx.cancel,
                None,
                move |line| {
                    if let Some(percent) = parse_percent(line) {
                        ctx_clone.emit(
                            "download",
                            10 + percent * 35 / 100,
                            "Downloading video (max 1080p)...",
                            Some(&project_owned),
                        );
                    }
                },
            )
            .await?;
            if !output.success || !source_mp4.is_file() {
                return Err(friendly_ytdlp_error(&output.stderr));
            }
        }
        extract_audio_wav(ctx, project_id, &source_mp4, audio_wav, duration).await?;
    } else {
        // Audio-first: tiny download now, video segments fetched at export.
        let audio_mp3 = cache.join("audio.mp3");
        if !audio_mp3.is_file() {
            ctx.emit("download", 10, "Downloading audio...", Some(project_id));
            let ctx_clone = ctx.clone();
            let project_owned = project_id.to_string();
            let output = run_streaming(
                &ytdlp,
                &[
                    "--no-playlist".to_string(),
                    "--newline".to_string(),
                    "-f".to_string(),
                    "bestaudio/best".to_string(),
                    "-x".to_string(),
                    "--audio-format".to_string(),
                    "mp3".to_string(),
                    "--audio-quality".to_string(),
                    "0".to_string(),
                    "-o".to_string(),
                    cache.join("audio.%(ext)s").to_string_lossy().into_owned(),
                    url.to_string(),
                ],
                &ctx.cancel,
                None,
                move |line| {
                    if let Some(percent) = parse_percent(line) {
                        ctx_clone.emit(
                            "download",
                            10 + percent * 35 / 100,
                            "Downloading audio...",
                            Some(&project_owned),
                        );
                    }
                },
            )
            .await?;
            if !output.success || !audio_mp3.is_file() {
                return Err(friendly_ytdlp_error(&output.stderr));
            }
        }
        extract_audio_wav(ctx, project_id, &audio_mp3, audio_wav, duration).await?;
    }
    Ok(duration)
}

async fn prepare_file_audio(
    ctx: &JobCtx,
    project_id: &str,
    path: &Path,
    audio_wav: &Path,
) -> Result<Option<f64>, String> {
    let duration = probe_duration(ctx, path).await;
    if let Some(duration) = duration {
        let _ = ctx.store.update_project(project_id, |project| {
            project.duration_sec = duration;
        });
    }
    extract_audio_wav(ctx, project_id, path, audio_wav, duration).await?;
    Ok(duration)
}

/// Duration via `ffmpeg -i` stderr (no ffprobe sidecar is bundled).
async fn probe_duration(ctx: &JobCtx, path: &Path) -> Option<f64> {
    if !ctx.tool_ready("ffmpeg") {
        return None;
    }
    let ffmpeg = ctx.sidecar("ffmpeg");
    let output = run_capture(
        &ffmpeg,
        &["-i".to_string(), path.to_string_lossy().into_owned()],
        &ctx.cancel,
        Some(Duration::from_secs(30)),
    )
    .await
    .ok()?;
    parse_ffmpeg_duration(&format!("{}\n{}", output.stdout, output.stderr))
}

fn parse_ffmpeg_duration(text: &str) -> Option<f64> {
    let marker = "Duration: ";
    let start = text.find(marker)? + marker.len();
    let stamp = text[start..].split(',').next()?.trim();
    let mut parts = stamp.split(':');
    let hours: f64 = parts.next()?.parse().ok()?;
    let minutes: f64 = parts.next()?.parse().ok()?;
    let seconds: f64 = parts.next()?.parse().ok()?;
    Some(hours * 3600.0 + minutes * 60.0 + seconds)
}

async fn extract_audio_wav(
    ctx: &JobCtx,
    project_id: &str,
    input: &Path,
    audio_wav: &Path,
    duration: Option<f64>,
) -> Result<(), String> {
    if audio_wav.is_file() {
        return Ok(());
    }
    if !ctx.tool_ready("ffmpeg") {
        return Err(
            "FFmpeg is missing from the app bundle, so audio cannot be prepared. Reinstall the app.".to_string(),
        );
    }
    ctx.emit("audio", 48, "Preparing audio...", Some(project_id));
    let ffmpeg = ctx.sidecar("ffmpeg");
    let ctx_clone = ctx.clone();
    let project_owned = project_id.to_string();
    let output = run_streaming(
        &ffmpeg,
        &[
            "-y".to_string(),
            "-i".to_string(),
            input.to_string_lossy().into_owned(),
            "-vn".to_string(),
            "-ac".to_string(),
            "1".to_string(),
            "-ar".to_string(),
            "16000".to_string(),
            "-c:a".to_string(),
            "pcm_s16le".to_string(),
            "-progress".to_string(),
            "pipe:1".to_string(),
            "-nostats".to_string(),
            audio_wav.to_string_lossy().into_owned(),
        ],
        &ctx.cancel,
        None,
        move |line| {
            if let (Some(seconds), Some(total)) = (parse_ffmpeg_out_time(line), duration) {
                if total > 0.0 {
                    let percent = 48 + ((seconds / total).clamp(0.0, 1.0) * 7.0) as u32;
                    ctx_clone.emit("audio", percent, "Preparing audio...", Some(&project_owned));
                }
            }
        },
    )
    .await?;
    if !output.success || !audio_wav.is_file() {
        return Err(format!(
            "Could not extract audio from this video. It may have no audio track. ({})",
            tail(&output.stderr, 300)
        ));
    }
    Ok(())
}

/// FFmpeg `-progress` emits `out_time_ms=<microseconds>` (the name lies).
fn parse_ffmpeg_out_time(line: &str) -> Option<f64> {
    let value = line.strip_prefix("out_time_ms=")?;
    value.trim().parse::<f64>().ok().map(|us| us / 1_000_000.0)
}

// ---- transcription (whisper.cpp) ------------------------------------------

async fn transcribe(
    ctx: &JobCtx,
    project_id: &str,
    cache: &Path,
    audio_wav: &Path,
    language: &str,
) -> Result<Vec<Word>, String> {
    if !ctx.tool_ready("whisper-cli") {
        return Err(
            "whisper-cli is missing from the app bundle, so transcription cannot run. Reinstall the app.".to_string(),
        );
    }
    let model = ctx.store.settings().model;
    let model_file = model_path(&ctx.data_dir, &model);
    if !model_ready(&ctx.data_dir, &model) {
        return Err(format!(
            "The '{model}' speech model is not downloaded yet. Open Settings and download it first (one-time download), then try again."
        ));
    }
    let whisper = ctx.sidecar("whisper-cli");
    let output_base = cache.join("transcript");
    let threads = std::thread::available_parallelism()
        .map(|cores| (cores.get() / 2).clamp(2, 6))
        .unwrap_or(4);

    ctx.emit("transcribe", 55, "Transcribing speech on this PC...", Some(project_id));

    // First try with DTW token timestamps; older whisper builds that do
    // not know the preset get one retry without it.
    let mut last_error = String::new();
    for use_dtw in [true, false] {
        let mut args = vec![
            "-m".to_string(),
            model_file.to_string_lossy().into_owned(),
            "-f".to_string(),
            audio_wav.to_string_lossy().into_owned(),
            "-l".to_string(),
            language.to_string(),
            "-ojf".to_string(),
            "-of".to_string(),
            output_base.to_string_lossy().into_owned(),
            "-pp".to_string(),
            "-t".to_string(),
            threads.to_string(),
        ];
        if use_dtw {
            if let Some(preset) = settings::dtw_preset(&model) {
                args.push("-dtw".to_string());
                args.push(preset.to_string());
                args.push("-nfa".to_string());
            } else {
                continue;
            }
        }
        let ctx_clone = ctx.clone();
        let project_owned = project_id.to_string();
        let output = run_streaming(&whisper, &args, &ctx.cancel, None, move |line| {
            if let Some(percent) = parse_percent(line) {
                ctx_clone.emit(
                    "transcribe",
                    55 + percent * 35 / 100,
                    "Transcribing speech on this PC...",
                    Some(&project_owned),
                );
            }
        })
        .await?;
        if output.success {
            let json_path = cache.join("transcript.json");
            let raw = std::fs::read_to_string(&json_path).map_err(|e| {
                format!("Transcription finished but its output could not be read: {e}")
            })?;
            return parse_whisper_json(&raw);
        }
        last_error = tail(&output.stderr, 400);
        ctx.check_cancelled()?;
    }
    Err(format!("Transcription failed: {last_error}"))
}

/// Parse whisper.cpp `-ojf` JSON into words. Tokens are sub-word pieces;
/// a token starting with a space begins a new word, other tokens
/// (including punctuation) are glued onto the current word. Falls back
/// to splitting segment text evenly when a build emits no tokens.
fn parse_whisper_json(raw: &str) -> Result<Vec<Word>, String> {
    let value: serde_json::Value = serde_json::from_str(raw)
        .map_err(|e| format!("Could not parse the transcription output: {e}"))?;
    let segments = value
        .get("transcription")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Transcription output had no segments.".to_string())?;

    let mut words: Vec<Word> = Vec::new();
    for segment in segments {
        let tokens = segment.get("tokens").and_then(|v| v.as_array());
        match tokens {
            Some(tokens) if !tokens.is_empty() => {
                for token in tokens {
                    let text = token.get("text").and_then(|v| v.as_str()).unwrap_or("");
                    let trimmed = text.trim();
                    if trimmed.is_empty() || trimmed.starts_with("[_") {
                        continue;
                    }
                    let offsets = token.get("offsets");
                    let from_ms = offsets
                        .and_then(|o| o.get("from"))
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    let to_ms = offsets
                        .and_then(|o| o.get("to"))
                        .and_then(|v| v.as_f64())
                        .unwrap_or(from_ms);
                    let starts_word = text.starts_with(' ') || words.is_empty();
                    if starts_word {
                        words.push(Word {
                            text: trimmed.to_string(),
                            start_sec: from_ms / 1000.0,
                            end_sec: (to_ms / 1000.0).max(from_ms / 1000.0 + 0.05),
                        });
                    } else if let Some(last) = words.last_mut() {
                        last.text.push_str(trimmed);
                        last.end_sec = (to_ms / 1000.0).max(last.end_sec);
                    }
                }
            }
            _ => {
                let text = segment.get("text").and_then(|v| v.as_str()).unwrap_or("");
                let offsets = segment.get("offsets");
                let from = offsets
                    .and_then(|o| o.get("from"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0)
                    / 1000.0;
                let to = offsets
                    .and_then(|o| o.get("to"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(from * 1000.0)
                    / 1000.0;
                let pieces: Vec<&str> = text.split_whitespace().collect();
                if !pieces.is_empty() && to > from {
                    let step = (to - from) / pieces.len() as f64;
                    for (i, piece) in pieces.iter().enumerate() {
                        words.push(Word {
                            text: piece.to_string(),
                            start_sec: from + step * i as f64,
                            end_sec: from + step * (i + 1) as f64,
                        });
                    }
                }
            }
        }
    }

    words.sort_by(|a, b| {
        a.start_sec
            .partial_cmp(&b.start_sec)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for word in &mut words {
        if word.end_sec <= word.start_sec {
            word.end_sec = word.start_sec + 0.05;
        }
    }
    Ok(words)
}

// ---- export ----------------------------------------------------------------

/// Export the given clips (or the selected ones when `clip_ids` is
/// empty) as 1080x1920 MP4s with burned-in captions. Runs inside the
/// command, emitting "job-progress"; cancel via the emitted jobId.
/// Returns the updated project. Individual clip failures are reported
/// after the rest finish, and the failed clips keep status "error".
#[tauri::command]
pub async fn export_clips(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    clip_ids: Vec<String>,
    output_dir: String,
) -> Result<Project, String> {
    let output_path = PathBuf::from(output_dir.trim());
    if output_dir.trim().is_empty() {
        return Err("Choose an output folder first.".to_string());
    }
    std::fs::create_dir_all(&output_path)
        .map_err(|e| format!("Could not create the output folder: {e}"))?;
    if !tool_ready(&app, &state.data_dir, "ffmpeg") {
        return Err(
            "FFmpeg is missing from the app bundle, so clips cannot be exported. Reinstall the app.".to_string(),
        );
    }
    let project = state
        .store
        .project(&project_id)
        .ok_or_else(|| format!("Project not found: {project_id}"))?;
    let wanted: Vec<Clip> = if clip_ids.is_empty() {
        project.clips.iter().filter(|c| c.selected).cloned().collect()
    } else {
        project
            .clips
            .iter()
            .filter(|c| clip_ids.contains(&c.id))
            .cloned()
            .collect()
    };
    if wanted.is_empty() {
        return Err("Select at least one clip to export.".to_string());
    }

    let job_id = uuid::Uuid::new_v4().to_string();
    let ctx = JobCtx::from_state(&app, &state, job_id);
    let total = wanted.len() as u32;
    let mut failures: Vec<String> = Vec::new();

    for (index, clip) in wanted.iter().enumerate() {
        if ctx.check_cancelled().is_err() {
            failures.push("Export cancelled.".to_string());
            break;
        }
        let base = index as u32 * 100 / total;
        let span = 100 / total;
        ctx.emit(
            "export",
            base,
            &format!("Exporting clip {} of {}...", index + 1, total),
            Some(&project_id),
        );
        let _ = ctx.store.update_project(&project_id, |project| {
            if let Some(stored) = project.clips.iter_mut().find(|c| c.id == clip.id) {
                stored.status = "exporting".to_string();
            }
        });
        // Re-read the project so edits made since selection are honoured.
        let fresh = match ctx.store.project(&project_id) {
            Some(project) => project,
            None => {
                failures.push("Project was deleted during export.".to_string());
                break;
            }
        };
        let fresh_clip = fresh
            .clips
            .iter()
            .find(|c| c.id == clip.id)
            .cloned()
            .unwrap_or_else(|| clip.clone());
        match export_one(&ctx, &fresh, &fresh_clip, &output_path, base, span).await {
            Ok(exported_path) => {
                let _ = ctx.store.update_project(&project_id, |project| {
                    if let Some(stored) = project.clips.iter_mut().find(|c| c.id == clip.id) {
                        stored.status = "exported".to_string();
                        stored.export_path = Some(exported_path.clone());
                    }
                });
            }
            Err(message) => {
                let _ = ctx.store.update_project(&project_id, |project| {
                    if let Some(stored) = project.clips.iter_mut().find(|c| c.id == clip.id) {
                        stored.status = "error".to_string();
                    }
                });
                failures.push(format!("Clip {}: {}", clip.rank, message));
                if message == "Cancelled." {
                    break;
                }
            }
        }
    }

    ctx.finish();
    let project = state
        .store
        .project(&project_id)
        .ok_or_else(|| format!("Project not found: {project_id}"))?;
    if failures.is_empty() {
        ctx.emit("done", 100, "Export finished.", Some(&project_id));
        Ok(project)
    } else {
        ctx.emit("error", 0, &failures.join(" "), Some(&project_id));
        Err(failures.join(" "))
    }
}

async fn export_one(
    ctx: &JobCtx,
    project: &Project,
    clip: &Clip,
    output_dir: &Path,
    base_percent: u32,
    span_percent: u32,
) -> Result<String, String> {
    let trim_start = clip.edit.trim_start_sec;
    let trim_end = clip.edit.trim_end_sec;
    let duration = trim_end - trim_start;
    if duration < 1.0 {
        return Err("Clip is shorter than 1 second after trimming.".to_string());
    }
    let cache = ctx.project_cache(&project.id);
    std::fs::create_dir_all(&cache)
        .map_err(|e| format!("Could not create the project cache folder: {e}"))?;

    // Decide the input: local file / full download can be seeked in
    // place; audio-first projects fetch just this segment now.
    let (input, seek_start) = if let Some(source_path) = &project.source_path {
        let path = PathBuf::from(source_path);
        if !path.is_file() {
            return Err(format!("Source file is missing: {}", path.display()));
        }
        (path, trim_start)
    } else if cache.join("source.mp4").is_file() {
        (cache.join("source.mp4"), trim_start)
    } else if let Some(url) = &project.source_url {
        let segment = download_segment(ctx, project, clip, url, trim_start, trim_end, base_percent)
            .await?;
        (segment, 0.0)
    } else {
        return Err("This project has no source video to export from.".to_string());
    };

    // Captions: transcript words in range, or re-timed edited text.
    let words_in_range: Vec<Word> = project
        .transcript
        .iter()
        .filter(|w| w.end_sec > trim_start && w.start_sec < trim_end)
        .cloned()
        .collect();
    let original_text = words_in_range
        .iter()
        .map(|w| w.text.trim())
        .collect::<Vec<_>>()
        .join(" ");
    let edited = clip.edit.transcript_text.trim();
    let caption_words = if !edited.is_empty() && edited != original_text.trim() {
        ass::retime_edited_text(edited, trim_start, trim_end)
    } else {
        words_in_range
    };
    let template = templates::find_builtin(&clip.edit.caption.template_id)
        .or_else(|| {
            ctx.store
                .custom_templates()
                .into_iter()
                .find(|t| t.id == clip.edit.caption.template_id)
        })
        .unwrap_or_else(|| templates::builtin_templates()[0].clone());
    let ass_path = cache.join(format!("clip-{}.ass", clip.id));
    let ass_text = ass::generate_ass(&caption_words, trim_start, &clip.edit.caption, &template);
    std::fs::write(&ass_path, ass_text)
        .map_err(|e| format!("Could not write the caption file: {e}"))?;

    // Centre crop to 9:16 with the manual cropX offset (no face
    // tracking), scale to 1080x1920, burn captions.
    // Editor cropX is -1 (left) .. 1 (right), 0 = centre.
    let crop_x = (clip.edit.crop_x.clamp(-1.0, 1.0) + 1.0) / 2.0;
    let mut filter = format!(
        "crop=w='min(iw\\,ih*9/16)':h='min(ih\\,iw*16/9)':x='(in_w-out_w)*{crop_x:.3}':y='(in_h-out_h)/2',scale=1080:1920:flags=lanczos,subtitles=filename='{}'",
        ass::escape_filter_path(&ass_path)
    );
    if let Some(fonts) = ass::fonts_dir(&ctx.app) {
        filter.push_str(&format!(":fontsdir='{}'", ass::escape_filter_path(&fonts)));
    }

    let output_file = output_dir.join(format!(
        "{}-{}.mp4",
        sanitize_filename(&clip.title),
        clip.rank
    ));

    let ffmpeg = ctx.sidecar("ffmpeg");
    let mut args: Vec<String> = vec!["-y".to_string()];
    if seek_start > 0.0 {
        args.push("-ss".to_string());
        args.push(format!("{seek_start:.3}"));
    }
    args.extend([
        "-i".to_string(),
        input.to_string_lossy().into_owned(),
        "-t".to_string(),
        format!("{duration:.3}"),
        "-vf".to_string(),
        filter,
        "-c:v".to_string(),
        "libx264".to_string(),
        "-preset".to_string(),
        "medium".to_string(),
        "-crf".to_string(),
        "19".to_string(),
        "-pix_fmt".to_string(),
        "yuv420p".to_string(),
        "-r".to_string(),
        "30".to_string(),
        "-c:a".to_string(),
        "aac".to_string(),
        "-b:a".to_string(),
        "160k".to_string(),
        "-ar".to_string(),
        "48000".to_string(),
        "-movflags".to_string(),
        "+faststart".to_string(),
        "-progress".to_string(),
        "pipe:1".to_string(),
        "-nostats".to_string(),
        output_file.to_string_lossy().into_owned(),
    ]);

    let ctx_clone = ctx.clone();
    let project_owned = project.id.clone();
    let output = run_streaming(&ffmpeg, &args, &ctx.cancel, None, move |line| {
        if let Some(seconds) = parse_ffmpeg_out_time(line) {
            let fraction = (seconds / duration).clamp(0.0, 1.0);
            let percent = base_percent + (fraction * span_percent as f64) as u32;
            ctx_clone.emit("export", percent, "Exporting...", Some(&project_owned));
        }
    })
    .await?;
    if !output.success {
        return Err(format!("FFmpeg export failed: {}", tail(&output.stderr, 400)));
    }
    let size = std::fs::metadata(&output_file).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        return Err("FFmpeg produced an empty file.".to_string());
    }
    Ok(output_file.to_string_lossy().into_owned())
}

/// Audio-first export: fetch only this clip's section with yt-dlp.
async fn download_segment(
    ctx: &JobCtx,
    project: &Project,
    clip: &Clip,
    url: &str,
    trim_start: f64,
    trim_end: f64,
    base_percent: u32,
) -> Result<PathBuf, String> {
    if !ctx.tool_ready("yt-dlp") {
        return Err(
            "yt-dlp is missing from the app bundle, so this clip's video cannot be fetched.".to_string(),
        );
    }
    let cache = ctx.project_cache(&project.id);
    let segment = cache.join(format!(
        "segment-{}-{}-{}.mp4",
        clip.id,
        (trim_start * 1000.0) as i64,
        (trim_end * 1000.0) as i64
    ));
    if segment.is_file() && std::fs::metadata(&segment).map(|m| m.len()).unwrap_or(0) > 0 {
        return Ok(segment);
    }
    ctx.emit(
        "export",
        base_percent,
        "Downloading this clip's video section...",
        Some(&project.id),
    );
    let ytdlp = ctx.sidecar("yt-dlp");
    let ctx_clone = ctx.clone();
    let project_owned = project.id.clone();
    let output = run_streaming(
        &ytdlp,
        &[
            "--no-playlist".to_string(),
            "--newline".to_string(),
            "--download-sections".to_string(),
            format!("*{trim_start:.3}-{trim_end:.3}"),
            "--force-keyframes-at-cuts".to_string(),
            "-f".to_string(),
            "bv*[height<=1080]+ba/b[height<=1080]/b".to_string(),
            "--merge-output-format".to_string(),
            "mp4".to_string(),
            "-o".to_string(),
            segment.to_string_lossy().into_owned(),
            url.to_string(),
        ],
        &ctx.cancel,
        None,
        move |line| {
            if let Some(percent) = parse_percent(line) {
                ctx_clone.emit(
                    "export",
                    base_percent + percent / 4,
                    "Downloading this clip's video section...",
                    Some(&project_owned),
                );
            }
        },
    )
    .await?;
    if !output.success || !segment.is_file() {
        return Err(friendly_ytdlp_error(&output.stderr));
    }
    Ok(segment)
}

// ---- model download / yt-dlp update ----------------------------------------

/// Download a whisper ggml model from the whisper.cpp Hugging Face repo
/// into `<app-data>/models/`, streaming with "job-progress" events
/// (jobId `model-{model}`). Returns the refreshed setup status.
#[tauri::command]
pub async fn download_model(
    app: AppHandle,
    state: State<'_, AppState>,
    model: String,
) -> Result<SetupStatus, String> {
    if !settings::is_valid_model(&model) {
        return Err(format!(
            "Unknown whisper model '{model}'. Choose one of: {}.",
            settings::MODELS.join(", ")
        ));
    }
    if model_ready(&state.data_dir, &model) {
        return Ok(setup_status(&app, &state).await);
    }
    let job_id = format!("model-{model}");
    let ctx = JobCtx::from_state(&app, &state, job_id);
    let result = download_model_inner(&ctx, &state, &model).await;
    ctx.finish();
    match result {
        Ok(()) => {
            ctx.emit("done", 100, "Model downloaded.", None);
            Ok(setup_status(&app, &state).await)
        }
        Err(message) => {
            ctx.emit("error", 0, &message, None);
            Err(message)
        }
    }
}


async fn download_model_inner(ctx: &JobCtx, state: &AppState, model: &str) -> Result<(), String> {
    let url = format!(
        "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{model}.bin"
    );
    ctx.emit("model", 0, &format!("Downloading the '{model}' speech model..."), None);
    let response = state
        .http
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Model download could not start: {e}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "Model download failed with HTTP {}. Check your connection and try again.",
            response.status().as_u16()
        ));
    }
    let total = response.content_length().unwrap_or(0);
    let models_dir = state.data_dir.join("models");
    tokio::fs::create_dir_all(&models_dir)
        .await
        .map_err(|e| format!("Could not create the models folder: {e}"))?;
    let tmp_path = models_dir.join(format!("ggml-{model}.bin.tmp"));
    let final_path = model_path(&state.data_dir, model);
    let mut file = tokio::fs::File::create(&tmp_path)
        .await
        .map_err(|e| format!("Could not create the model file: {e}"))?;

    let mut downloaded: u64 = 0;
    let mut stream = response.bytes_stream();
    let mut last_percent = u32::MAX;
    while let Some(chunk) = stream.next().await {
        if ctx.cancel.load(Ordering::SeqCst) {
            drop(file);
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Err("Cancelled.".to_string());
        }
        let chunk = chunk.map_err(|e| format!("Model download interrupted: {e}"))?;
        file.write_all(&chunk)
            .await
            .map_err(|e| format!("Could not write the model file: {e}"))?;
        downloaded += chunk.len() as u64;
        if total > 0 {
            let percent = ((downloaded as f64 / total as f64) * 100.0) as u32;
            if percent != last_percent {
                last_percent = percent;
                ctx.emit(
                    "model",
                    percent,
                    &format!(
                        "Downloading the '{model}' speech model... {} / {} MB",
                        downloaded / 1_000_000,
                        total / 1_000_000
                    ),
                    None,
                );
            }
        }
    }
    file.flush()
        .await
        .map_err(|e| format!("Could not finish the model file: {e}"))?;
    drop(file);
    if total > 0 && downloaded < total {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err("Model download was incomplete. Check your connection and try again.".to_string());
    }
    tokio::fs::rename(&tmp_path, &final_path)
        .await
        .map_err(|e| format!("Could not save the model file: {e}"))?;
    Ok(())
}

/// Update yt-dlp. Tries `yt-dlp -U` first; when the bundled copy is not
/// writable (typical for a Program Files install) it downloads the
/// latest release into `<app-data>/bin/`, which sidecar resolution
/// prefers from then on. Emits "job-progress" (jobId "ytdlp-update").
#[tauri::command]
pub async fn update_ytdlp(app: AppHandle, state: State<'_, AppState>) -> Result<String, String> {
    let ctx = JobCtx::from_state(&app, &state, "ytdlp-update".to_string());
    let result = update_ytdlp_inner(&ctx, &state).await;
    ctx.finish();
    match &result {
        Ok(message) => ctx.emit("done", 100, message, None),
        Err(message) => ctx.emit("error", 0, message, None),
    }
    result
}

async fn update_ytdlp_inner(ctx: &JobCtx, state: &AppState) -> Result<String, String> {
    ctx.emit("update", 5, "Updating yt-dlp...", None);
    if ctx.tool_ready("yt-dlp") {
        let ytdlp = ctx.sidecar("yt-dlp");
        if let Ok(output) = run_capture(
            &ytdlp,
            &["-U".to_string()],
            &ctx.cancel,
            Some(Duration::from_secs(180)),
        )
        .await
        {
            if output.success {
                let version = ytdlp_version(ctx).await;
                return Ok(match version {
                    Some(version) => format!("yt-dlp is up to date (version {version})."),
                    None => "yt-dlp update finished.".to_string(),
                });
            }
        }
        ctx.check_cancelled()?;
    }

    // Fallback: download the latest release binary into app-data/bin.
    let asset = if cfg!(windows) {
        "yt-dlp.exe"
    } else if cfg!(target_os = "macos") {
        "yt-dlp_macos"
    } else {
        "yt-dlp"
    };
    let url = format!("https://github.com/yt-dlp/yt-dlp/releases/latest/download/{asset}");
    ctx.emit("update", 20, "Downloading the latest yt-dlp...", None);
    let response = state
        .http
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("yt-dlp download could not start: {e}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "yt-dlp download failed with HTTP {}.",
            response.status().as_u16()
        ));
    }
    let total = response.content_length().unwrap_or(0);
    let bin_dir = state.data_dir.join("bin");
    tokio::fs::create_dir_all(&bin_dir)
        .await
        .map_err(|e| format!("Could not create the tools folder: {e}"))?;
    let tmp_path = bin_dir.join(format!("{}.tmp", exe_name("yt-dlp")));
    let final_path = bin_dir.join(exe_name("yt-dlp"));
    let mut file = tokio::fs::File::create(&tmp_path)
        .await
        .map_err(|e| format!("Could not create the yt-dlp file: {e}"))?;
    let mut downloaded: u64 = 0;
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        if ctx.cancel.load(Ordering::SeqCst) {
            drop(file);
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Err("Cancelled.".to_string());
        }
        let chunk = chunk.map_err(|e| format!("yt-dlp download interrupted: {e}"))?;
        file.write_all(&chunk)
            .await
            .map_err(|e| format!("Could not write the yt-dlp file: {e}"))?;
        downloaded += chunk.len() as u64;
        if total > 0 {
            let percent = 20 + ((downloaded as f64 / total as f64) * 70.0) as u32;
            ctx.emit("update", percent, "Downloading the latest yt-dlp...", None);
        }
    }
    file.flush()
        .await
        .map_err(|e| format!("Could not finish the yt-dlp file: {e}"))?;
    drop(file);
    tokio::fs::rename(&tmp_path, &final_path)
        .await
        .map_err(|e| format!("Could not save yt-dlp: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&final_path, std::fs::Permissions::from_mode(0o755));
    }
    let version = ytdlp_version(ctx).await;
    Ok(match version {
        Some(version) => format!("yt-dlp updated to version {version}."),
        None => "yt-dlp downloaded, but its version could not be read.".to_string(),
    })
}

async fn ytdlp_version(ctx: &JobCtx) -> Option<String> {
    let ytdlp = ctx.sidecar("yt-dlp");
    let output = run_capture(
        &ytdlp,
        &["--version".to_string()],
        &ctx.cancel,
        Some(Duration::from_secs(15)),
    )
    .await
    .ok()?;
    if output.success {
        output.stdout.lines().next().map(|line| line.trim().to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_parsing() {
        assert_eq!(parse_percent("[download]  42.3% of 10.00MiB"), Some(42));
        assert_eq!(
            parse_percent("whisper_print_progress_callback: progress =  75%"),
            Some(75)
        );
        assert_eq!(parse_percent("no progress here"), None);
    }

    #[test]
    fn filename_sanitising() {
        assert_eq!(sanitize_filename("Why do people fail?"), "Why-do-people-fail");
        assert_eq!(sanitize_filename("  ...  "), "clip");
        assert_eq!(sanitize_filename("কেন সবাই ভুল করে"), "কেন-সবাই-ভুল-করে");
    }

    #[test]
    fn ffmpeg_duration_parsing() {
        let text = "  Duration: 00:12:34.56, start: 0.000000, bitrate: 1000 kb/s";
        let duration = parse_ffmpeg_duration(text).expect("duration");
        assert!((duration - 754.56).abs() < 0.01);
        assert_eq!(parse_ffmpeg_duration("nothing"), None);
    }

    #[test]
    fn whisper_tokens_merge_into_words() {
        let raw = r#"{"transcription":[{"offsets":{"from":0,"to":1600},"text":" Hello world, again","tokens":[
            {"text":"[_BEG_]","offsets":{"from":0,"to":0}},
            {"text":" Hel","offsets":{"from":0,"to":200}},
            {"text":"lo","offsets":{"from":200,"to":400}},
            {"text":" world","offsets":{"from":400,"to":900}},
            {"text":",","offsets":{"from":900,"to":950}},
            {"text":" again","offsets":{"from":1000,"to":1600}}
        ]}]}"#;
        let words = parse_whisper_json(raw).expect("words");
        assert_eq!(words.len(), 3);
        assert_eq!(words[0].text, "Hello");
        assert_eq!(words[1].text, "world,");
        assert!((words[2].start_sec - 1.0).abs() < 0.001);
    }

    #[test]
    fn friendly_errors_mention_local_file() {
        let message = friendly_ytdlp_error("ERROR: Private video. Sign in if you've been granted access");
        assert!(message.contains("From file"), "{message}");
    }
}
