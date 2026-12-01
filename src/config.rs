use crate::source::{Canvas, Source};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub sources: Vec<Source>,
    pub defaults: Canvas,
    pub last_running: Vec<u64>,
    pub autostart: bool,
    pub transparent: bool,
    pub energy_saving: bool,
    pub tray: bool,
    pub dark: bool,
    pub language: crate::language::Language,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            sources: vec![],
            defaults: Canvas::default(),
            last_running: vec![],
            autostart: false,
            transparent: true,
            energy_saving: false,
            tray: false,
            dark: true,
            language: Default::default(),
        }
    }
}
impl Config {
    pub fn path() -> PathBuf {
        std::env::var_os("URL2SPOUT_PROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("Windows user profile"))
                    .join("url2spout")
            })
            .join("sources.json")
    }
    pub fn load(file: &Path) -> Result<Self, String> {
        let bytes = match fs::read(file) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.to_string()),
        };
        let value: Self = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if value.version != 1 {
            return Err(format!("Unsupported settings version {}.", value.version));
        }
        let mut ids = std::collections::HashSet::new();
        if !value.sources.iter().all(|s| ids.insert(s.id)) {
            return Err("Duplicate source IDs in settings.".into());
        }
        value.defaults.viewport()?;
        for source in &value.sources {
            source.canvas.viewport()?;
        }
        Ok(value)
    }
    pub fn save(&self, file: &Path) -> Result<(), String> {
        let parent = file.parent().ok_or("Missing settings directory")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        serde_json::to_writer_pretty(&mut temp, self).map_err(|e| e.to_string())?;
        temp.flush()
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        temp.persist(file).map_err(|e| e.to_string())?;
        Ok(())
    }
    fn insert(&mut self, mut source: Source) -> u64 {
        source.id = self.sources.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        let base = source.name.clone();
        for suffix in 2.. {
            if self
                .sources
                .iter()
                .all(|s| !s.name.eq_ignore_ascii_case(&source.name))
            {
                break;
            }
            source.name = format!("{} {suffix}", base.chars().take(180).collect::<String>());
        }
        let id = source.id;
        self.sources.push(source);
        id
    }
    pub fn add(&mut self, address: &str, canvas: Canvas) -> u64 {
        self.insert(Source::new(0, address, canvas))
    }
    pub fn duplicate(&mut self, id: u64) -> Option<u64> {
        let source = self.sources.iter().find(|s| s.id == id)?.clone();
        Some(self.insert(source))
    }
}
