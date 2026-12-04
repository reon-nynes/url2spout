use serde::{Deserialize, Serialize};
use std::path::Path;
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

fn parse_address(input: &str) -> Result<Url, &'static str> {
    let address = input.trim();
    if address.is_empty() || address.contains(char::is_control) {
        return Err(INVALID_ADDRESS);
    }
    let path = Path::new(address);
    if !address.starts_with("//")
        && (path.is_absolute()
            || ["./", "../", r".\", r"..\"]
                .iter()
                .any(|p| address.starts_with(p)))
    {
        return Url::from_file_path(std::path::absolute(path).map_err(|_| INVALID_PATH)?)
            .map_err(|_| INVALID_PATH);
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
        let Ok(url) = parse_address(&self.address) else {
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
        let url = parse_address(&self.address)?;
        if url.scheme() == "file" {
            let path = url.to_file_path().map_err(|_| INVALID_PATH)?;
            if !path.is_file() {
                return Err(MISSING_FILE.into());
            }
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
