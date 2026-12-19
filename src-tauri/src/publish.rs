//! YouTube publishing for AvroClip Studio.
//!
//! Official YouTube Data API v3 route only: OAuth 2.0 authorization-code flow
//! with PKCE (loopback redirect on 127.0.0.1) + resumable uploads. No
//! scraping, no unofficial endpoints, no fake data — every value returned
//! here comes from the user's own Google account or from local files.
//!
//! Contract notes (verified against models.rs / store.rs / lib.rs):
//! - Queue/channel/quota persistence goes through `state.store` (the Store
//!   owns queue.json / channel.json / quota.json in memory + on disk);
//!   this module never writes those files directly.
//! - Queue status strings: "queued" | "uploading" | "processing" | "done" |
//!   "error" | "cancelled"; `percent` is u32 0-100.
//! - `import_client_secret` receives the file contents of Google's
//!   client_secret.json as a string; the normalised client id/secret are
//!   kept in `<data_dir>/client_secret.json`.
//! - The refresh token lives in the OS keyring (service "avroclip-studio",
//!   user "youtube-refresh-token"); only if the keyring is unavailable does
//!   it fall back to `<data_dir>/youtube-token.json` (see store_refresh_token).
//! - A future `schedule_at` uploads immediately as private + publishAt, so
//!   the PC can be off at publish time. Past/empty = upload now.
//! - Quota counter increments by 1 per successful upload (default project
//!   quota is 100 uploads/day; Google enforces the real limit).

use std::collections::HashMap;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use percent_encoding::{percent_decode_str, utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, State};

use crate::models::{ChannelInfo, Playlist, PreparedPublish, PublishItem, QueueItem};
use crate::store::Store;
use crate::AppState;

const KEYRING_SERVICE: &str = "avroclip-studio";
const KEYRING_USER: &str = "youtube-refresh-token";
const OAUTH_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const OAUTH_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const API_BASE: &str = "https://www.googleapis.com/youtube/v3";
const UPLOAD_URL: &str =
    "https://www.googleapis.com/upload/youtube/v3/videos?uploadType=resumable&part=snippet,status";
const SCOPES: &str =
    "https://www.googleapis.com/auth/youtube.upload https://www.googleapis.com/auth/youtube.readonly";
/// Resumable-upload chunk size. Must be a multiple of 256 KiB (Google rule).
const CHUNK_BYTES: u64 = 8 * 1024 * 1024;
const DEFAULT_CATEGORY_ID: &str = "22"; // People & Blogs

// ---------------------------------------------------------------------------
// Shared state: abort registry + sequential upload lock
// ---------------------------------------------------------------------------

fn abort_registry() -> &'static Mutex<HashMap<String, tokio::task::AbortHandle>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, tokio::task::AbortHandle>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

/// One upload at a time; queued tasks wait here in spawn order (tokio's
/// Mutex is FIFO-fair), which keeps bandwidth and quota behaviour sane.
fn upload_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

// ---------------------------------------------------------------------------
// Paths / JSON file helpers (only for files this module owns)
// ---------------------------------------------------------------------------

fn client_secret_path(data_dir: &Path) -> PathBuf {
    data_dir.join("client_secret.json")
}
fn token_fallback_path(data_dir: &Path) -> PathBuf {
    data_dir.join("youtube-token.json")
}

fn read_json_value(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Atomic-ish write: write to a temp file in the same folder, then rename.
fn write_json_atomic(path: &Path, value: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create the app data folder: {e}"))?;
    }
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| format!("Could not prepare data to save: {e}"))?;
    std::fs::write(&tmp, text).map_err(|e| format!("Could not save {}: {e}", path.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("Could not save {}: {e}", path.display()))
}

// ---------------------------------------------------------------------------
// Public helpers for the core agent (file-based reads of store-owned files;
// prefer state.store methods when a Store handle is available)
// ---------------------------------------------------------------------------

