use crate::{
    config::{write_bytes_atomic, write_lock, Config},
    output_geometry::Size,
    source::{Canvas, Source, SourceFields},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};
use url::Url;

const VERSION: u32 = 1;

#[derive(Clone, PartialEq)]
pub struct ProjectDoc {
    pub sources: Vec<Source>,
    pub defaults: Canvas,
    pub transparent: bool,
    base_dir: PathBuf,
}

impl ProjectDoc {
    pub fn new_unnamed() -> Result<Self, String> {
        Self::new_in(&std::env::current_dir().map_err(|e| e.to_string())?)
    }

    pub fn new_in(base_dir: &Path) -> Result<Self, String> {
        Ok(Self {
            sources: Vec::new(),
            defaults: Canvas::default(),
            transparent: true,
            base_dir: absolute(base_dir)?,
        })
    }

    pub fn add(&mut self, address: &str, canvas: Canvas) -> u64 {
        let source = self.source_candidate(address, canvas);
        crate::config::insert_source(&mut self.sources, source)
    }

    pub fn duplicate(&mut self, id: u64) -> Option<u64> {
        let mut source = self.sources.iter().find(|s| s.id == id)?.clone();
        source.key = uuid::Uuid::new_v4().to_string();
        Some(crate::config::insert_source(&mut self.sources, source))
    }

    pub fn source_candidate(&self, address: &str, canvas: Canvas) -> Source {
        Source::new_in(0, address, canvas, &self.base_dir)
    }

    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }

    /// Compare the saved fields of documents in the same project. The resolution
    /// directory and runtime source IDs can change without editing the file.
    pub fn same_content_as(&self, saved: &Self) -> bool {
        self.defaults == saved.defaults
            && self.transparent == saved.transparent
            && self.sources.len() == saved.sources.len()
            && self
                .sources
                .iter()
                .zip(&saved.sources)
                .all(|(source, saved)| {
                    source.key == saved.key
                        && source.address == saved.address
                        && source.label == saved.label
                        && source.name == saved.name
                        && source.css == saved.css
                        && source.canvas == saved.canvas
                        && source.stream_size == saved.stream_size
                        && source.sizes_linked == saved.sizes_linked
                })
    }

    /// Use the same transformation for the file on disk and the live document after Save As.
    pub fn rebased_to(&self, directory: &Path) -> Result<Self, String> {
        let mut rewritten = self.clone();
        rewritten.base_dir = absolute(directory)?;
        for source in &mut rewritten.sources {
            rebase_source(source, &self.base_dir, &rewritten.base_dir)?;
        }
        Ok(rewritten)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct MissingAsset {
    pub source_key: String,
    pub label: String,
    pub path: PathBuf,
}

pub(crate) const CONFLICT: &str =
    "This project changed on disk. Use Save project as to keep a copy or confirm replacement.";
const SAVE_LOCK: &str = ".url2spout-save.lock";

fn revision(bytes: &[u8]) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut h = DefaultHasher::new();
    h.write(bytes);
    h.finish()
}

pub struct PreparedProject {
    pub(crate) revision: Option<u64>,
    pub doc: ProjectDoc,
    pub missing_assets: Vec<MissingAsset>,
}

pub struct ProjectStore;

impl ProjectStore {
    pub fn read(path: &Path) -> Result<PreparedProject, String> {
        #[derive(Deserialize)]
        struct Header {
            version: u32,
        }
        let path = absolute(path)?;
        let bytes = fs::read(&path).map_err(|e| e.to_string())?;
        let header: Header = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if header.version != VERSION {
            return Err(format!("Unsupported project version {}.", header.version));
        }
        let file: ProjectFile = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let base_dir = project_directory(&path)?.to_owned();
        let sources = file
            .sources
            .into_iter()
            .enumerate()
            .map(|(i, mut entry)| {
                entry.0.id = i as u64 + 1;
                entry.0.base_dir = Some(base_dir.clone());
                entry.0
            })
            .collect();
        let mut prepared = prepare(ProjectDoc {
            sources,
            defaults: file.defaults,
            transparent: file.transparent,
            base_dir,
        })?;
        prepared.revision = Some(revision(&bytes));
        Ok(prepared)
    }

    pub fn import_legacy(path: &Path) -> Result<PreparedProject, String> {
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        // Startup settings can fill missing fields from defaults. An explicit
        // import will replace a live project, so require the legacy file shape.
        #[derive(Deserialize)]
        struct LegacyHeader {
            #[serde(rename = "sources")]
            _sources: Vec<serde::de::IgnoredAny>,
        }
        serde_json::from_slice::<LegacyHeader>(&bytes)
            .map_err(|e| format!("Invalid import: expected a legacy sources array ({e})."))?;
        let legacy = Config::decode(&bytes)?;
        // The legacy application resolved relative paths against its process directory.
        let mut doc = ProjectDoc::new_unnamed()?;
        doc.defaults = legacy.defaults;
        doc.transparent = legacy.transparent;
        doc.sources = legacy.sources;
        for (i, source) in doc.sources.iter_mut().enumerate() {
            let old_url = source.resolved_url()?;
            if source.resolve_in(Some(&doc.base_dir)).ok().as_ref() != Some(&old_url) {
                source.address = old_url.into();
            }
            source.id = i as u64 + 1;
            source.base_dir = Some(doc.base_dir.clone());
        }
        prepare(doc)
    }

    pub fn write(doc: &ProjectDoc, from_dir: &Path, path: &Path) -> Result<(), String> {
        Self::write_checked(doc, from_dir, path, None).map(|_| ())
    }

