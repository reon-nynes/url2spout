use serde::{Deserialize, Serialize};
use std::path::Path;
use url::Url;

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub scale: f32,
}
impl Default for Canvas {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 24,
            scale: 1.0,
        }
    }
}
impl Canvas {
    pub fn viewport(self) -> Result<(u32, u32), String> {
        if !(1..=8192).contains(&self.width)
            || !(1..=8192).contains(&self.height)
            || !(1..=60).contains(&self.fps)
            || !(0.5..=4.0).contains(&self.scale)
        {
            return Err("Use 1–8192 pixels, 1–60 fps and a device scale of 0.5–4.".into());
        }
        Ok((
            (self.width as f32 / self.scale).round().max(1.) as u32,
            (self.height as f32 / self.scale).round().max(1.) as u32,
        ))
    }
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Source {
    pub id: u64,
    pub address: String,
    pub label: String,
    pub name: String,
    pub css: String,
    pub canvas: Canvas,
}
impl Source {
    pub fn new(id: u64, address: &str, canvas: Canvas) -> Self {
        let mut s = Self {
            id,
            address: address.into(),
            label: String::new(),
            name: String::new(),
            css: String::new(),
            canvas,
        };
        s.label = s.summary();
        if s.label.is_empty() {
            s.label = "New source".into();
        }
        s.name = s
            .label
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || " -_.".contains(*c))
            .take(180)
            .collect();
        if s.name.trim().is_empty() {
            s.name = format!("Page {id}");
        }
        s
    }
    pub fn summary(&self) -> String {
        if let Ok(url) = Url::parse(&self.address) {
            if let Some(host) = url.host_str() {
                return host.into();
            }
        }
        Path::new(self.address.split(['?', '#']).next().unwrap_or(""))
            .file_name()
            .and_then(|p| p.to_str())
            .unwrap_or("")
            .to_string()
    }
    pub fn location(&self) -> Result<String, String> {
        let address = self.address.trim();
        if Path::new(address).is_absolute() {
            let path = Path::new(address);
            if !path.is_file() {
                return Err("The selected local HTML file is missing.".into());
            }
            return Url::from_file_path(path)
                .map(String::from)
                .map_err(|_| "Invalid local path.".into());
        }
        let url = Url::parse(address)
            .map_err(|_| "Enter a complete HTTP or HTTPS URL, or select a local file.")?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err("Use HTTP, HTTPS, or the local HTML file picker.".into());
        }
        Ok(url.to_string())
    }
    pub fn validate(&self) -> Result<(), String> {
        self.canvas.viewport()?;
        self.location()?;
        if self.name.trim().is_empty()
            || self.name.len() > 200
            || !self
                .name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || " -_.".contains(c))
        {
            return Err("Use 1–200 English letters, numbers, spaces, periods, underscores or hyphens for the sender name.".into());
        }
        Ok(())
    }
    pub fn style_script(&self, transparent: bool) -> String {
        let base = if transparent {
            "html,body{background:transparent!important;}"
        } else {
            ""
        };
        let css = serde_json::to_string(&format!("{base}\n{}", self.css)).expect("serialize CSS");
        format!("(()=>{{let s=document.getElementById('url2spout-style');if(!s){{s=document.createElement('style');s.id='url2spout-style';(document.head||document.documentElement).append(s)}}s.textContent={css}}})()")
    }
}
