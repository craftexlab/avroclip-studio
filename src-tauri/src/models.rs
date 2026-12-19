//! IPC data types shared with the frontend.
//!
//! Every struct serialises as camelCase JSON (`rename_all = "camelCase"`),
//! matching the frontend contract exactly. Field order here is the order the
//! frontend sees; do not rename fields without updating the frontend types.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Options chosen on the create screen.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub clip_count: u32,
    /// `None` = auto length (ranking targets 35-50s windows).
    pub clip_length_sec: Option<u32>,
    /// "auto" | "bn" | "en" (passed to whisper as `-l`).
    pub language: String,
    /// "audio-first" (download audio only, fetch segments at export) |
    /// "full" (download the whole video up front, max 1080p).
    pub mode: String,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            clip_count: 5,
            clip_length_sec: None,
            language: "auto".to_string(),
            mode: "audio-first".to_string(),
        }
    }
}

/// One transcribed word with timestamps in seconds from the source start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Word {
    pub text: String,
    pub start_sec: f64,
    pub end_sec: f64,
}

/// Per-signal clip score, each 0-100. See ranking.rs for how these are
/// computed (all signals are transcript-derived; there is no audio-energy
/// or face-tracking analysis - see the honesty notes in ranking.rs).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Breakdown {
    pub hook: u32,
    pub retention: u32,
    pub clarity: u32,
    pub shareability: u32,
}

/// Caption placement/style for one clip. `x`/`y`/`width` are in the
/// 1080x1920 export space (the editor drags in that coordinate system).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionStyle {
    pub template_id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub scale: f64,
    pub font: String,
    pub size_px: u32,
    pub stroke_px: u32,
    pub highlight_color: String,
    pub background: bool,
    /// "pop" | "karaoke" | "typewriter" | "none"
    /// (legacy "fade" | "slide" | "bounce" are still accepted on import)
    pub animation: String,
}

impl Default for CaptionStyle {
    fn default() -> Self {
        Self {
            template_id: "viral-pop-yellow".to_string(),
            x: 540.0,
            y: 1420.0,
            width: 920.0,
            scale: 1.0,
            font: "Hind Siliguri".to_string(),
            size_px: 76,
            stroke_px: 6,
            highlight_color: "#FFD60A".to_string(),
            background: false,
            animation: "pop".to_string(),
        }
    }
}

/// Everything the user can tweak on one clip in the editor.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipEdit {
    pub trim_start_sec: f64,
    pub trim_end_sec: f64,
    /// Horizontal crop offset, -1.0 (left) .. 1.0 (right), 0.0 = centre.
    /// This is a manual offset only - there is no face tracking.
    pub crop_x: f64,
    pub caption: CaptionStyle,
    /// User-edited caption text for the clip (plain text, words are
    /// re-timed proportionally at export when it differs from the
    /// transcript - see ass.rs).
    pub transcript_text: String,
}

impl Default for ClipEdit {
    fn default() -> Self {
        Self {
            trim_start_sec: 0.0,
            trim_end_sec: 0.0,
            crop_x: 0.0,
            caption: CaptionStyle::default(),
            transcript_text: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub id: String,
    /// 1 = best clip.
    pub rank: u32,
    pub start_sec: f64,
    pub end_sec: f64,
    /// Overall score 0-100 (weighted from `breakdown`).
    pub score: u32,
    pub breakdown: Breakdown,
    pub title: String,
    pub selected: bool,
    /// "ready" | "exporting" | "exported" | "error"
    pub status: String,
    pub export_path: Option<String>,
    pub edit: ClipEdit,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub title: String,
    pub source_url: Option<String>,
    pub source_path: Option<String>,
    pub duration_sec: f64,
    pub language: String,
    /// RFC 3339 timestamp.
    pub created_at: String,
    /// "processing" | "ready" | "error"
    pub status: String,
    pub clips: Vec<Clip>,
    pub transcript: Vec<Word>,
}

/// Visual style of a caption template (see templates.rs for the 24 builtins).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateStyle {
    pub font: String,
    pub size_px: u32,
    pub primary_color: String,
    pub highlight_color: String,
    pub stroke_color: String,
    pub stroke_px: u32,
    pub background: bool,
    pub background_color: String,
    /// "pop" | "karaoke" | "typewriter" | "none"
    pub animation: String,
    pub uppercase: bool,
    /// "bottom" | "center" | "top" (legacy "lower-third" accepted)
    pub position_preset: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: String,
    pub name: String,
    /// "Viral" | "Podcast" | "Bangla" | "News" | "Minimal" | "Animated"
    /// (custom templates may use any non-empty category, e.g. "Custom").
    pub category: String,
    pub builtin: bool,
    pub style: TemplateStyle,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Serialised as "" when unset (frontend treats it as a plain string);
    /// accepts both "" and null on the way in.
    #[serde(
        default,
        serialize_with = "serialize_option_string",
        deserialize_with = "deserialize_option_string"
    )]
    pub output_dir: Option<String>,
    /// whisper.cpp ggml model name: "tiny" | "base" | "small" | "medium" |
    /// "large-v3" | "large-v3-turbo". Default "small" (good Bangla/English
    /// balance on an 8 GB machine).
    pub model: String,
    pub language: String,
    pub mode: String,
    pub clip_count: u32,
    pub clip_length_sec: Option<u32>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            output_dir: None,
            model: "small".to_string(),
            language: "auto".to_string(),
            mode: "audio-first".to_string(),
            clip_count: 5,
            clip_length_sec: None,
        }
    }
}