    pub(crate) fn write_checked(
        doc: &ProjectDoc,
        from_dir: &Path,
        path: &Path,
        expected: Option<u64>,
    ) -> Result<u64, String> {
        let path = absolute(path)?;
        let from_dir = absolute(from_dir)?;
        let to_dir = project_directory(&path)?;
        validate_structure(doc)?;
        let sources = doc
            .sources
            .iter()
            .cloned()
            .map(|mut source| {
                rebase_source(&mut source, &from_dir, to_dir)?;
                Ok(StoredSource(source))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let bytes = serde_json::to_vec_pretty(&ProjectFile {
            version: VERSION,
            sources,
            defaults: doc.defaults,
            transparent: doc.transparent,
        })
        .map_err(|e| e.to_string())?;
        if path
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case(SAVE_LOCK))
        {
            return Err("Choose another project file.".into());
        }
        let _lock = write_lock(&to_dir.join(SAVE_LOCK))?;
        if let Some(expected) = expected {
            match fs::read(&path) {
                Ok(current) if revision(&current) == expected => {}
                Ok(_) => return Err(CONFLICT.into()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(CONFLICT.into()),
                Err(e) => return Err(e.to_string()),
            }
        }
        write_bytes_atomic(&path, &bytes)?;
        Ok(revision(&bytes))
    }
}

#[derive(Deserialize, Serialize)]
struct ProjectFile {
    version: u32,
    sources: Vec<StoredSource>,
    defaults: Canvas,
    transparent: bool,
}

#[derive(Serialize)]
#[serde(transparent)]
struct StoredSource(#[serde(with = "ProjectSource")] Source);

impl<'de> Deserialize<'de> for StoredSource {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        SourceFields::deserialize(deserializer)?
            .into_source(0)
            .map(Self)
            .map_err(serde::de::Error::custom)
    }
}

#[derive(Serialize)]
#[serde(remote = "Source")]
struct ProjectSource {
    #[serde(skip)]
    id: u64,
    key: String,
    address: String,
    label: String,
    name: String,
    css: String,
    canvas: Canvas,
    stream_size: Size,
    sizes_linked: bool,
    #[serde(skip)]
    base_dir: Option<PathBuf>,
}

fn validate_structure(doc: &ProjectDoc) -> Result<(), String> {
    doc.defaults.viewport()?;
    let mut keys = HashSet::new();
    for source in &doc.sources {
        if source.key.trim().is_empty() {
            return Err("Missing source identity in project.".into());
        }
        if !keys.insert(&source.key) {
            return Err("Duplicate source identity in project.".into());
        }
        source.validate_properties()?;
    }
    Ok(())
}

fn prepare(doc: ProjectDoc) -> Result<PreparedProject, String> {
    validate_structure(&doc)?;
    let paths = doc
        .sources
        .iter()
        .map(|source| Source::local_path(&source.resolved_url()?))
        .collect::<Result<Vec<_>, String>>()?;
    let missing_assets = doc
        .sources
        .iter()
        .zip(paths)
        .filter_map(|(source, path)| {
            path.filter(|path| !path.is_file())
                .map(|path| MissingAsset {
                    source_key: source.key.clone(),
                    label: source.label.clone(),
                    path,
                })
        })
        .collect();
    Ok(PreparedProject {
        revision: None,
        doc,
        missing_assets,
    })
}

fn absolute(path: &Path) -> Result<PathBuf, String> {
    std::path::absolute(path).map_err(|e| e.to_string())
}

fn project_directory(path: &Path) -> Result<&Path, String> {
    path.parent()
        .ok_or_else(|| "Missing project directory.".into())
}

/// Move a source, draft, or history entry between resolution directories without moving its HTML.
pub fn rebase_source(source: &mut Source, from_dir: &Path, to_dir: &Path) -> Result<(), String> {
    let url = source.resolve_in(Some(from_dir))?;
    if let Some(path) = Source::local_path(&url)? {
        let address = source
            .address
            .trim()
            .strip_prefix("file:")
            .unwrap_or(source.address.trim());
        let relative = ["./", "../", r".\", r"..\"]
            .iter()
            .any(|p| address.starts_with(p));
        let unchanged = relative && source.resolve_in(Some(to_dir)).ok().as_ref() == Some(&url);
        if !unchanged {
            source.address =
                relative_file_address(&url, &path, to_dir).unwrap_or_else(|| url.into());
        }
    }
    source.base_dir = Some(to_dir.to_owned());
    Ok(())
}

fn relative_file_address(url: &Url, path: &Path, directory: &Path) -> Option<String> {
    let base = Url::from_directory_path(directory).ok()?;
    // Round-trip the base to normalize verbatim prefixes and UNC host casing the same way as the asset.
    if !same_volume(path, &base.to_file_path().ok()?) {
        return None;
    }
    let relative = base.make_relative(url)?;
    let reference = if relative.starts_with("../") {
        relative
    } else {
        format!("./{relative}")
    };
    // URL references encode filenames and retain query/fragment independently of filesystem paths.
    (base.join(&reference).ok().as_ref() == Some(url)).then(|| format!("file:{reference}"))
}

#[cfg(windows)]
fn same_volume(left: &Path, right: &Path) -> bool {
    use std::path::{Component, Prefix};

    let (Some(Component::Prefix(left)), Some(Component::Prefix(right))) =
        (left.components().next(), right.components().next())
    else {
        return false;
    };
    match (left.kind(), right.kind()) {
        (Prefix::Disk(left), Prefix::Disk(right)) => left.eq_ignore_ascii_case(&right),
        (Prefix::UNC(left_host, left_share), Prefix::UNC(right_host, right_share)) => {
            left_host.eq_ignore_ascii_case(right_host)
                && left_share.eq_ignore_ascii_case(right_share)
        }
        _ => false,
    }
}

#[cfg(not(windows))]
fn same_volume(left: &Path, right: &Path) -> bool {
    left.components().next() == right.components().next()
}