/// Current queue, oldest first. Empty when nothing was ever queued.
pub fn load_queue(data_dir: &Path) -> Vec<QueueItem> {
    match std::fs::read_to_string(data_dir.join("queue.json")) {
        Ok(text) => serde_json::from_str::<Vec<QueueItem>>(&text).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

/// Uploads recorded today (local date), matching store.rs quota.json
/// format `{ "date": "YYYY-MM-DD", "used": n }`.
pub fn quota_used_today(data_dir: &Path) -> u32 {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    match read_json_value(&data_dir.join("quota.json")) {
        Some(v) if v.get("date").and_then(Value::as_str) == Some(today.as_str()) => v
            .get("used")
            .or_else(|| v.get("count"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32,
        _ => 0,
    }
}

/// Connected channel as last fetched from Google, if any. `connected` is
/// only true when a refresh token is actually stored.
pub fn channel_info(data_dir: &Path) -> Option<ChannelInfo> {
    let v = read_json_value(&data_dir.join("channel.json"))?;
    if v.is_null() {
        return None;
    }
    let name = v.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    let handle = v.get("handle").and_then(Value::as_str).unwrap_or("").to_string();
    let connected = v.get("connected").and_then(Value::as_bool).unwrap_or(false)
        && load_refresh_token(data_dir).is_some();
    Some(ChannelInfo { name, handle, connected })
}

/// Mutate one queue item through the Store (keeps memory + queue.json in
/// sync) and return the updated copy, if it exists.
fn update_queue_item<F>(store: &Store, id: &str, mutate: F) -> Option<QueueItem>
where
    F: FnOnce(&mut QueueItem),
{
    let mut item = store.queue().into_iter().find(|q| q.id == id)?;
    mutate(&mut item);
    store.upsert_queue_item(item).ok()
}

// ---------------------------------------------------------------------------
// Client secret + token storage
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct ClientSecret {
    client_id: String,
    client_secret: String,
}

fn load_client_secret(data_dir: &Path) -> Option<ClientSecret> {
    let v = read_json_value(&client_secret_path(data_dir))?;
    // Normalised form written by import_client_secret; also accept a raw
    // Google file dropped in place (installed/web wrapper).
    let inner = v.get("installed").or_else(|| v.get("web")).unwrap_or(&v);
    let client_id = inner.get("client_id")?.as_str()?.to_string();
    let client_secret = inner.get("client_secret")?.as_str()?.to_string();
    if client_id.is_empty() || client_secret.is_empty() {
        return None;
    }
    Some(ClientSecret { client_id, client_secret })
}

fn store_refresh_token(data_dir: &Path, token: &str) -> Result<(), String> {
    // Preferred: OS keyring (Windows Credential Manager on the target PC).
    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER) {
        if entry.set_password(token).is_ok() {
            let _ = std::fs::remove_file(token_fallback_path(data_dir));
            return Ok(());
        }
    }
    // Fallback ONLY when the keyring is unavailable: a JSON file inside the
    // per-user app-data folder. It is plaintext, protected only by the OS
    // user account — acceptable last resort for a single-user desktop app,
    // and disconnect_youtube deletes it. Never commit or share this file.
    write_json_atomic(&token_fallback_path(data_dir), &json!({ "refreshToken": token }))
}

fn load_refresh_token(data_dir: &Path) -> Option<String> {
    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER) {
        if let Ok(token) = entry.get_password() {
            if !token.is_empty() {
                return Some(token);
            }
        }
    }
    let v = read_json_value(&token_fallback_path(data_dir))?;
    let token = v.get("refreshToken")?.as_str()?.to_string();
    if token.is_empty() {
        None
    } else {
        Some(token)
    }
}

fn delete_refresh_token(data_dir: &Path) {
    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER) {
        let _ = entry.delete_credential();
    }
    let _ = std::fs::remove_file(token_fallback_path(data_dir));
}

// ---------------------------------------------------------------------------
// HTTP helpers
// ---------------------------------------------------------------------------

fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

fn urlencode(value: &str) -> String {
    utf8_percent_encode(value, NON_ALPHANUMERIC).to_string()
}

/// Turn a Google API error body into a short, human message. Never panics.
fn friendly_google_error(status: reqwest::StatusCode, body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        // OAuth errors: { "error": "...", "error_description": "..." }
        if let Some(desc) = v.get("error_description").and_then(Value::as_str) {
            return format!("Google sign-in error: {desc}");
        }
        // API errors: { "error": { "message": "...", "errors": [{ "reason": ... }] } }
        if let Some(err) = v.get("error") {
            let reason = err
                .get("errors")
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(|e| e.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let message = err.get("message").and_then(Value::as_str).unwrap_or("");
            return match reason {
                "quotaExceeded" | "uploadLimitExceeded" | "rateLimitExceeded" => {
                    "YouTube upload quota reached for today. Try again tomorrow, or check \
                     the quota in Google Cloud Console."
                        .to_string()
                }
                "youtubeSignupRequired" | "channelNotFound" => {
                    "This Google account has no YouTube channel yet. Create a channel on \
                     youtube.com first, then connect again."
                        .to_string()
                }
                _ if !message.is_empty() => format!("YouTube error: {message}"),
                _ => format!("YouTube returned an error (HTTP {}).", status.as_u16()),
            };
        }
    }
    format!("YouTube returned an error (HTTP {}).", status.as_u16())
}

/// Exchange the stored refresh token for a fresh access token.
async fn access_token(data_dir: &Path) -> Result<String, String> {
    let secret = load_client_secret(data_dir).ok_or_else(|| {
        "No Google client secret imported yet. Follow the YouTube setup guide in the app first."
            .to_string()
    })?;
    let refresh = load_refresh_token(data_dir).ok_or_else(|| {
        "YouTube is not connected. Connect your channel in the Publish screen first.".to_string()
    })?;
    let body = format!(
        "client_id={}&client_secret={}&refresh_token={}&grant_type=refresh_token",
        urlencode(&secret.client_id),
        urlencode(&secret.client_secret),
        urlencode(&refresh),
    );
    let resp = http_client()
        .post(OAUTH_TOKEN_URL)
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|e| format!("Could not reach Google to refresh sign-in. Check your internet connection. ({e})"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        // invalid_grant usually means the user revoked access or the token
        // expired (testing-mode consent screens expire after 7 days).
        if text.contains("invalid_grant") {
            return Err(
                "YouTube sign-in has expired or was revoked. Disconnect and connect your \
                 channel again."
                    .to_string(),
            );
        }
        return Err(friendly_google_error(status, &text));
    }
    let v: Value = serde_json::from_str(&text)
        .map_err(|_| "Google sent an unexpected sign-in response.".to_string())?;
    v.get("access_token")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| "Google did not return an access token.".to_string())
}

async fn api_get_json(token: &str, url: &str) -> Result<Value, String> {
    let resp = http_client()
        .get(url)
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| format!("Could not reach YouTube. Check your internet connection. ({e})"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(friendly_google_error(status, &text));
    }
    serde_json::from_str(&text).map_err(|_| "YouTube sent an unexpected response.".to_string())
}

// ---------------------------------------------------------------------------
// Commands: client secret / connect / disconnect / channel / playlists
// ---------------------------------------------------------------------------

/// Import the contents of Google's `client_secret.json` (Desktop app type).
/// Stored normalised in app data; the user is not connected until
/// `connect_youtube` succeeds, so a fresh import returns `connected: false`.
#[tauri::command]
pub async fn import_client_secret(
    state: State<'_, AppState>,
    json: String,
) -> Result<ChannelInfo, String> {
    let data_dir = state.data_dir.clone();
    let parsed: Value = serde_json::from_str(&json).map_err(|_| {
        "That file is not valid JSON. Choose the client_secret.json file downloaded from \
         Google Cloud Console."
            .to_string()
    })?;
    let inner = parsed
        .get("installed")
        .or_else(|| parsed.get("web"))
        .unwrap_or(&parsed);
    let client_id = inner.get("client_id").and_then(Value::as_str).unwrap_or("");
    let client_secret = inner.get("client_secret").and_then(Value::as_str).unwrap_or("");
    if client_id.is_empty() || client_secret.is_empty() {
        return Err(
            "This does not look like a Google client_secret.json (no client_id/client_secret). \
             In Google Cloud Console create an OAuth client of type \"Desktop app\" and download \
             its JSON."
                .to_string(),
        );
    }
    write_json_atomic(
        &client_secret_path(&data_dir),
        &json!({ "client_id": client_id, "client_secret": client_secret }),
    )?;
    match state.store.channel() {
        Some(info) if info.connected && load_refresh_token(&data_dir).is_some() => Ok(info),
        _ => Ok(ChannelInfo { name: String::new(), handle: String::new(), connected: false }),
    }
}

