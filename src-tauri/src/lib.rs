//! AvroClip Studio - Rust core.
//!
//! A local Windows Shorts maker: yt-dlp fetches audio/video, whisper.cpp
//! transcribes on-device, ranking.rs picks candidate clips, FFmpeg exports
//! 1080x1920 MP4s with burned-in ASS captions, publish.rs uploads to
//! YouTube. No cloud AI, no account needed for the core flow.
//!
//! Module map:
//! - `models`    IPC types (camelCase JSON, frontend contract)
//! - `store`     atomic JSON persistence in the app data dir
//! - `settings`  settings/options validation + whisper model catalogue
//! - `ranking`   deterministic transcript-only clip scoring (pure, tested)
//! - `templates` 24 builtin caption templates + custom validation
//! - `ass`       ASS subtitle generation (karaoke, dragged position)
//! - `engine`    sidecar orchestration + most Tauri commands
//! - `publish`   YouTube OAuth/upload/queue commands (separate module)
//!
//! ## Contract for publish.rs
//! `publish.rs` owns these `#[tauri::command]` functions, registered below:
//! `import_client_secret(state, json) -> Result<ChannelInfo, String>`,
//! `connect_youtube(app, state) -> Result<ChannelInfo, String>`,
//! `disconnect_youtube(state) -> Result<(), String>`,
//! `get_channel(state) -> Result<Option<ChannelInfo>, String>`,
//! `list_playlists(state) -> Result<Vec<Playlist>, String>`,
//! `prepare_publish(app, state, project_id, clip_id) -> Result<PreparedPublish, String>`,
//! `generate_thumbnails(app, state, project_id, clip_id, title) -> Result<Vec<String>, String>`,
//! `queue_publish(app, state, items) -> Result<Vec<QueueItem>, String>`,
//! `list_queue(state) -> Result<Vec<QueueItem>, String>`,
//! `retry_queue_item(app, state, id) -> Result<QueueItem, String>`,
//! `cancel_queue_item(state, id) -> Result<QueueItem, String>`
//! (all `pub async fn`, `state: tauri::State<'_, AppState>`,
//! `app: tauri::AppHandle` where shown).
//!
//! What publish.rs may use from here (all `pub(crate)`):
//! - `AppState { store, data_dir, cache_dir, http, jobs }` fields below;
//!   settings via `state.store.settings()`, projects/queue/channel/quota
//!   via the `Store` methods in store.rs.
//! - `crate::engine::sidecar_path(app, state, "ffmpeg")` for thumbnails,
//!   `crate::engine::project_cache_dir(state, project_id)`,
//!   `crate::engine::emit_upload_progress(app, queue_id, percent, status, message)`.
//! - `crate::models::*` types; emit "upload-progress" events only.

pub mod ass;
pub mod engine;
pub mod models;
pub mod publish;
pub mod ranking;
pub mod settings;
pub mod store;
pub mod templates;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tauri::Manager;

use crate::store::Store;

/// Managed Tauri state. Fields are `pub(crate)` so engine.rs and
/// publish.rs can share them; nothing here is exposed to the frontend
/// directly (see `models::AppStateView` for the DTO).
pub struct AppState {
    pub(crate) store: Arc<Store>,
    /// App data dir: JSON store, `models/`, downloaded `bin/` tools.
    pub(crate) data_dir: PathBuf,
    /// Cache dir: per-project audio/segments/ASS files (cleanup target).
    pub(crate) cache_dir: PathBuf,
    pub(crate) http: reqwest::Client,
    /// jobId -> cancellation flag, for `cancel_job`.
    pub(crate) jobs: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
}

impl AppState {
    fn new(data_dir: PathBuf, cache_dir: PathBuf) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("AvroClipStudio/", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            store: Arc::new(Store::load(data_dir.clone())),
            data_dir,
            cache_dir,
            http,
            jobs: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Register a cancellable job and return its flag. Engine/publish code
    /// polls the flag and kills child processes / stops uploads when set.
    pub(crate) fn register_job(&self, job_id: &str) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.insert(job_id.to_string(), flag.clone());
        }
        flag
    }

    pub(crate) fn finish_job(&self, job_id: &str) {
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.remove(job_id);
        }
    }

    /// Returns true when a running job was found and signalled.
    pub(crate) fn cancel_job(&self, job_id: &str) -> bool {
        if let Ok(jobs) = self.jobs.lock() {
            if let Some(flag) = jobs.get(job_id) {
                flag.store(true, Ordering::SeqCst);
                return true;
            }
        }
        false
    }
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let cache_dir = app
                .path()
                .app_cache_dir()
                .unwrap_or_else(|_| data_dir.join("cache"));
            std::fs::create_dir_all(&data_dir)?;
            std::fs::create_dir_all(&cache_dir)?;
            std::fs::create_dir_all(data_dir.join("models"))?;
            std::fs::create_dir_all(data_dir.join("bin"))?;
            app.manage(AppState::new(data_dir, cache_dir));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // Core engine commands (engine.rs)
            engine::get_app_state,
            engine::create_project_from_url,
            engine::create_project_from_file,
            engine::list_projects,
            engine::get_project,
            engine::delete_project,
            engine::update_clip_selection,
            engine::select_top_clips,
            engine::update_clip_edit,
            engine::apply_style_to_all,
            engine::export_clips,
            engine::cancel_job,
            engine::list_templates,
            engine::save_custom_template,
            engine::delete_custom_template,
            engine::import_templates_json,
            engine::export_templates_json,
            engine::get_settings,
            engine::update_settings,
            engine::download_model,
            engine::update_ytdlp,
            engine::cleanup_storage,
            engine::pick_video_file,
            engine::pick_output_folder,
            // YouTube publish commands (publish.rs)
            publish::import_client_secret,
            publish::connect_youtube,
            publish::disconnect_youtube,
            publish::get_channel,
            publish::list_playlists,
            publish::prepare_publish,
            publish::generate_thumbnails,
            publish::queue_publish,
            publish::list_queue,
            publish::retry_queue_item,
            publish::cancel_queue_item,
        ])
        .run(tauri::generate_context!())
        .expect("error while running AvroClip Studio");
}
