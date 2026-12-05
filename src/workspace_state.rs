use crate::{
    config::{write_json_atomic, Config},
    language::Language,
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};
use uuid::Uuid;

const FLUSH_DELAY: Duration = Duration::from_millis(300);
pub(crate) const VIEWS_FILE: &str = "workspace-views.json";
pub(crate) const SESSION_FILE: &str = "workspace-session.json";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewPose {
    pub center_uv: [f32; 2],
    pub zoom_over_fit: f32,
}

impl Default for ViewPose {
    fn default() -> Self {
        Self {
            center_uv: [0.5, 0.5],
            zoom_over_fit: 1.0,
        }
    }
}

impl ViewPose {
    fn valid(self) -> bool {
        self.center_uv.iter().all(|coord| coord.is_finite())
            && self.zoom_over_fit.is_finite()
            && self.zoom_over_fit > 0.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ViewPair {
    pub browser: ViewPose,
    pub stream: ViewPose,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct WorkspaceKey(WorkspaceIdentity);

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum WorkspaceIdentity {
    Named(PathBuf),
    Temporary(Uuid),
}

impl WorkspaceKey {
    pub fn for_path(path: &Path) -> Result<Self, String> {
        let path = std::path::absolute(path).map_err(|error| error.to_string())?;
        let resolved = path.ancestors().find_map(|ancestor| {
            let canonical = fs::canonicalize(ancestor).ok()?;
            let suffix = path.strip_prefix(ancestor).ok()?;
            if suffix.as_os_str().is_empty() {
                Some(canonical)
            } else {
                Some(canonical.join(suffix))
            }
        });
        let normalized =
            resolved
                .unwrap_or(path)
                .components()
                .fold(PathBuf::new(), |mut path, component| {
                    match component {
                        Component::ParentDir => {
                            path.pop();
                        }
                        Component::CurDir => {}
                        _ => path.push(component.as_os_str()),
                    }
                    path
                });
        Ok(Self(WorkspaceIdentity::Named(normalized)))
    }

    pub fn temporary() -> Self {
        Self(WorkspaceIdentity::Temporary(Uuid::new_v4()))
    }

    fn named_path(&self) -> Option<&Path> {
        match &self.0 {
            WorkspaceIdentity::Named(path) => Some(path),
            WorkspaceIdentity::Temporary(_) => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppPreferences {
    pub autostart: bool,
    pub energy_saving: bool,
    pub dark: bool,
    pub language: Language,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self::from(&Config::default())
    }
}

impl From<&Config> for AppPreferences {
    fn from(config: &Config) -> Self {
        Self {
            autostart: config.autostart,
            energy_saving: config.energy_saving,
            dark: config.dark,
            language: config.language,
        }
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct StoredSession {
    preferences: Option<AppPreferences>,
    last_project: Option<PathBuf>,
    last_running: BTreeMap<PathBuf, Vec<String>>,
}

fn read_session(file: &Path) -> Result<StoredSession, String> {
    match read_optional(file)? {
        Some(bytes) => {
            serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", file.display()))
        }
        None => Ok(StoredSession::default()),
    }
}

type WorkspaceViews = BTreeMap<String, ViewPair>;
type ViewRecords = BTreeMap<WorkspaceKey, WorkspaceViews>;

enum PendingViewUpdate {
    Set(WorkspaceKey, String, ViewPair),
    Copy(WorkspaceKey, WorkspaceKey),
    Replace(WorkspaceKey, WorkspaceViews),
}

pub struct WorkspaceState {
    profile: PathBuf,
    views: ViewRecords,
    pending_view_updates: Vec<PendingViewUpdate>,
    reload_views: bool,
    saved_preferences: AppPreferences,
    changed_running: BTreeSet<WorkspaceKey>,
    recent_changed: bool,
    preferences: AppPreferences,
    last_project: Option<PathBuf>,
    last_running: BTreeMap<WorkspaceKey, Vec<String>>,
    session_changed: bool,
    next_flush: Option<Instant>,
}

impl WorkspaceState {
    pub fn load(profile: &Path) -> Result<Self, String> {
        let profile = std::path::absolute(profile).map_err(|error| error.to_string())?;
        let (views, reload_views, next_flush) = match read_views(&profile.join(VIEWS_FILE)) {
            Ok(views) => (views, false, None),
            Err(_) => (BTreeMap::new(), true, Some(Instant::now() + FLUSH_DELAY)),
        };
        let session_file = profile.join(SESSION_FILE);
        let session = read_session(&session_file)?;
        let preferences = session.preferences.unwrap_or_else(|| {
            fs::read(profile.join("sources.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default()
        });
        Ok(Self {
            profile,
            views,
            pending_view_updates: Vec::new(),
            reload_views,
            saved_preferences: preferences,
            changed_running: BTreeSet::new(),
            recent_changed: false,
            preferences,
            last_project: session.last_project,
            last_running: session
                .last_running
                .into_iter()
                .map(|(path, keys)| (WorkspaceKey(WorkspaceIdentity::Named(path)), keys))
                .collect(),
            session_changed: false,
            next_flush,
        })
    }

    pub fn views(&self, key: &WorkspaceKey, source_key: &str) -> ViewPair {
        self.views
            .get(key)
            .and_then(|project| project.get(source_key))
            .copied()
            .unwrap_or_default()
    }

    pub fn set_views(&mut self, key: &WorkspaceKey, source_key: &str, pair: ViewPair) {
        let pair = ViewPair {
            browser: valid_pose(pair.browser),
            stream: valid_pose(pair.stream),
        };
        if key.named_path().is_some() && (self.reload_views || self.views(key, source_key) != pair)
        {
            let updates = &mut self.pending_view_updates;
            // Keep the explicit edit since the original pose is unavailable.
            match updates.last_mut() {
                Some(PendingViewUpdate::Set(last_key, last_source, last_pair))
                    if last_key == key && last_source == source_key =>
                {
                    *last_pair = pair;
                }
                _ => updates.push(PendingViewUpdate::Set(
                    key.clone(),
                    source_key.to_owned(),
                    pair,
                )),
            }
        }
        self.store_views(key, source_key, pair);
    }

    fn store_views(&mut self, key: &WorkspaceKey, source_key: &str, pair: ViewPair) {
        if self.views(key, source_key) == pair {
            return;
        }
        self.views
            .entry(key.clone())
            .or_default()
            .insert(source_key.to_owned(), pair);
        if key.named_path().is_some() {
            self.schedule_flush();
        }
    }

    pub fn preferences(&self) -> AppPreferences {
        self.preferences
    }

    pub fn set_preferences(&mut self, preferences: AppPreferences) {
        if self.preferences != preferences {
            self.preferences = preferences;
            self.session_changed = true;
            self.schedule_flush();
        }
    }

    pub fn last_project(&self) -> Option<&Path> {
        self.last_project.as_deref()
    }

    /// Remember the file selected by the user after a successful open or save.
    pub fn set_last_project(&mut self, path: &Path) -> Result<(), String> {
        let path = std::path::absolute(path).map_err(|error| error.to_string())?;
        if self.last_project() != Some(&path) {
            self.last_project = Some(path);
            self.recent_changed = true;
            self.session_changed = true;
            self.schedule_flush();
        }
        Ok(())
    }

    pub fn last_running(&self, key: &WorkspaceKey) -> &[String] {
        self.last_running.get(key).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn set_last_running(&mut self, key: &WorkspaceKey, mut source_keys: Vec<String>) {
        source_keys.sort_unstable();
        source_keys.dedup();
        if self.last_running(key) == source_keys {
            return;
        }
        if source_keys.is_empty() {
            self.last_running.remove(key);
        } else {
            self.last_running.insert(key.clone(), source_keys);
        }
        if key.named_path().is_some() {
            self.changed_running.insert(key.clone());
            self.session_changed = true;
            self.schedule_flush();
        }
    }

    /// Call after Save or Save As finishes writing the project to its new path.
    pub fn copy_workspace(&mut self, from: &WorkspaceKey, to: &WorkspaceKey) {
        if from == to {
            return;
        }
        if to.named_path().is_some() {
            self.pending_view_updates
                .push(if from.named_path().is_some() {
                    PendingViewUpdate::Copy(from.clone(), to.clone())
                } else {
                    PendingViewUpdate::Replace(
                        to.clone(),
                        self.views.get(from).cloned().unwrap_or_default(),
                    )
                });
            self.schedule_flush();
        }
        self.copy_views(from, to);
        self.set_last_running(to, self.last_running(from).to_vec());
    }

    fn copy_views(&mut self, from: &WorkspaceKey, to: &WorkspaceKey) {
        let views = self.views.get(from);
        if views != self.views.get(to) {
            match views.cloned() {
                Some(views) => {
                    self.views.insert(to.clone(), views);
                }
                None => {
                    self.views.remove(to);
                }
            }
            if to.named_path().is_some() {
                self.schedule_flush();
            }
        }
    }

    /// A caller can request a wakeup at this deadline and call flush when due.
    /// Switches, hiding the window, and exit can flush regardless of the deadline.
    pub fn next_flush(&self) -> Option<Instant> {
        self.next_flush
    }

    pub fn flush(&mut self) -> Result<(), String> {
        if !self.session_changed && self.pending_view_updates.is_empty() && !self.reload_views {
            return Ok(());
        }
        let _lock = crate::config::write_lock(&self.profile.join("workspace.lock"))
            .inspect_err(|_| self.schedule_flush())?;
        let views = self.flush_views();
        let session = if self.session_changed {
            self.flush_session()
        } else {
            Ok(())
        };
        self.session_changed = session.is_err();
        self.next_flush = None;

        let errors: Vec<_> = [views, session]
            .into_iter()
            .filter_map(Result::err)
            .collect();
        if errors.is_empty() {
            Ok(())
        } else {
            self.schedule_flush();
            Err(errors.join("\n"))
        }
    }

    fn flush_session(&mut self) -> Result<(), String> {
        let file = self.profile.join(SESSION_FILE);
        let mut disk = read_session(&file)?;
        let prefs = disk.preferences.get_or_insert(self.saved_preferences);
        if self.preferences.autostart != self.saved_preferences.autostart {
            prefs.autostart = self.preferences.autostart;
        }
        if self.preferences.dark != self.saved_preferences.dark {
            prefs.dark = self.preferences.dark;
        }
        if self.preferences.energy_saving != self.saved_preferences.energy_saving {
            prefs.energy_saving = self.preferences.energy_saving;
        }
        if self.preferences.language != self.saved_preferences.language {
            prefs.language = self.preferences.language;
        }
        if self.recent_changed {
            disk.last_project.clone_from(&self.last_project);
        }
        for key in &self.changed_running {
            if let Some(path) = key.named_path() {
                if let Some(value) = self.last_running.get(key) {
                    disk.last_running.insert(path.into(), value.clone());
                } else {
                    disk.last_running.remove(path);
                }
            }
        }
        write_state(&file, &disk)?;
        self.saved_preferences = self.preferences;
        self.changed_running.clear();
        self.recent_changed = false;
        Ok(())
    }

    fn flush_views(&mut self) -> Result<(), String> {
        if !self.reload_views && self.pending_view_updates.is_empty() {
            return Ok(());
        }
        let file = self.profile.join(VIEWS_FILE);
        let mut disk = read_views(&file)?;
        for update in &self.pending_view_updates {
            match update {
                PendingViewUpdate::Set(key, source, pair) => {
                    disk.entry(key.clone())
                        .or_default()
                        .insert(source.clone(), *pair);
                }
                PendingViewUpdate::Copy(from, to) => {
                    if let Some(values) = disk.get(from).cloned() {
                        disk.insert(to.clone(), values);
                    } else {
                        disk.remove(to);
                    }
                }
                PendingViewUpdate::Replace(key, values) => {
                    disk.insert(key.clone(), values.clone());
                }
            }
        }
        if !self.pending_view_updates.is_empty() {
            write_state(&file, &named_records(&disk))?;
        }
        self.views.retain(|key, _| key.named_path().is_none());
        self.views.append(&mut disk);
        self.reload_views = false;
        self.pending_view_updates.clear();
        Ok(())
    }

    fn schedule_flush(&mut self) {
        self.next_flush = Some(Instant::now() + FLUSH_DELAY);
    }
}

fn named_records<T>(records: &BTreeMap<WorkspaceKey, T>) -> BTreeMap<&Path, &T> {
    records
        .iter()
        .filter_map(|(key, value)| key.named_path().map(|path| (path, value)))
        .collect()
}

fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

fn write_state(path: &Path, value: &impl Serialize) -> Result<(), String> {
    write_json_atomic(path, value).map_err(|error| format!("{}: {error}", path.display()))
}

fn valid_pose(pose: ViewPose) -> ViewPose {
    if pose.valid() {
        pose
    } else {
        ViewPose::default()
    }
}

fn read_views(file: &Path) -> Result<ViewRecords, String> {
    #[derive(Deserialize)]
    struct StoredPair<'a> {
        #[serde(borrow)]
        browser: Option<&'a RawValue>,
        #[serde(borrow)]
        stream: Option<&'a RawValue>,
    }

    let Some(bytes) = read_optional(file)? else {
        return Ok(BTreeMap::new());
    };
    // Defer number conversion until each pose is parsed on its own.
    let workspaces: BTreeMap<PathBuf, &RawValue> =
        serde_json::from_slice(&bytes).map_err(|error| format!("{}: {error}", file.display()))?;
    Ok(workspaces
        .into_iter()
        .filter_map(|(path, value)| {
            let sources: BTreeMap<String, &RawValue> = serde_json::from_str(value.get()).ok()?;
            let views = sources
                .into_iter()
                .filter_map(|(source, pair)| {
                    let pair: StoredPair<'_> = serde_json::from_str(pair.get()).ok()?;
                    let read_pose = |pose: Option<&RawValue>| {
                        pose.and_then(|pose| serde_json::from_str(pose.get()).ok())
                            .map(valid_pose)
                            .unwrap_or_default()
                    };
                    Some((
                        source,
                        ViewPair {
                            browser: read_pose(pair.browser),
                            stream: read_pose(pair.stream),
                        },
                    ))
                })
                .collect();
            Some((WorkspaceKey(WorkspaceIdentity::Named(path)), views))
        })
        .collect())
}