/// Blocking loopback listener for the OAuth redirect. Runs on a blocking
/// thread (tokio is built without the `net` feature). Waits up to 5 minutes
/// for one `GET /?code=...&state=...` request, ignoring stray requests
/// such as /favicon.ico.
fn wait_for_oauth_code(listener: std::net::TcpListener, expected_state: &str) -> Result<String, String> {
    use std::io::Write as _;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("Sign-in listener failed: {e}"))?;
    let deadline = std::time::Instant::now() + Duration::from_secs(300);
    loop {
        if std::time::Instant::now() > deadline {
            return Err(
                "Timed out waiting for Google sign-in (5 minutes). Click Connect and finish \
                 signing in in your browser."
                    .to_string(),
            );
        }
        let (mut socket, _) = match listener.accept() {
            Ok(pair) => pair,
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(e) => return Err(format!("Sign-in listener failed: {e}")),
        };
        let _ = socket.set_nonblocking(false);
        let _ = socket.set_read_timeout(Some(Duration::from_secs(10)));
        let mut buf = vec![0u8; 8192];
        let n = socket.read(&mut buf).unwrap_or(0);
        let request = String::from_utf8_lossy(&buf[..n]).to_string();
        let first_line = request.lines().next().unwrap_or("");
        if !first_line.starts_with("GET /?") {
            let _ = socket.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
            continue;
        }
        let target = first_line.split_whitespace().nth(1).unwrap_or("");
        let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let mut code: Option<String> = None;
        let mut returned_state: Option<String> = None;
        let mut oauth_error: Option<String> = None;
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                let value = percent_decode_str(v).decode_utf8_lossy().to_string();
                match k {
                    "code" => code = Some(value),
                    "state" => returned_state = Some(value),
                    "error" => oauth_error = Some(value),
                    _ => {}
                }
            }
        }
        let page = if oauth_error.is_some() {
            "<h2>Sign-in was cancelled.</h2><p>You can close this tab and try again in AvroClip Studio.</p>"
        } else {
            "<h2>YouTube connected.</h2><p>You can close this tab and go back to AvroClip Studio.</p>"
        };
        let html = format!(
            "<!doctype html><html><body style=\"font-family:sans-serif;padding:40px\">{page}</body></html>"
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
            html.len()
        );
        let _ = socket.write_all(response.as_bytes());
        let _ = socket.shutdown(std::net::Shutdown::Both);

        if let Some(err) = oauth_error {
            return Err(format!(
                "Google sign-in did not complete ({err}). Please try connecting again."
            ));
        }
        if returned_state.as_deref() != Some(expected_state) {
            return Err(
                "Google sign-in response did not match this request. Please try connecting again."
                    .to_string(),
            );
        }
        return code.ok_or_else(|| {
            "Google did not return a sign-in code. Please try connecting again.".to_string()
        });
    }
}

/// Full OAuth connect: PKCE + loopback redirect, opens the system browser,
/// waits for Google to redirect back, exchanges the code, stores the
/// refresh token, and fetches the channel name/handle.
#[tauri::command]
pub async fn connect_youtube(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ChannelInfo, String> {
    let data_dir = state.data_dir.clone();
    let secret = load_client_secret(&data_dir).ok_or_else(|| {
        "Import your Google client_secret.json first (see the YouTube setup guide).".to_string()
    })?;

    // PKCE verifier: 64 hex chars from two random UUIDs (valid charset,
    // 43-128 chars). Challenge is S256, per RFC 7636.
    let verifier = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let challenge = {
        use base64::Engine as _;
        use sha2::Digest as _;
        base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(sha2::Sha256::digest(verifier.as_bytes()))
    };
    let oauth_state = uuid::Uuid::new_v4().simple().to_string();

    // Loopback listener on an ephemeral port; Google allows any port for
    // 127.0.0.1 redirects with Desktop-app clients.
    let listener = std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Could not start the local sign-in listener: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Could not start the local sign-in listener: {e}"))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}/");

    let auth_url = format!(
        "{OAUTH_AUTH_URL}?client_id={}&redirect_uri={}&response_type=code&scope={}\
         &access_type=offline&prompt=consent&code_challenge={}&code_challenge_method=S256&state={}",
        urlencode(&secret.client_id),
        urlencode(&redirect_uri),
        urlencode(SCOPES),
        urlencode(&challenge),
        urlencode(&oauth_state),
    );

    {
        use tauri_plugin_opener::OpenerExt;
        app.opener()
            .open_url(auth_url, None::<&str>)
            .map_err(|e| format!("Could not open your browser for Google sign-in: {e}"))?;
    }

    let code = tokio::task::spawn_blocking(move || wait_for_oauth_code(listener, &oauth_state))
        .await
        .map_err(|e| format!("Sign-in listener failed: {e}"))??;

    // Exchange the code for tokens.
    let body = format!(
        "code={}&client_id={}&client_secret={}&redirect_uri={}&grant_type=authorization_code&code_verifier={}",
        urlencode(&code),
        urlencode(&secret.client_id),
        urlencode(&secret.client_secret),
        urlencode(&redirect_uri),
        urlencode(&verifier),
    );
    let resp = http_client()
        .post(OAUTH_TOKEN_URL)
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|e| format!("Could not reach Google to finish sign-in. Check your internet connection. ({e})"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(friendly_google_error(status, &text));
    }
    let tokens: Value = serde_json::from_str(&text)
        .map_err(|_| "Google sent an unexpected sign-in response.".to_string())?;
    let refresh = tokens
        .get("refresh_token")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            "Google did not return a refresh token. Remove AvroClip Studio from your Google \
             account's third-party access, then connect again."
                .to_string()
        })?;
    store_refresh_token(&data_dir, refresh)?;
    let access = tokens
        .get("access_token")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    // Fetch channel identity so the UI can show who is connected.
    let channel = api_get_json(&access, &format!("{API_BASE}/channels?part=snippet&mine=true")).await?;
    let item = channel
        .get("items")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .cloned()
        .ok_or_else(|| {
            "This Google account has no YouTube channel yet. Create a channel on youtube.com \
             first, then connect again."
                .to_string()
        })?;
    let snippet = item.get("snippet").cloned().unwrap_or(Value::Null);
    let info = ChannelInfo {
        name: snippet.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
        handle: snippet
            .get("customUrl")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        connected: true,
    };
    state.store.set_channel(Some(info.clone()))?;
    Ok(info)
}

/// Forget the stored refresh token and channel info. The imported client
/// secret is kept so reconnecting is one click.
#[tauri::command]
pub async fn disconnect_youtube(state: State<'_, AppState>) -> Result<(), String> {
    delete_refresh_token(&state.data_dir);
    state.store.set_channel(None)
}

