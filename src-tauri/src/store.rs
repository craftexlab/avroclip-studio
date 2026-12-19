//! JSON-file persistence in the app data directory.
//!
//! Files: `projects.json`, `settings.json`, `templates-custom.json`,
//! `queue.json`, `channel.json`, `quota.json`. Every write is atomic
//! (write to `*.json.tmp`, then rename over the target) so a crash or
//! power cut mid-write cannot corrupt the previous good file. A single
//! `Mutex` guards all in-memory state; methods are synchronous and clone
//! data out, so callers never hold the lock across an `.await`.
//!
//! JSON (not SQLite) is deliberate: the data set is small (projects hold
//! transcripts, but even hundreds of projects stay a few MB), and a plain
//! file is easy for the user/support to inspect or back up.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::models::{ChannelInfo, Project, QueueItem, Settings, Template};

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Quota {
    /// Local date (YYYY-MM-DD) the counter belongs to.
    date: String,
    used: u32,
}

struct Inner {
    projects: Vec<Project>,
    settings: Settings,
    custom_templates: Vec<Template>,
    queue: Vec<QueueItem>,
    channel: Option<ChannelInfo>,
    quota: Quota,
}

pub struct Store {
    dir: PathBuf,
    inner: Mutex<Inner>,
}

impl Store {
    /// Load (or initialise) the store rooted at `dir`. Missing or corrupt
    /// files fall back to defaults instead of failing app start; a corrupt
    /// file is renamed to `*.json.bak` first so nothing is silently lost.
    pub fn load(dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&dir);
        let inner = Inner {
            projects: read_json(&dir.join("projects.json")).unwrap_or_default(),
            settings: read_json(&dir.join("settings.json")).unwrap_or_default(),
            custom_templates: read_json(&dir.join("templates-custom.json")).unwrap_or_default(),
            queue: read_json(&dir.join("queue.json")).unwrap_or_default(),
            channel: read_json(&dir.join("channel.json")).unwrap_or_default(),
            quota: read_json(&dir.join("quota.json")).unwrap_or_default(),
        };
        Self {
            dir,
            inner: Mutex::new(inner),
        }
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    // ---- projects -------------------------------------------------------

    pub(crate) fn projects(&self) -> Vec<Project> {
        self.lock().projects.clone()
    }

    pub(crate) fn project(&self, id: &str) -> Option<Project> {
        self.lock().projects.iter().find(|p| p.id == id).cloned()
    }

    /// Insert or replace a project and persist. Returns the stored copy.
    pub(crate) fn upsert_project(&self, project: Project) -> Result<Project, String> {
        let mut inner = self.lock();
        match inner.projects.iter_mut().find(|p| p.id == project.id) {
            Some(existing) => *existing = project.clone(),
            None => inner.projects.insert(0, project.clone()),
        }
        write_json(&self.dir.join("projects.json"), &inner.projects)?;
        Ok(project)
    }

    pub(crate) fn delete_project(&self, id: &str) -> Result<bool, String> {
        let mut inner = self.lock();
        let before = inner.projects.len();
        inner.projects.retain(|p| p.id != id);
        if inner.projects.len() == before {
            return Ok(false);
        }
        write_json(&self.dir.join("projects.json"), &inner.projects)?;
        Ok(true)
    }

