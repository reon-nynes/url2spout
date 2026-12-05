use crate::output_geometry::{OutputView, Size, SizeEdit};
use serde::{Deserialize, Deserializer, Serialize};
use std::path::{Path, PathBuf};
use url::{Host, Url};

const INVALID_ADDRESS: &str = "Enter a web address or a local file path.";
const UNSUPPORTED_SCHEME: &str =
    "This address type cannot be opened here. Enter a document address that the embedded browser can display.";
const INVALID_PATH: &str = "Invalid local path.";
const MISSING_FILE: &str = "The local file is missing or is a directory.";

fn local_host(host: Host<&str>) -> bool {
    match host {
        Host::Domain(name) => {
            let name = name.trim_end_matches('.');
            !name.contains('.') || name.ends_with(".localhost") || name.ends_with(".local")
        }
        Host::Ipv4(ip) => {
            ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified()
        }
        Host::Ipv6(ip) => {
            ip.is_loopback()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.is_unspecified()
        }
    }
}

fn valid_blob_path(path: &str) -> bool {
    let Some((origin, id)) = path.rsplit_once('/') else {
        return false;
    };
    !id.is_empty()
        && (matches!(origin, "null" | "file://")
            || Url::parse(origin).is_ok_and(|u| {
                matches!(u.scheme(), "http" | "https") && u.origin().ascii_serialization() == origin
            }))
}

fn parse_address(input: &str, base_dir: Option<&Path>) -> Result<Url, &'static str> {
    let address = input.trim();
    if address.is_empty() || address.contains(char::is_control) {
        return Err(INVALID_ADDRESS);
    }
    if let Some((base, reference)) = base_dir.zip(
        address
            .strip_prefix("file:")
            .filter(|value| value.starts_with("./") || value.starts_with("../")),
    ) {
        return Url::from_directory_path(base)
            .map_err(|_| INVALID_PATH)?
            .join(reference)
            .map_err(|_| INVALID_PATH);
    }
    let path = Path::new(address);
    if !address.starts_with("//")
        && (path.is_absolute()
            || ["./", "../", r".\", r"..\"]
                .iter()
                .any(|p| address.starts_with(p)))
    {
        let absolute = match base_dir {
            Some(base) if !path.is_absolute() => base.join(path),
            _ => std::path::absolute(path).map_err(|_| INVALID_PATH)?,
        };
        let url = Url::from_file_path(absolute).map_err(|_| INVALID_PATH)?;
        return Url::parse(url.as_str()).map_err(|_| INVALID_PATH);
    }

    let bare = address.strip_prefix("//").unwrap_or(address);
    let authority = bare.split(['/', '?', '#']).next().unwrap_or("");
    let port = authority
        .rsplit_once(':')
        .and_then(|(_, p)| p.parse::<u16>().ok());
    if !address.starts_with("//") {
        match Url::parse(address) {
            Ok(url) => match url.scheme() {
                "http" | "https" | "file" => return Ok(url),
                "data" if url.path().contains(',') => return Ok(url),
                "about" if url.cannot_be_a_base() && !url.path().is_empty() => return Ok(url),
                "chrome" | "edge" if url.has_host() => return Ok(url),
                "blob" if valid_blob_path(url.path()) => return Ok(url),
                "view-source"
                    if Url::parse(url.path())
                        .is_ok_and(|inner| matches!(inner.scheme(), "http" | "https")) =>
                {
                    return Ok(url)
                }
                "data" | "about" | "chrome" | "edge" | "blob" | "view-source" => {
                    return Err(INVALID_ADDRESS)
                }
                "tel" | "sms" | "mailto" | "javascript" | "ftp" | "ws" | "wss" => {
                    return Err(UNSUPPORTED_SCHEME)
                }
                // A hostname followed by a numeric port also parses as a URL with a scheme.
                _ if port.is_none() || authority.contains('@') => return Err(UNSUPPORTED_SCHEME),
                _ => {}
            },
            Err(url::ParseError::RelativeUrlWithoutBase) => {}
            Err(_) => return Err(INVALID_ADDRESS),
        }
    }
    if authority.is_empty() || authority.contains('\\') || bare.starts_with(':') {
        return Err(INVALID_ADDRESS);
    }
    let mut url = Url::parse(&format!("https://{bare}")).map_err(|_| INVALID_ADDRESS)?;
    let host = url.host().ok_or(INVALID_ADDRESS)?;
    if port == Some(80) || (port != Some(443) && local_host(host)) {
        url.set_scheme("http").map_err(|_| INVALID_ADDRESS)?;
    }
    Ok(url)
}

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
    fn size(self) -> Size {
        Size {
            width: self.width,
            height: self.height,
        }
    }

    pub fn viewport(self) -> Result<(u32, u32), String> {
        if !self.size().is_valid()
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
#[derive(Clone, Serialize, PartialEq)]
pub struct Source {
    pub id: u64,
    pub key: String,
    pub address: String,
    pub label: String,
    pub name: String,
    pub css: String,
    pub canvas: Canvas,
    pub stream_size: Size,
    pub sizes_linked: bool,
    #[serde(skip)]
    pub(crate) base_dir: Option<PathBuf>,
}

#[derive(Deserialize)]
pub(crate) struct SourceFields {
    #[serde(default)]
    key: String,
    address: String,
    label: String,
    name: String,
    css: String,
    canvas: Canvas,
    #[serde(default, deserialize_with = "present")]
    stream_size: Option<Size>,
    #[serde(default, deserialize_with = "present")]
    sizes_linked: Option<bool>,
}

fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

impl SourceFields {
    pub(crate) fn into_source(self, id: u64) -> Result<Source, String> {
        let (stream_size, sizes_linked) = match (self.stream_size, self.sizes_linked) {
            (None, None) => (self.canvas.size(), true),
            (Some(size), Some(linked)) => (size, linked),
            _ => {
                return Err("Both stream size and size synchronization state are required.".into())
            }
        };
        let source = Source {
            id,
            key: self.key,
            address: self.address,
            label: self.label,
            name: self.name,
            css: self.css,
            canvas: self.canvas,
            stream_size,
            sizes_linked,
            base_dir: None,
        };
        source.validate_output_geometry()?;
        Ok(source)
    }
}

impl<'de> Deserialize<'de> for Source {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct SavedSource {
            id: u64,
            #[serde(flatten)]
            fields: SourceFields,
        }
        let saved = SavedSource::deserialize(deserializer)?;
        saved
            .fields
            .into_source(saved.id)
            .map_err(serde::de::Error::custom)
    }
}