#[tauri::command]
pub async fn get_channel(state: State<'_, AppState>) -> Result<Option<ChannelInfo>, String> {
    Ok(state.store.channel().map(|mut info| {
        // Stored channel info alone does not prove a live connection.
        info.connected = info.connected && load_refresh_token(&state.data_dir).is_some();
        info
    }))
}

#[tauri::command]
pub async fn list_playlists(state: State<'_, AppState>) -> Result<Vec<Playlist>, String> {
    let token = access_token(&state.data_dir).await?;
    let v = api_get_json(
        &token,
        &format!("{API_BASE}/playlists?part=snippet&mine=true&maxResults=50"),
    )
    .await?;
    let mut playlists = Vec::new();
    if let Some(items) = v.get("items").and_then(Value::as_array) {
        for item in items {
            let id = item.get("id").and_then(Value::as_str).unwrap_or("");
            let title = item
                .get("snippet")
                .and_then(|s| s.get("title"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if !id.is_empty() {
                playlists.push(Playlist { id: id.to_string(), title: title.to_string() });
            }
        }
    }
    Ok(playlists)
}

// ---------------------------------------------------------------------------
// Clip lookup (typed, through the Store)
// ---------------------------------------------------------------------------

struct ClipInfo {
    title: String,
    export_path: Option<String>,
    transcript_text: String,
}

fn find_clip(store: &Store, project_id: &str, clip_id: &str) -> Result<ClipInfo, String> {
    let project = store
        .project(project_id)
        .ok_or_else(|| "That project could not be found.".to_string())?;
    let clip = project
        .clips
        .iter()
        .find(|c| c.id == clip_id)
        .ok_or_else(|| "That clip could not be found in the project.".to_string())?;
    // User-edited caption text wins; otherwise the words actually spoken
    // inside this clip's window.
    let transcript_text = if !clip.edit.transcript_text.trim().is_empty() {
        clip.edit.transcript_text.clone()
    } else {
        project
            .transcript
            .iter()
            .filter(|w| w.end_sec >= clip.start_sec && w.start_sec <= clip.end_sec)
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    };
    Ok(ClipInfo {
        title: clip.title.clone(),
        export_path: clip.export_path.clone(),
        transcript_text,
    })
}

// ---------------------------------------------------------------------------
// prepare_publish: honest metadata suggestions from real clip content
// ---------------------------------------------------------------------------

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    match cut.rfind(' ') {
        Some(idx) if idx > max / 2 => cut[..idx].trim_end().to_string(),
        _ => cut.trim_end().to_string(),
    }
}

fn clean_title(raw: &str) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(collapsed.trim_matches(|c| c == '"' || c == '\''), 100)
}

const STOPWORDS: &[&str] = &[
    // English
    "the", "a", "an", "and", "or", "but", "if", "then", "else", "when", "at", "by", "for",
    "with", "about", "against", "between", "into", "through", "during", "before", "after",
    "above", "below", "to", "from", "up", "down", "in", "out", "on", "off", "over", "under",
    "again", "further", "once", "here", "there", "all", "any", "both", "each", "few", "more",
    "most", "other", "some", "such", "no", "nor", "not", "only", "own", "same", "so", "than",
    "too", "very", "can", "will", "just", "should", "now", "i", "you", "he", "she", "it", "we",
    "they", "me", "him", "her", "us", "them", "my", "your", "his", "its", "our", "their", "am",
    "is", "are", "was", "were", "be", "been", "being", "have", "has", "had", "do", "does", "did",
    "this", "that", "these", "those", "what", "which", "who", "whom", "how", "why", "as", "of",
    // Bangla (script)
    "এবং", "আর", "কিন্তু", "যদি", "তাহলে", "যখন", "তখন", "থেকে", "জন্য", "সাথে", "মধ্যে", "উপর",
    "নিচে", "আগে", "পরে", "এই", "ওই", "সেই", "যে", "যা", "কি", "কী", "কে", "কার", "কোথায়",
    "কখন", "কেন", "কেমন", "আমি", "তুমি", "আপনি", "সে", "তারা", "আমরা", "আমার", "তোমার", "তার",
    "হয়", "হয়েছে", "ছিল", "আছে", "নেই", "না", "নয়", "একটি", "একটা", "সব", "কিছু", "অনেক",
    "খুব", "আরো", "আরও", "শুধু", "তো", "ও", "এ", "তে", "র", "এর", "টা", "টি", "গুলো",
    // Bangla (romanised, common in titles)
    "ami", "tumi", "apni", "se", "tara", "amra", "amar", "tomar", "tar", "ebong", "kintu",
    "jodi", "tahole", "jokhon", "tokhon", "theke", "jonno", "sathe", "moddhe", "upor", "age",
    "pore", "ei", "oi", "sei", "je", "ja", "ki", "ke", "kothay", "kokhon", "keno", "kemon",
    "hoy", "hoyeche", "chilo", "ache", "nei", "na", "noy", "ekti", "ekta", "sob", "kichu",
    "onek", "khub", "aro", "shudhu", "to", "o", "e", "te", "er",
];

/// Keyword frequency over title + transcript. Simple and explainable — no
/// invented topics, only words actually spoken/written in the clip.
fn top_keywords(text: &str, limit: usize) -> Vec<String> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut first_seen: HashMap<String, usize> = HashMap::new();
    let mut position = 0usize;
    for raw in text.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
        let word = raw.trim_matches('_').to_lowercase();
        if word.chars().count() < 3 || STOPWORDS.contains(&word.as_str()) {
            continue;
        }
        if word.chars().all(|c| c.is_numeric()) {
            continue;
        }
        first_seen.entry(word.clone()).or_insert(position);
        *counts.entry(word).or_insert(0) += 1;
        position += 1;
    }
    let mut ranked: Vec<(String, usize, usize)> = counts
        .into_iter()
        .map(|(w, n)| {
            let pos = first_seen.get(&w).copied().unwrap_or(usize::MAX);
            (w, n, pos)
        })
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
    ranked.into_iter().take(limit).map(|(w, _, _)| w).collect()
}

fn existing_thumbnails(data_dir: &Path, clip_id: &str) -> Vec<String> {
    (1..=3)
        .map(|n| data_dir.join("thumbs").join(format!("{clip_id}-{n}.jpg")))
        .filter(|p| p.is_file())
        .map(|p| p.to_string_lossy().to_string())
        .collect()
}

