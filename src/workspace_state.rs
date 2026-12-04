use crate::{
    config::{write_json_atomic, Config},
    language::Language,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};
use uuid::Uuid;

const FLUSH_DELAY: Duration = Duration::from_millis(300);
const VIEWS_FILE: &str = "workspace-views.json";
const SESSION_FILE: &str = "workspace-session.json";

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

#[derive(Default, Deserialize)]
#[serde(default)]
struct StoredSession {
    preferences: Option<AppPreferences>,
    last_project: Option<PathBuf>,
    last_running: BTreeMap<PathBuf, Vec<String>>,
}

#[derive(Serialize)]
struct SessionToWrite<'a> {
    preferences: AppPreferences,
    last_project: Option<&'a Path>,
    last_running: BTreeMap<&'a Path, &'a Vec<String>>,
}

type WorkspaceViews = BTreeMap<String, ViewPair>;

pub struct WorkspaceState {
    profile: PathBuf,
    views: BTreeMap<WorkspaceKey, WorkspaceViews>,
    preferences: AppPreferences,
    last_project: Option<PathBuf>,
    last_running: BTreeMap<WorkspaceKey, Vec<String>>,
    views_changed: bool,
    session_changed: bool,
    next_flush: Option<Instant>,
}

impl WorkspaceState {
    pub fn load(profile: &Path) -> Result<Self, String> {
        let profile = std::path::absolute(profile).map_err(|error| error.to_string())?;
        let views_file = profile.join(VIEWS_FILE);
        let views = match read_optional(&views_file)? {
            Some(bytes) => read_views(&bytes),
            None => BTreeMap::new(),
        };
        let session_file = profile.join(SESSION_FILE);
        let session: StoredSession = match read_optional(&session_file)? {
            Some(bytes) => serde_json::from_slice(&bytes)
                .map_err(|error| format!("{}: {error}", session_file.display()))?,
            None => StoredSession::default(),
        };
        let preferences = session.preferences.unwrap_or_else(|| {
            fs::read(profile.join("sources.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default()
        });
        Ok(Self {
            profile,
            views,
            preferences,
            last_project: session.last_project,
            last_running: session
                .last_running
                .into_iter()
                .map(|(path, keys)| (WorkspaceKey(WorkspaceIdentity::Named(path)), keys))
                .collect(),
            views_changed: false,
            session_changed: false,
            next_flush: None,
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
        if self.views(key, source_key) == pair {
            return;
        }
        self.views
            .entry(key.clone())
            .or_default()
            .insert(source_key.to_owned(), pair);
        if key.named_path().is_some() {
            self.views_changed = true;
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
            self.session_changed = true;
            self.schedule_flush();
        }
    }

    /// Call after Save or Save As finishes writing the project to its new path.
    pub fn copy_workspace(&mut self, from: &WorkspaceKey, to: &WorkspaceKey) {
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
                self.views_changed = true;
                self.schedule_flush();
            }
        }
        self.set_last_running(to, self.last_running(from).to_vec());
    }

    /// A caller can request a wakeup at this deadline and call flush when due.
    /// Switches, hiding the window, and exit can flush regardless of the deadline.
    pub fn next_flush(&self) -> Option<Instant> {
        self.next_flush
    }

    pub fn flush(&mut self) -> Result<(), String> {
        let views = if self.views_changed {
            write_state(&self.profile.join(VIEWS_FILE), &named_records(&self.views))
        } else {
            Ok(())
        };
        let session = if self.session_changed {
            write_state(
                &self.profile.join(SESSION_FILE),
                &SessionToWrite {
                    preferences: self.preferences,
                    last_project: self.last_project(),
                    last_running: named_records(&self.last_running),
                },
            )
        } else {
            Ok(())
        };
        self.views_changed = views.is_err();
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

fn read_views(bytes: &[u8]) -> BTreeMap<WorkspaceKey, WorkspaceViews> {
    let workspaces: BTreeMap<PathBuf, Value> = serde_json::from_slice(bytes).unwrap_or_default();
    workspaces
        .into_iter()
        .filter_map(|(path, value)| {
            let Value::Object(sources) = value else {
                return None;
            };
            let views = sources
                .into_iter()
                .map(|(source, pair)| {
                    let read_pose = |name| {
                        pair.get(name)
                            .and_then(|pose| ViewPose::deserialize(pose).ok())
                            .map(valid_pose)
                            .unwrap_or_default()
                    };
                    (
                        source,
                        ViewPair {
                            browser: read_pose("browser"),
                            stream: read_pose("stream"),
                        },
                    )
                })
                .collect();
            Some((WorkspaceKey(WorkspaceIdentity::Named(path)), views))
        })
        .collect()
}