impl Source {
    pub fn new(id: u64, address: &str, canvas: Canvas) -> Self {
        Self::with_base(id, address, canvas, None)
    }

    pub fn new_in(id: u64, address: &str, canvas: Canvas, base_dir: &Path) -> Self {
        Self::with_base(id, address, canvas, Some(base_dir))
    }

    pub(crate) fn with_base(
        id: u64,
        address: &str,
        canvas: Canvas,
        base_dir: Option<&Path>,
    ) -> Self {
        let mut s = Self {
            id,
            key: uuid::Uuid::new_v4().to_string(),
            address: address.into(),
            label: String::new(),
            name: String::new(),
            css: String::new(),
            canvas,
            stream_size: canvas.size(),
            sizes_linked: true,
            base_dir: base_dir.map(Path::to_path_buf),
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

    pub fn browser_size(&self) -> Size {
        self.canvas.size()
    }

    pub fn edit_size(&mut self, edit: SizeEdit) -> Result<bool, String> {
        let browser = self.browser_size();
        match edit {
            SizeEdit::Resize(view, size) => {
                if !size.is_valid() {
                    return Err("Use 1–8192 pixels for output width and height.".into());
                }
                match view {
                    OutputView::Browser if size != browser => {
                        self.set_browser_size(size);
                        if self.sizes_linked {
                            self.stream_size = size;
                        }
                    }
                    OutputView::Stream if size != self.stream_size => {
                        self.stream_size = size;
                        self.sizes_linked = false;
                    }
                    _ => return Ok(false),
                }
            }
            SizeEdit::SyncHere(view) => {
                if self.sizes_linked {
                    return Ok(false);
                }
                match view {
                    OutputView::Browser => self.set_browser_size(self.stream_size),
                    OutputView::Stream => self.stream_size = browser,
                }
                self.sizes_linked = true;
            }
        }
        Ok(true)
    }

    fn set_browser_size(&mut self, size: Size) {
        self.canvas.width = size.width;
        self.canvas.height = size.height;
    }

    pub(crate) fn apply_property_sizes(&self, draft: &mut Self) -> Result<(), String> {
        let browser = draft.browser_size();
        let stream = draft.stream_size;
        draft.set_browser_size(self.browser_size());
        draft.stream_size = self.stream_size;
        draft.sizes_linked = self.sizes_linked;
        // Compare the stream edit with the applied stream size before a browser edit can move it.
        draft.edit_size(SizeEdit::Resize(OutputView::Stream, stream))?;
        draft.edit_size(SizeEdit::Resize(OutputView::Browser, browser))?;
        Ok(())
    }

    pub fn summary(&self) -> String {
        let Ok(url) = self.resolved_url() else {
            return String::new();
        };
        match url.scheme() {
            "file" => url
                .to_file_path()
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_default(),
            "data" => "Data URL".into(),
            "about" if url.path() == "blank" => "about:blank".into(),
            "about" => "Browser page".into(),
            "blob" => "Blob URL".into(),
            "view-source" => "Page source".into(),
            _ => url.host_str().unwrap_or_default().into(),
        }
    }
    pub fn location(&self) -> Result<String, String> {
        let url = self.resolved_url()?;
        if Self::local_path(&url)?.is_some_and(|path| !path.is_file()) {
            return Err(MISSING_FILE.into());
        }
        Ok(url.to_string())
    }
    pub(crate) fn resolved_url(&self) -> Result<Url, String> {
        self.resolve_in(self.base_dir.as_deref())
    }
    pub(crate) fn resolve_in(&self, base_dir: Option<&Path>) -> Result<Url, String> {
        Ok(parse_address(&self.address, base_dir)?)
    }
    pub(crate) fn local_path(url: &Url) -> Result<Option<PathBuf>, String> {
        if url.scheme() == "file" {
            return url
                .to_file_path()
                .map(Some)
                .map_err(|_| INVALID_PATH.into());
        }
        Ok(None)
    }
    pub fn validate(&self) -> Result<(), String> {
        self.validate_properties()?;
        self.location()?;
        Ok(())
    }
    pub(crate) fn validate_properties(&self) -> Result<(), String> {
        self.canvas.viewport()?;
        self.validate_output_geometry()?;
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

    fn validate_output_geometry(&self) -> Result<(), String> {
        if !self.stream_size.is_valid() {
            return Err("Use 1–8192 pixels for stream width and height.".into());
        }
        if self.sizes_linked && self.browser_size() != self.stream_size {
            return Err("Synchronized browser and stream dimensions must match.".into());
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