#[tauri::command]
pub async fn prepare_publish(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    clip_id: String,
) -> Result<PreparedPublish, String> {
    let _ = &app; // contract symmetry; no events emitted here
    let clip = find_clip(&state.store, &project_id, &clip_id)?;

    let mut title = clean_title(&clip.title);
    if title.is_empty() {
        // Fall back to the first spoken sentence, never invent one.
        let first_sentence = clip
            .transcript_text
            .split(['.', '!', '?', '।', '\n'])
            .next()
            .unwrap_or("")
            .trim();
        title = clean_title(first_sentence);
    }
    if title.is_empty() {
        title = "Untitled clip".to_string();
    }

    let keywords = top_keywords(&format!("{} {}", clip.title, clip.transcript_text), 12);
    let hashtags: Vec<String> = keywords
        .iter()
        .take(5)
        .map(|k| format!("#{}", k.replace('_', "")))
        .collect();
    let tags: Vec<String> = keywords.iter().map(|k| k.replace('_', " ")).collect();

    let mut description = title.clone();
    if !hashtags.is_empty() {
        description.push_str("\n\n");
        description.push_str(&hashtags.join(" "));
    }

    Ok(PreparedPublish {
        title,
        description,
        tags,
        hashtags,
        // Honest: only thumbnails already generated on disk; the UI can call
        // generate_thumbnails to create them.
        thumbnails: existing_thumbnails(&state.data_dir, &clip_id),
    })
}

// ---------------------------------------------------------------------------
// generate_thumbnails: real frames from the exported clip via ffmpeg
// ---------------------------------------------------------------------------

/// Locate a bundled sidecar binary (next to the exe when packaged, under
/// `src-tauri/binaries/` in dev), falling back to PATH. Kept local so this
/// module does not depend on engine.rs internals.
fn sidecar_path(name: &str) -> PathBuf {
    let exe_name = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let triple = if cfg!(windows) {
        "x86_64-pc-windows-msvc"
    } else if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            "aarch64-apple-darwin"
        } else {
            "x86_64-apple-darwin"
        }
    } else {
        "x86_64-unknown-linux-gnu"
    };
    let triple_name = if cfg!(windows) {
        format!("{name}-{triple}.exe")
    } else {
        format!("{name}-{triple}")
    };
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(&exe_name));
            candidates.push(dir.join("binaries").join(&exe_name));
            candidates.push(dir.join("binaries").join(&triple_name));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("src-tauri").join("binaries").join(&triple_name));
        candidates.push(cwd.join("binaries").join(&triple_name));
    }
    for candidate in candidates {
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from(exe_name) // PATH lookup by the OS
}

fn font_path(data_dir: &Path) -> Option<PathBuf> {
    let mut candidates = vec![
        data_dir.join("fonts").join("HindSiliguri.ttf"),
        PathBuf::from("src-tauri/fonts/HindSiliguri.ttf"),
        PathBuf::from("fonts/HindSiliguri.ttf"),
    ];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            // bundle.resources "fonts/*" lands beside the exe on Windows
            // (possibly keeping the fonts/ folder, depending on mapping).
            candidates.push(dir.join("fonts").join("HindSiliguri.ttf"));
            candidates.push(dir.join("HindSiliguri.ttf"));
        }
    }
    if cfg!(windows) {
        candidates.push(PathBuf::from(r"C:\Windows\Fonts\arial.ttf"));
        candidates.push(PathBuf::from(r"C:\Windows\Fonts\segoeui.ttf"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// Parse `Duration: HH:MM:SS.xx` from `ffmpeg -i` stderr (no ffprobe needed).
fn parse_ffmpeg_duration(stderr: &str) -> Option<f64> {
    let marker = "Duration: ";
    let start = stderr.find(marker)? + marker.len();
    let rest = &stderr[start..];
    let stamp: String = rest.chars().take_while(|c| *c != ',').collect();
    let mut parts = stamp.trim().split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + s)
}

fn escape_drawtext(text: &str) -> String {
    // ffmpeg drawtext/filter escaping for the characters that break parsing.
    text.replace('\\', "\\\\")
        .replace(':', "\\:")
        .replace('\'', "\\'")
        .replace('%', "\\%")
        .replace('[', "\\[")
        .replace(']', "\\]")
        .replace(',', "\\,")
        .replace(';', "\\;")
}

#[tauri::command]
pub async fn generate_thumbnails(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    clip_id: String,
    title: String,
) -> Result<Vec<String>, String> {
    let _ = &app; // contract symmetry; no events emitted here
    let data_dir = state.data_dir.clone();
    let clip = find_clip(&state.store, &project_id, &clip_id)?;
    let export = clip
        .export_path
        .filter(|p| Path::new(p).is_file())
        .ok_or_else(|| {
            "Export the clip first, then generate thumbnails from the exported video.".to_string()
        })?;

    let ffmpeg = sidecar_path("ffmpeg");
    let probe = tokio::process::Command::new(&ffmpeg)
        .args(["-hide_banner", "-i", &export])
        .output()
        .await
        .map_err(|e| {
            format!("Could not run ffmpeg to read the clip. Reinstall the app or check the bundled tools. ({e})")
        })?;
    let stderr = String::from_utf8_lossy(&probe.stderr);
    let duration = parse_ffmpeg_duration(&stderr)
        .filter(|d| *d > 0.5)
        .ok_or_else(|| "Could not read the exported clip's duration with ffmpeg.".to_string())?;

    let thumbs_dir = data_dir.join("thumbs");
    std::fs::create_dir_all(&thumbs_dir)
        .map_err(|e| format!("Could not create the thumbnails folder: {e}"))?;

    let short_title = truncate_chars(&clean_title(&title), 42);
    let font = font_path(&data_dir);

    let mut paths = Vec::new();
    for (index, fraction) in [0.25_f64, 0.50, 0.75].iter().enumerate() {
        let at = (duration * fraction).max(0.1);
        let out = thumbs_dir.join(format!("{clip_id}-{}.jpg", index + 1));
        let out_str = out.to_string_lossy().to_string();

        // Try with a title overlay first; if drawtext/font fails, fall back
        // to the plain frame rather than failing the whole action.
        let mut filters: Vec<String> = Vec::new();
        if let (Some(font_file), false) = (&font, short_title.is_empty()) {
            let font_escaped = font_file
                .to_string_lossy()
                .replace('\\', "/")
                .replace(':', "\\:");
            filters.push(format!(
                "scale=720:-2,drawtext=fontfile='{font_escaped}':text='{}':fontsize=44:\
                 fontcolor=white:borderw=3:bordercolor=black@0.85:x=(w-text_w)/2:y=h-text_h-36",
                escape_drawtext(&short_title)
            ));
        }
        filters.push("scale=720:-2".to_string());

        let mut done = false;
        let mut last_error = String::new();
        for filter in &filters {
            let result = tokio::process::Command::new(&ffmpeg)
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-ss",
                    &format!("{at:.2}"),
                    "-i",
                    &export,
                    "-frames:v",
                    "1",
                    "-vf",
                    filter,
                    "-q:v",
                    "3",
                    "-y",
                    &out_str,
                ])
                .output()
                .await;
            match result {
                Ok(output) if output.status.success() && out.is_file() => {
                    done = true;
                    break;
                }
                Ok(output) => {
                    last_error = String::from_utf8_lossy(&output.stderr).trim().to_string();
                }
                Err(e) => last_error = e.to_string(),
            }
        }
        if !done {
            return Err(format!(
                "ffmpeg could not extract a thumbnail frame. {}",
                if last_error.is_empty() {
                    "Check that the exported clip plays correctly.".to_string()
                } else {
                    last_error
                }
            ));
        }
        paths.push(out_str);
    }
    Ok(paths)
}