    /// Mutate one project in place and persist. The closure runs under the
    /// lock, so keep it fast and non-blocking.
    pub(crate) fn update_project<F>(&self, id: &str, f: F) -> Result<Project, String>
    where
        F: FnOnce(&mut Project),
    {
        let mut inner = self.lock();
        let project = inner
            .projects
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| format!("Project not found: {id}"))?;
        f(project);
        let snapshot = project.clone();
        write_json(&self.dir.join("projects.json"), &inner.projects)?;
        Ok(snapshot)
    }

    // ---- settings -------------------------------------------------------

    pub(crate) fn settings(&self) -> Settings {
        self.lock().settings.clone()
    }

    pub(crate) fn set_settings(&self, settings: Settings) -> Result<Settings, String> {
        let mut inner = self.lock();
        inner.settings = settings.clone();
        write_json(&self.dir.join("settings.json"), &inner.settings)?;
        Ok(settings)
    }

    // ---- custom templates ----------------------------------------------

    pub(crate) fn custom_templates(&self) -> Vec<Template> {
        self.lock().custom_templates.clone()
    }

    pub(crate) fn upsert_custom_template(&self, template: Template) -> Result<Template, String> {
        let mut inner = self.lock();
        match inner.custom_templates.iter_mut().find(|t| t.id == template.id) {
            Some(existing) => *existing = template.clone(),
            None => inner.custom_templates.push(template.clone()),
        }
        write_json(
            &self.dir.join("templates-custom.json"),
            &inner.custom_templates,
        )?;
        Ok(template)
    }

    pub(crate) fn delete_custom_template(&self, id: &str) -> Result<bool, String> {
        let mut inner = self.lock();
        let before = inner.custom_templates.len();
        inner.custom_templates.retain(|t| t.id != id);
        if inner.custom_templates.len() == before {
            return Ok(false);
        }
        write_json(
            &self.dir.join("templates-custom.json"),
            &inner.custom_templates,
        )?;
        Ok(true)
    }

    // ---- publish queue / channel / quota (used by publish.rs) ----------

    pub(crate) fn queue(&self) -> Vec<QueueItem> {
        self.lock().queue.clone()
    }

    pub(crate) fn upsert_queue_item(&self, item: QueueItem) -> Result<QueueItem, String> {
        let mut inner = self.lock();
        match inner.queue.iter_mut().find(|q| q.id == item.id) {
            Some(existing) => *existing = item.clone(),
            None => inner.queue.push(item.clone()),
        }
        write_json(&self.dir.join("queue.json"), &inner.queue)?;
        Ok(item)
    }

    pub(crate) fn delete_queue_item(&self, id: &str) -> Result<bool, String> {
        let mut inner = self.lock();
        let before = inner.queue.len();
        inner.queue.retain(|q| q.id != id);
        if inner.queue.len() == before {
            return Ok(false);
        }
        write_json(&self.dir.join("queue.json"), &inner.queue)?;
        Ok(true)
    }

    pub(crate) fn channel(&self) -> Option<ChannelInfo> {
        self.lock().channel.clone()
    }

    pub(crate) fn set_channel(&self, channel: Option<ChannelInfo>) -> Result<(), String> {
        let mut inner = self.lock();
        inner.channel = channel;
        write_json(&self.dir.join("channel.json"), &inner.channel)
    }

    /// YouTube API quota units used today (local date). Resets on a new day.
    pub(crate) fn quota_used_today(&self) -> u32 {
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let inner = self.lock();
        if inner.quota.date == today {
            inner.quota.used
        } else {
            0
        }
    }

    pub(crate) fn add_quota(&self, units: u32) -> Result<u32, String> {
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let mut inner = self.lock();
        if inner.quota.date != today {
            inner.quota = Quota {
                date: today,
                used: 0,
            };
        }
        inner.quota.used = inner.quota.used.saturating_add(units);
        let used = inner.quota.used;
        write_json(&self.dir.join("quota.json"), &inner.quota)?;
        Ok(used)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        // A poisoned lock means another thread panicked while holding it;
        // the data is plain JSON-able structs, so recovering is safe here.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let raw = fs::read_to_string(path).ok()?;
    match serde_json::from_str::<T>(&raw) {
        Ok(value) => Some(value),
        Err(_) => {
            // Keep the broken file for inspection instead of overwriting it.
            let bak = path.with_extension("json.bak");
            let _ = fs::rename(path, bak);
            None
        }
    }
}

/// Atomic write: serialise to a sibling temp file, fsync-ish flush, rename.
fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let raw = serde_json::to_string_pretty(value)
        .map_err(|e| format!("Could not serialise {}: {e}", path.display()))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, raw).map_err(|e| format!("Could not write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("Could not save {}: {e}", path.display()))?;
    Ok(())
}
