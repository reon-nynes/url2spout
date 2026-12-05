use crate::{output_geometry::OutputView, source::Source};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct OutputSizes {
    pub browser_w: u32,
    pub browser_h: u32,
    pub stream_w: u32,
    pub stream_h: u32,
}
impl From<&Source> for OutputSizes {
    fn from(s: &Source) -> Self {
        Self {
            browser_w: s.canvas.width,
            browser_h: s.canvas.height,
            stream_w: s.stream_size.width,
            stream_h: s.stream_size.height,
        }
    }
}
use std::ffi::{c_char, CStr, CString};
#[repr(C)]
pub(crate) struct Options {
    url: *const c_char,
    name: *const c_char,
    style_script: *const c_char,
    sizes: OutputSizes,
    fps: u32,
    scale: f32,
    pixel: i32,
}
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Stats {
    pub frames: u64,
    pub browser_frames: u64,
    pub path: i32,
    pub failed: i32,
    name: [c_char; 256],
    error: [c_char; 512],
}
impl Default for Stats {
    fn default() -> Self {
        Self {
            frames: 0,
            browser_frames: 0,
            path: 0,
            failed: 0,
            name: [0; 256],
            error: [0; 512],
        }
    }
}
impl Stats {
    pub fn name(&self) -> String {
        unsafe { CStr::from_ptr(self.name.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    }
    pub fn error(&self) -> String {
        unsafe { CStr::from_ptr(self.error.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct PreviewRect(pub i32, pub i32, pub i32, pub i32);
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct PreviewPlacement {
    pub view: OutputView,
    pub panel: PreviewRect,
    pub clip: PreviewRect,
    pub pixels_per_point: f32,
    pub handle_colors: [[u8; 4]; 2],
}
impl PreviewPlacement {
    pub fn new(
        view: OutputView,
        panel: PreviewRect,
        clip: PreviewRect,
        pixels_per_point: f32,
        handle_colors: [[u8; 4]; 2],
    ) -> Self {
        Self {
            view,
            panel,
            clip,
            pixels_per_point,
            handle_colors,
        }
    }
}
#[repr(C)]
pub struct Api {
    open: extern "C" fn(u64, *const Options, *mut Stats) -> i32,
    pub close: extern "C" fn(u64),
    pub pause: extern "C" fn(u64, i32),
    pub reload: extern "C" fn(u64),
    style: extern "C" fn(u64, *const c_char),
    pub resize: extern "C" fn(u64, OutputSizes, u32, f32),
    stats: extern "C" fn(u64, *mut Stats),
    preview: extern "C" fn(u64, OutputView, u32, u32, *mut u8) -> i32,
    pub clear_cache: extern "C" fn() -> i32,
    navigate_page: extern "C" fn(u64, *const c_char) -> i32,
    pub begin_resize: extern "C" fn(u64),
    pub offer_viewport: extern "C" fn(u64, u32, u32, f32),
    pub end_resize: extern "C" fn(u64, OutputSizes, f32, i32),
    pub place_preview: extern "C" fn(u64, isize, PreviewPlacement) -> i32,
    pub detach_preview: extern "C" fn(u64),
    pub move_preview: extern "C" fn(u64, PreviewPlacement) -> i32,
    page_input: extern "C" fn(u64, crate::browser_input::InputKind, *const c_char),
}
impl Api {
    pub(crate) fn input(&self, id: u64, event: crate::browser_input::BrowserInput) {
        let (kind, params) = event.protocol();
        // JSON escapes embedded nulls, including a pasted U+0000.
        let params = CString::new(params.to_string()).unwrap();
        (self.page_input)(id, kind, params.as_ptr());
    }

    pub fn start(&self, s: &Source, transparent: bool) -> Result<Stats, String> {
        s.validate()?;
        let url = CString::new(s.location()?).map_err(|_| "Invalid address")?;
        let name = CString::new(s.name.trim()).map_err(|_| "Invalid sender name")?;
        let style = CString::new(s.style_script(transparent)).map_err(|_| "Invalid CSS")?;
        let c = s.canvas;
        let pixel = std::env::var("URL2SPOUT_FRAME_MODE").as_deref() == Ok("PixelOverlay");
        let options = Options {
            url: url.as_ptr(),
            name: name.as_ptr(),
            style_script: style.as_ptr(),
            sizes: s.into(),
            fps: c.fps,
            scale: c.scale,
            pixel: pixel.into(),
        };
        let mut stats = Stats::default();
        if (self.open)(s.id, &options, &mut stats) == 0 {
            return Err(stats.error());
        }
        Ok(stats)
    }
    pub fn navigate(&self, s: &Source) -> Result<(), String> {
        let url = CString::new(s.location()?).map_err(|_| "Invalid address")?;
        if (self.navigate_page)(s.id, url.as_ptr()) == 0 {
            return Err(
                "The browser could not accept the new address. The source was left unchanged."
                    .into(),
            );
        }
        Ok(())
    }
    pub fn snapshot(&self, id: u64) -> Stats {
        let mut stats = Stats::default();
        (self.stats)(id, &mut stats);
        stats
    }
    pub fn css(&self, s: &Source, transparent: bool) {
        let css = CString::new(s.style_script(transparent)).unwrap();
        (self.style)(s.id, css.as_ptr());
    }
    pub fn thumbnail(&self, id: u64, view: OutputView, w: u32, h: u32) -> Option<Vec<u8>> {
        let mut bytes = vec![0; (w * h * 4) as usize];
        ((self.preview)(id, view, w, h, bytes.as_mut_ptr()) != 0).then_some(bytes)
    }
}

#[cfg(test)]
pub(crate) mod test_backend {
    use super::{Api, Options, OutputSizes, OutputView, PreviewPlacement, Stats};
    use std::{cell::RefCell, ffi::c_char};

    #[derive(Debug, PartialEq)]
    pub(crate) enum Event {
        Input(u64, crate::browser_input::InputKind),
        Begin(u64),
        Offer(u64, u32, u32, f32),
        End(u64, OutputSizes, f32, i32),
        Open(u64),
        Close(u64),
        Navigate(u64, String),
        Resize(u64, OutputSizes),
    }

    thread_local! {
        pub(crate) static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    }

    extern "C" fn open(id: u64, _: *const Options, _: *mut Stats) -> i32 {
        EVENTS.with_borrow_mut(|events| events.push(Event::Open(id)));
        1
    }

    extern "C" fn close(id: u64) {
        EVENTS.with_borrow_mut(|events| events.push(Event::Close(id)));
    }

    extern "C" fn resize(id: u64, sizes: OutputSizes, _: u32, _: f32) {
        EVENTS.with_borrow_mut(|events| events.push(Event::Resize(id, sizes)));
    }

    pub(crate) static API: Api = Api {
        open,
        close,
        resize,
        pause: no_pause,
        reload: no_reload,
        style: no_style,
        stats: no_stats,
        preview: no_preview,
        clear_cache: no_clear,
        navigate_page,
        begin_resize,
        offer_viewport,
        end_resize,
        place_preview: no_place,
        detach_preview: noop_detach,
        move_preview: no_move,
        page_input: no_input,
    };

    extern "C" fn navigate_page(id: u64, url: *const c_char) -> i32 {
        let url = unsafe { std::ffi::CStr::from_ptr(url) }.to_str().unwrap();
        EVENTS.with_borrow_mut(|events| events.push(Event::Navigate(id, url.to_owned())));
        (url != "https://reject.example/").into()
    }
    extern "C" fn begin_resize(id: u64) {
        EVENTS.with_borrow_mut(|e| e.push(Event::Begin(id)));
    }
    extern "C" fn offer_viewport(id: u64, w: u32, h: u32, scale: f32) {
        EVENTS.with_borrow_mut(|e| e.push(Event::Offer(id, w, h, scale)));
    }
    extern "C" fn end_resize(id: u64, sizes: OutputSizes, scale: f32, c: i32) {
        EVENTS.with_borrow_mut(|e| e.push(Event::End(id, sizes, scale, c)));
    }
    extern "C" fn no_input(id: u64, kind: crate::browser_input::InputKind, _: *const c_char) {
        EVENTS.with_borrow_mut(|e| e.push(Event::Input(id, kind)));
    }
    extern "C" fn no_pause(_: u64, _: i32) {}
    extern "C" fn no_reload(_: u64) {}
    extern "C" fn no_style(_: u64, _: *const c_char) {}
    extern "C" fn no_stats(_: u64, _: *mut Stats) {}
    extern "C" fn no_place(_: u64, _: isize, _: PreviewPlacement) -> i32 {
        0
    }
    extern "C" fn no_move(_: u64, _: PreviewPlacement) -> i32 {
        0
    }
    extern "C" fn noop_detach(_: u64) {}
    extern "C" fn no_preview(_: u64, _: OutputView, _: u32, _: u32, _: *mut u8) -> i32 {
        0
    }
    extern "C" fn no_clear() -> i32 {
        0
    }
}