// ---------------------------------------------------------------------------
// Queue commands + resumable upload engine
// ---------------------------------------------------------------------------

fn emit_progress(app: &AppHandle, queue_id: &str, percent: u32, status: &str, message: &str) {
    let _ = app.emit(
        "upload-progress",
        json!({
            "queueId": queue_id,
            "percent": percent,
            "status": status,
            "message": message,
        }),
    );
}

fn normalise_privacy(privacy: &str) -> String {
    match privacy.to_lowercase().as_str() {
        "public" => "public".to_string(),
        "unlisted" => "unlisted".to_string(),
        _ => "private".to_string(),
    }
}

#[tauri::command]
pub async fn queue_publish(
    app: AppHandle,
    state: State<'_, AppState>,
    items: Vec<PublishItem>,
) -> Result<Vec<QueueItem>, String> {
    if items.is_empty() {
        return Err("Nothing to publish — choose at least one clip.".to_string());
    }

    let mut created: Vec<QueueItem> = Vec::new();
    for item in items {
        let export_path = find_clip(&state.store, &item.project_id, &item.clip_id)
            .ok()
            .and_then(|c| c.export_path)
            .filter(|p| Path::new(p).is_file());
        let file_ok = export_path.is_some();
        let queue_item = QueueItem {
            id: uuid::Uuid::new_v4().to_string(),
            project_id: item.project_id,
            clip_id: item.clip_id,
            title: clean_title(&item.title),
            schedule_at: item.schedule_at.filter(|s| !s.trim().is_empty()),
            status: if file_ok { "queued".to_string() } else { "error".to_string() },
            percent: 0,
            video_id: None,
            error: if file_ok {
                None
            } else {
                Some("Export the clip first, then publish it.".to_string())
            },
            privacy: normalise_privacy(&item.privacy),
            description: item.description,
            tags: item.tags,
            playlist_id: item.playlist_id.filter(|s| !s.trim().is_empty()),
            category_id: if item.category_id.trim().is_empty() {
                DEFAULT_CATEGORY_ID.to_string()
            } else {
                item.category_id
            },
            made_for_kids: item.made_for_kids,
            thumbnail_path: item.thumbnail_path.filter(|s| !s.trim().is_empty()),
            file_path: export_path,
        };
        created.push(state.store.upsert_queue_item(queue_item)?);
    }

    for item in &created {
        if item.status == "queued" {
            spawn_upload(
                app.clone(),
                state.store.clone(),
                state.data_dir.clone(),
                item.id.clone(),
            );
        }
    }
    Ok(created)
}

#[tauri::command]
pub async fn list_queue(state: State<'_, AppState>) -> Result<Vec<QueueItem>, String> {
    Ok(state.store.queue())
}

#[tauri::command]
pub async fn retry_queue_item(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<QueueItem, String> {
    let item = state
        .store
        .queue()
        .into_iter()
        .find(|q| q.id == id)
        .ok_or_else(|| "That queue item no longer exists.".to_string())?;
    if item.status == "uploading" || item.status == "queued" || item.status == "processing" {
        return Err("That upload is already in progress.".to_string());
    }
    let file_ok = item
        .file_path
        .as_deref()
        .map(|p| Path::new(p).is_file())
        .unwrap_or(false);
    if !file_ok {
        let updated = update_queue_item(&state.store, &id, |q| {
            q.status = "error".to_string();
            q.error = Some("Export the clip first, then publish it.".to_string());
        });
        return match updated {
            Some(_) => Err("Export the clip first, then publish it.".to_string()),
            None => Err("That queue item no longer exists.".to_string()),
        };
    }
    let updated = update_queue_item(&state.store, &id, |q| {
        q.status = "queued".to_string();
        q.percent = 0;
        q.video_id = None;
        q.error = None;
    })
    .ok_or_else(|| "That queue item no longer exists.".to_string())?;
    spawn_upload(app, state.store.clone(), state.data_dir.clone(), id);
    Ok(updated)
}

#[tauri::command]
pub async fn cancel_queue_item(
    state: State<'_, AppState>,
    id: String,
) -> Result<QueueItem, String> {
    let item = state
        .store
        .queue()
        .into_iter()
        .find(|q| q.id == id)
        .ok_or_else(|| "That queue item no longer exists.".to_string())?;
    if item.status == "done" {
        return Err("That video is already uploaded; it cannot be cancelled here.".to_string());
    }
    if let Ok(mut registry) = abort_registry().lock() {
        if let Some(handle) = registry.remove(&id) {
            handle.abort();
        }
    }
    update_queue_item(&state.store, &id, |q| {
        if q.status != "done" {
            q.status = "cancelled".to_string();
            q.error = None;
        }
    })
    .ok_or_else(|| "That queue item no longer exists.".to_string())
}

fn spawn_upload(app: AppHandle, store: Arc<Store>, data_dir: PathBuf, queue_id: String) {
    let registry_id = queue_id.clone();
    let handle = tokio::spawn(async move {
        // Sequential uploads: wait for any earlier upload to finish.
        let _permit = upload_lock().lock().await;
        run_upload(&app, &store, &data_dir, &queue_id).await;
        if let Ok(mut registry) = abort_registry().lock() {
            registry.remove(&queue_id);
        }
    });
    if let Ok(mut registry) = abort_registry().lock() {
        registry.insert(registry_id, handle.abort_handle());
    }
}

fn mime_for(path: &str) -> &'static str {
    let lower = path.to_lowercase();
    if lower.ends_with(".mov") {
        "video/quicktime"
    } else if lower.ends_with(".webm") {
        "video/webm"
    } else if lower.ends_with(".mkv") {
        "video/x-matroska"
    } else {
        "video/mp4"
    }
}