/// Whether the bundled tools + selected model are usable right now.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupStatus {
    pub ytdlp_ready: bool,
    pub ffmpeg_ready: bool,
    pub whisper_ready: bool,
    pub model_ready: bool,
    pub model_name: String,
    /// Serialised as "" when unknown (frontend treats it as a string).
    #[serde(
        default,
        serialize_with = "serialize_option_string",
        deserialize_with = "deserialize_option_string"
    )]
    pub ytdlp_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelInfo {
    pub name: String,
    pub handle: String,
    pub connected: bool,
}

/// One row of the publish queue (persisted in queue.json).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub id: String,
    pub project_id: String,
    pub clip_id: String,
    pub title: String,
    /// RFC 3339; `None` = publish as soon as the upload finishes.
    pub schedule_at: Option<String>,
    /// "queued" | "uploading" | "processing" | "done" | "error" | "cancelled"
    pub status: String,
    pub percent: u32,
    pub video_id: Option<String>,
    pub error: Option<String>,
    /// "public" | "unlisted" | "private"
    pub privacy: String,
    pub description: String,
    pub tags: Vec<String>,
    pub playlist_id: Option<String>,
    pub category_id: String,
    pub made_for_kids: bool,
    pub thumbnail_path: Option<String>,
    pub file_path: Option<String>,
}

/// One item handed to `queue_publish`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishItem {
    pub project_id: String,
    pub clip_id: String,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub privacy: String,
    pub playlist_id: Option<String>,
    pub category_id: String,
    pub made_for_kids: bool,
    pub schedule_at: Option<String>,
    pub thumbnail_path: Option<String>,
}

/// AI-free, transcript-derived publish metadata + generated thumbnails.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedPublish {
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub hashtags: Vec<String>,
    /// Absolute paths of generated thumbnail images.
    pub thumbnails: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub id: String,
    pub title: String,
}

/// Payload of `get_app_state`. Named `AppStateView` so it does not clash
/// with the managed Tauri state struct `AppState` in lib.rs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStateView {
    pub projects: Vec<Project>,
    pub settings: Settings,
    pub setup: SetupStatus,
    pub channel: Option<ChannelInfo>,
    pub queue: Vec<QueueItem>,
    pub quota_used_today: u32,
}

/// Event payload: emitted on "job-progress" for every background job
/// (project creation, export, model download, yt-dlp update).
/// Job ids: project creation uses the project id itself, export uses a
/// fresh uuid, model download uses `model-{model}`, yt-dlp update uses
/// "ytdlp-update". `cancel_job { jobId }` accepts any of these.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobProgress {
    pub job_id: String,
    /// e.g. "metadata" | "download" | "audio" | "transcribe" | "rank" |
    /// "export" | "model" | "update" | "done" | "error" | "cancelled"
    pub stage: String,
    pub percent: u32,
    pub message: String,
    pub project_id: Option<String>,
}

/// Event payload: emitted on "upload-progress" by publish.rs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadProgress {
    pub queue_id: String,
    pub percent: u32,
    pub status: String,
    pub message: String,
}

fn serialize_option_string<S>(value: &Option<String>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    serializer.serialize_str(value.as_deref().unwrap_or(""))
}

fn deserialize_option_string<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;
    Ok(value.filter(|text| !text.trim().is_empty()))
}