/// Metadata body for videos.insert. A future schedule becomes
/// private + publishAt (YouTube flips it public itself at that time, so the
/// PC does not need to be on). Otherwise the chosen privacy applies now.
fn upload_metadata(item: &QueueItem) -> Value {
    let mut status = json!({
        "privacyStatus": normalise_privacy(&item.privacy),
        "selfDeclaredMadeForKids": item.made_for_kids,
    });
    if let Some(schedule) = &item.schedule_at {
        if let Ok(when) = chrono::DateTime::parse_from_rfc3339(schedule) {
            if when > chrono::Utc::now() + chrono::Duration::seconds(60) {
                status["privacyStatus"] = json!("private");
                status["publishAt"] = json!(when
                    .with_timezone(&chrono::Utc)
                    .format("%Y-%m-%dT%H:%M:%SZ")
                    .to_string());
            }
        }
    }
    json!({
        "snippet": {
            "title": if item.title.is_empty() { "Untitled clip".to_string() } else { item.title.clone() },
            "description": item.description,
            "tags": item.tags,
            "categoryId": if item.category_id.is_empty() { DEFAULT_CATEGORY_ID.to_string() } else { item.category_id.clone() },
        },
        "status": status,
    })
}

async fn run_upload(app: &AppHandle, store: &Store, data_dir: &Path, queue_id: &str) {
    let Some(item) = store.queue().into_iter().find(|q| q.id == queue_id) else {
        return;
    };
    if item.status == "cancelled" || item.status == "done" {
        return;
    }
    match upload_one(app, store, data_dir, &item).await {
        Ok((video_id, warnings)) => {
            let _ = store.add_quota(1);
            update_queue_item(store, queue_id, |q| {
                q.status = "done".to_string();
                q.percent = 100;
                q.video_id = Some(video_id.clone());
                // Warnings (thumbnail/playlist) ride in `error` while the
                // status stays "done" so the UI can show them honestly.
                q.error = if warnings.is_empty() {
                    None
                } else {
                    Some(warnings.join(" "))
                };
            });
            emit_progress(app, queue_id, 100, "done", "Upload complete.");
        }
        Err(message) => {
            // Do not overwrite a user cancellation that landed mid-flight.
            let current = store
                .queue()
                .into_iter()
                .find(|q| q.id == queue_id)
                .map(|q| q.status);
            if current.as_deref() == Some("cancelled") {
                emit_progress(app, queue_id, 0, "cancelled", "Upload cancelled.");
                return;
            }
            update_queue_item(store, queue_id, |q| {
                q.status = "error".to_string();
                q.error = Some(message.clone());
            });
            emit_progress(app, queue_id, 0, "error", &message);
        }
    }
}

/// One full upload: resumable session, chunked PUT with 308 resume,
/// then optional thumbnail + playlist. Returns (video_id, warnings).
async fn upload_one(
    app: &AppHandle,
    store: &Store,
    data_dir: &Path,
    item: &QueueItem,
) -> Result<(String, Vec<String>), String> {
    let file_path = item
        .file_path
        .clone()
        .filter(|p| Path::new(p).is_file())
        .ok_or_else(|| "Export the clip first, then publish it.".to_string())?;
    let total = std::fs::metadata(&file_path)
        .map(|m| m.len())
        .map_err(|e| format!("Could not read the exported clip file: {e}"))?;
    if total == 0 {
        return Err("The exported clip file is empty. Export the clip again.".to_string());
    }

    update_queue_item(store, &item.id, |q| {
        q.status = "uploading".to_string();
        q.error = None;
    });
    emit_progress(app, &item.id, 0, "uploading", "Starting upload…");

    let token = access_token(data_dir).await?;
    let client = http_client();

    // 1) Open the resumable session.
    let resp = client
        .post(UPLOAD_URL)
        .bearer_auth(&token)
        .header("X-Upload-Content-Type", mime_for(&file_path))
        .header("X-Upload-Content-Length", total.to_string())
        .header(reqwest::header::CONTENT_TYPE, "application/json; charset=UTF-8")
        .body(upload_metadata(item).to_string())
        .send()
        .await
        .map_err(|e| format!("Could not reach YouTube to start the upload. Check your internet connection. ({e})"))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(friendly_google_error(status, &body));
    }
    let session_uri = resp
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .ok_or_else(|| "YouTube did not return an upload session. Please retry.".to_string())?;

    // 2) PUT the file in chunks, resuming from Google's Range on 308s and
    //    after transient network/5xx failures (query session, then continue).
    let mut file = std::fs::File::open(&file_path)
        .map_err(|e| format!("Could not open the exported clip file: {e}"))?;
    let mut offset: u64 = 0;
    let mut consecutive_failures: u32 = 0;
    let video_id: String = loop {
        let chunk_len = CHUNK_BYTES.min(total - offset);
        let mut buf = vec![0u8; chunk_len as usize];
        file.seek(SeekFrom::Start(offset))
            .map_err(|e| format!("Could not read the exported clip file: {e}"))?;
        file.read_exact(&mut buf)
            .map_err(|e| format!("Could not read the exported clip file: {e}"))?;
        let end = offset + chunk_len - 1;

        let put = client
            .put(&session_uri)
            .header(reqwest::header::CONTENT_LENGTH, chunk_len.to_string())
            .header(
                reqwest::header::CONTENT_RANGE,
                format!("bytes {offset}-{end}/{total}"),
            )
            .body(buf)
            .send()
            .await;

        match put {
            Ok(resp) if resp.status().as_u16() == 308 => {
                // Resume Incomplete: Google tells us how much it has.
                offset = parse_range_end(resp.headers()).map(|n| n + 1).unwrap_or(end + 1);
                consecutive_failures = 0;
                report_progress(app, store, item, offset, total);
                if offset >= total {
                    // All bytes received but no final response yet: query.
                    match query_session(&client, &session_uri, total).await {
                        SessionState::Complete(id) => break id,
                        SessionState::Offset(next) => offset = next,
                        SessionState::Failed(msg) => return Err(msg),
                    }
                }
            }
            Ok(resp) if resp.status().is_success() => {
                let text = resp.text().await.unwrap_or_default();
                let v: Value = serde_json::from_str(&text)
                    .map_err(|_| "Upload finished but YouTube sent an unexpected response.".to_string())?;
                break v
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .ok_or_else(|| "Upload finished but YouTube did not return a video id.".to_string())?;
            }
            Ok(resp) if resp.status().is_server_error() => {
                consecutive_failures += 1;
                if consecutive_failures > 5 {
                    let status = resp.status();
                    let body = resp.text().await.unwrap_or_default();
                    return Err(friendly_google_error(status, &body));
                }
                tokio::time::sleep(Duration::from_secs(2u64.pow(consecutive_failures))).await;
                match query_session(&client, &session_uri, total).await {
                    SessionState::Complete(id) => break id,
                    SessionState::Offset(next) => offset = next,
                    SessionState::Failed(msg) => return Err(msg),
                }
            }
            Ok(resp) => {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                return Err(friendly_google_error(status, &body));
            }
            Err(e) => {
                consecutive_failures += 1;
                if consecutive_failures > 5 {
                    return Err(format!(
                        "Upload kept failing — check your internet connection and retry. ({e})"
                    ));
                }
                tokio::time::sleep(Duration::from_secs(2u64.pow(consecutive_failures))).await;
                match query_session(&client, &session_uri, total).await {
                    SessionState::Complete(id) => break id,
                    SessionState::Offset(next) => offset = next,
                    SessionState::Failed(msg) => return Err(msg),
                }
            }
        }
    };

    // 3) Optional extras. Failures here do not undo a successful upload;
    //    they are reported as warnings on the queue item.
    update_queue_item(store, &item.id, |q| {
        q.status = "processing".to_string();
        q.percent = 100;
    });
    emit_progress(app, &item.id, 100, "processing", "Upload received, finishing up…");

    let mut warnings: Vec<String> = Vec::new();

    if let Some(thumb) = &item.thumbnail_path {
        if Path::new(thumb).is_file() {
            match set_thumbnail(&client, &token, &video_id, thumb).await {
                Ok(()) => {}
                Err(msg) => warnings.push(format!("Video uploaded, but the thumbnail could not be set: {msg}")),
            }
        } else {
            warnings.push("Video uploaded, but the chosen thumbnail file was missing.".to_string());
        }
    }

    if let Some(playlist_id) = &item.playlist_id {
        match add_to_playlist(&client, &token, &video_id, playlist_id).await {
            Ok(()) => {}
            Err(msg) => warnings.push(format!("Video uploaded, but it could not be added to the playlist: {msg}")),
        }
    }

    Ok((video_id, warnings))
}

fn report_progress(app: &AppHandle, store: &Store, item: &QueueItem, offset: u64, total: u64) {
    let percent = if total == 0 {
        0
    } else {
        ((offset as f64 / total as f64 * 100.0) as u32).min(99)
    };
    update_queue_item(store, &item.id, |q| {
        q.percent = percent;
    });
    emit_progress(app, &item.id, percent, "uploading", "Uploading…");
}

fn parse_range_end(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    // Range: bytes=0-1234567
    let value = headers.get(reqwest::header::RANGE)?.to_str().ok()?;
    value.rsplit('-').next()?.trim().parse().ok()
}

enum SessionState {
    Complete(String),
    Offset(u64),
    Failed(String),
}

/// Ask Google how much of a resumable session it has (empty PUT with
/// `Content-Range: bytes */total`).
async fn query_session(client: &reqwest::Client, session_uri: &str, total: u64) -> SessionState {
    let resp = client
        .put(session_uri)
        .header(reqwest::header::CONTENT_LENGTH, "0")
        .header(reqwest::header::CONTENT_RANGE, format!("bytes */{total}"))
        .send()
        .await;
    match resp {
        Ok(resp) if resp.status().as_u16() == 308 => {
            SessionState::Offset(parse_range_end(resp.headers()).map(|n| n + 1).unwrap_or(0))
        }
        Ok(resp) if resp.status().is_success() => {
            let text = resp.text().await.unwrap_or_default();
            match serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v.get("id").and_then(Value::as_str).map(str::to_string))
            {
                Some(id) => SessionState::Complete(id),
                None => SessionState::Failed(
                    "Upload finished but YouTube did not return a video id.".to_string(),
                ),
            }
        }
        Ok(resp) => {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            SessionState::Failed(friendly_google_error(status, &body))
        }
        Err(e) => SessionState::Failed(format!(
            "Lost connection during upload and could not resume. Check your internet and retry. ({e})"
        )),
    }
}

async fn set_thumbnail(
    client: &reqwest::Client,
    token: &str,
    video_id: &str,
    thumbnail_path: &str,
) -> Result<(), String> {
    let bytes = std::fs::read(thumbnail_path)
        .map_err(|e| format!("could not read the thumbnail file ({e})"))?;
    let mime = if thumbnail_path.to_lowercase().ends_with(".png") {
        "image/png"
    } else {
        "image/jpeg"
    };
    let url = format!(
        "https://www.googleapis.com/upload/youtube/v3/thumbnails/set?videoId={}&uploadType=media",
        urlencode(video_id)
    );
    let resp = client
        .post(&url)
        .bearer_auth(token)
        .header(reqwest::header::CONTENT_TYPE, mime)
        .body(bytes)
        .send()
        .await
        .map_err(|e| format!("could not reach YouTube ({e})"))?;
    if resp.status().is_success() {
        Ok(())
    } else {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        Err(friendly_google_error(status, &body))
    }
}

async fn add_to_playlist(
    client: &reqwest::Client,
    token: &str,
    video_id: &str,
    playlist_id: &str,
) -> Result<(), String> {
    let body = json!({
        "snippet": {
            "playlistId": playlist_id,
            "resourceId": { "kind": "youtube#video", "videoId": video_id }
        }
    });
    let resp = client
        .post(&format!("{API_BASE}/playlistItems?part=snippet"))
        .bearer_auth(token)
        .header(reqwest::header::CONTENT_TYPE, "application/json; charset=UTF-8")
        .body(body.to_string())
        .send()
        .await
        .map_err(|e| format!("could not reach YouTube ({e})"))?;
    if resp.status().is_success() {
        Ok(())
    } else {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        Err(friendly_google_error(status, &text))
    }
}
