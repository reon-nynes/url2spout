#[path = "dual_output.rs"]
mod dual_output;
use crate::{
    config::Config,
    native::Api,
    output_geometry::{OutputView, Size, SizeEdit},
    runtime::Runtime,
    source::{Canvas, Source},
};
use std::{
    collections::BTreeMap,
    path::Path,
    thread,
    time::{Duration, Instant},
};

struct ReceiverLock(isize);
#[link(name = "kernel32")]
extern "system" {
    fn OpenMutexA(access: u32, inherit: i32, name: *const i8) -> isize;
    fn WaitForSingleObject(object: isize, timeout: u32) -> u32;
    fn ReleaseMutex(object: isize) -> i32;
    fn CloseHandle(object: isize) -> i32;
}
impl ReceiverLock {
    fn acquire(sender: &str) -> Result<Self, String> {
        let name = std::ffi::CString::new(format!("{sender}_SpoutAccessMutex")).unwrap();
        let h = unsafe { OpenMutexA(0x100001, 0, name.as_ptr()) };
        if h == 0 {
            return Err("Could not open receiver mutex".into());
        }
        if unsafe { WaitForSingleObject(h, 1000) } != 0 {
            unsafe { CloseHandle(h) };
            return Err("Could not acquire receiver mutex".into());
        }
        Ok(Self(h))
    }
}
impl Drop for ReceiverLock {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}
fn wait(label: &str, check: impl FnMut() -> bool) -> Result<(), String> {
    wait_for(Duration::from_secs(8), label, check)
}

fn wait_for_start(label: &str, check: impl FnMut() -> bool) -> Result<(), String> {
    // Launching a sandboxed Chromium renderer can take longer than a live update.
    wait_for(Duration::from_secs(45), label, check)
}

fn wait_for(timeout: Duration, label: &str, mut check: impl FnMut() -> bool) -> Result<(), String> {
    let until = Instant::now() + timeout;
    while Instant::now() < until {
        if check() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(35));
    }
    Err(format!("Timed out: {label}"))
}
fn color(api: &Api, id: u64, expected: [u8; 4]) -> Result<(), String> {
    wait("expected page color", || {
        api.thumbnail(id, OutputView::Stream, 1, 1)
            .is_some_and(|data| data == expected)
    })
}

fn linked(w: u32, h: u32) -> crate::native::OutputSizes {
    crate::native::OutputSizes {
        browser_w: w,
        browser_h: h,
        stream_w: w,
        stream_h: h,
    }
}
fn set_browser_size(source: &mut Source, width: u32, height: u32) -> Result<(), String> {
    source.edit_size(SizeEdit::Resize(
        OutputView::Browser,
        Size { width, height },
    ))?;
    Ok(())
}

fn scenarios(api: &'static Api, file: &str, profile: &Path, kind: &str) -> Result<(), String> {
    let mut runtime = Runtime {
        api,
        active: BTreeMap::new(),
    };
    let mut a = Source::new(1, file, Canvas::default());
    a.name = std::env::var("URL2SPOUT_TEST_NAME").map_err(|e| e.to_string())?;
    std::fs::write(profile.join("step"), "opening first source").map_err(|e| e.to_string())?;
    if kind == "Profile" && (api.clear_cache)() == 0 {
        return Err("Could not clear cache with zero sources".into());
    }
    if kind == "LiveResize" {
        set_browser_size(&mut a, 800, 450)?;
        a.address = format!("{}/responsive", std::env::var("URL2SPOUT_ORIGIN").unwrap());
    }
    if kind == "AdjacentSnapshot" {
        set_browser_size(&mut a, 648, 450)?;
        a.canvas.scale = 1.25;
        a.canvas.fps = 5;
    }
    if kind == "DualOutput" {
        a.edit_size(SizeEdit::Resize(
            OutputView::Stream,
            Size {
                width: 1080,
                height: 1080,
            },
        ))?;
    }
    runtime.start(&a, true)?;
    if kind == "PointerPaste" {
        // Exercise the Unicode text path used by egui's owned Paste event
        // without reading or altering the operator's Windows clipboard.
        use crate::browser_input::BrowserInput;
        wait_for_start("input fixture loaded", || {
            profile.join("paste-ready").is_file() && api.snapshot(1).browser_frames > 0
        })?;
        api.input(1, BrowserInput::Focus(true));
        api.input(1, BrowserInput::Text("水 · \"Ω\"".into()));
        wait("page received exactly one insertion", || {
            profile.join("paste-received").is_file()
        })?;
        api.input(1, BrowserInput::Focus(false));
        return Ok(());
    }
    std::fs::write(profile.join("step"), "waiting for first paint").map_err(|e| e.to_string())?;
    if kind == "ResizeWatchdog" {
        (api.begin_resize)(1);
        (api.offer_viewport)(1, 800, 450, a.canvas.scale);
        // Wait for a load-triggered watchdog to expire while the gesture is held.
        thread::sleep(Duration::from_secs(8));
        let held = api.snapshot(1);
        if held.frames != 0 || held.path != 1 {
            return Err("Fallback occurred before resize settlement".into());
        }
        (api.end_resize)(1, linked(1920, 1080), a.canvas.scale, 0);
        wait("settled viewport watchdog switched to pixel paint", || {
            let state = api.snapshot(1);
            state.frames > 0 && state.path == 2
        })?;
    }
    if kind == "DualOutput" {
        dual_output::check(&mut runtime, a.clone(), profile)?;
    }
    if kind != "DualOutput" {
        wait_for_start("first moving local frame", || api.snapshot(1).frames >= 3).map_err(
            |why| {
                let state = api.snapshot(1);
                format!(
                    "{why} (path {}, frames {}, renderer {:?})",
                    state.path,
                    state.frames,
                    state.error()
                )
            },
        )?;
    }
    if kind == "AdjacentSnapshot" {
        color(api, 1, [0, 255, 0, 255]).map_err(|e| {
            format!(
                "{e}; initial {:?}",
                api.thumbnail(1, OutputView::Stream, 1, 1)
            )
        })?;
        (api.begin_resize)(1);
        let frozen = api.snapshot(1).frames;
        (api.end_resize)(1, linked(649, 450), a.canvas.scale, 1);
        thread::sleep(Duration::from_millis(300));
        if api.snapshot(1).frames != frozen {
            return Err("Published a snapshot before the delayed paint fence".into());
        }
        let recover = std::env::var_os("URL2SPOUT_TEST_FENCE_DEVICE_LOSS").is_some();
        if recover {
            wait("device recreated during delayed renderer reply", || {
                profile.join("device-recovered").exists()
            })?;
            thread::sleep(Duration::from_millis(300));
            if api.snapshot(1).frames != frozen {
                return Err(
                    "Recovered sender published before a fresh paint acknowledgment".into(),
                );
            }
        }
        wait("first adjacent-sized publication", || {
            api.snapshot(1).frames > frozen
        })?;
        if recover && !profile.join("recovered-paint-ack").exists() {
            return Err("Recovery bypassed the resize paint acknowledgment".into());
        }
        if api.thumbnail(1, OutputView::Stream, 1, 1).as_deref() != Some(&[0, 0, 255, 255])
            || api.snapshot(1).frames != frozen + 1
        {
            return Err("First new-size pixels retained the old CSS breakpoint".into());
        }
    }
    if kind == "LiveResize" {
        let mark = |s| std::fs::write(profile.join(s), "1").map_err(|e| e.to_string());
        let ack = |s| wait(s, || profile.join(s).exists());
        mark("watch-live")?;
        ack("live-attached")?;
        (api.begin_resize)(1);
        let frozen = api.snapshot(1).frames;
        mark("live-arm")?;
        ack("live-armed")?;
        (api.offer_viewport)(1, 500, 450, a.canvas.scale);
        ack("viewport-500")?;
        mark("live-hold")?;
        ack("live-locked")?;
        (api.end_resize)(1, linked(500, 450), a.canvas.scale, 1);
        mark("live-ended")?;
        ack("live-unlocking")?;
        if api.snapshot(1).frames != frozen {
            return Err("Published under receiver lock".into());
        }
        mark("live-unlock")?;
        ack("live-small")?;
        std::fs::remove_file(profile.join("viewport-800")).map_err(|e| e.to_string())?;
        runtime.set_paused(1, true);
        let paused_frames = api.snapshot(1).frames;
        (api.begin_resize)(1);
        (api.offer_viewport)(1, 800, 450, a.canvas.scale);
        ack("viewport-800")?;
        std::fs::remove_file(profile.join("viewport-500")).map_err(|e| e.to_string())?;
        (api.end_resize)(1, linked(500, 450), a.canvas.scale, 0);
        ack("viewport-500")?;
        mark("live-paused")?;
        ack("live-frozen")?;
        if api.snapshot(1).frames != paused_frames {
            return Err("Paused sender advanced".into());
        }
        runtime.set_paused(1, false);
        ack("live-resumed")?;
        let mut small = a.clone();
        set_browser_size(&mut small, 500, 450)?;
        runtime.apply(&small, &a, true)?;
        ack("live-undo")?;
        runtime.apply(&a, &small, true)?;
        ack("live-redo")?;
        runtime.set_paused(1, true);
        let paused = api.snapshot(1).frames;
        (api.begin_resize)(1);
        (api.offer_viewport)(1, 800, 450, a.canvas.scale);
        (api.end_resize)(1, linked(800, 450), a.canvas.scale, 1);
        mark("live-paused-commit")?;
        ack("live-old-size")?;
        if api.snapshot(1).frames != paused {
            return Err("Paused commit published a frame".into());
        }
        runtime.set_paused(1, false);
        ack("live-complete")?;
    }
    if kind == "FrozenRecoveryUnavailable" {
        std::env::set_var("URL2SPOUT_TEST_NO_FREEZE_BACKUP", "1");
        runtime.set_paused(1, true);
        let frozen = api.snapshot(1).frames;
        std::env::set_var("URL2SPOUT_TEST_DEVICE_LOSS", "1");
        wait("unrecoverable frozen image reported", || {
            let s = api.snapshot(1);
            s.failed != 0 && s.error().contains("before the frozen frame could be saved")
        })?;
        // Let the normal recovery timer expire. The blank replacement must
        // never be reported as a restored publication during this freeze.
        thread::sleep(Duration::from_millis(750));
        if profile.join("device-recovered").exists() || api.snapshot(1).frames != frozen {
            return Err("Claimed recovery without recoverable frozen pixels".into());
        }
        runtime.set_paused(1, false);
        wait("explicit resume renders again", || {
            profile.join("device-recovered").exists() && api.snapshot(1).frames > frozen
        })?;
    }
    if kind == "DeviceRecovery" {
        wait("device recreated", || {
            profile.join("device-recovered").exists()
        })?;
        let count = api.snapshot(1).frames;
        wait("publishing resumed after recovery", || {
            api.snapshot(1).frames > count + 2
        })?;
    }
    if kind == "Lifecycle" {
        let mut restored = a.clone();
        restored.id = 99;
        restored.name.push_str("-paused");
        runtime.start(&restored, true)?;
        runtime.set_paused(99, true);
        wait_for_start("restored paused source publishes its first image", || {
            api.snapshot(99).frames > 0
        })?;
        let held = api.snapshot(99).frames;
        thread::sleep(Duration::from_millis(350));
        if api.snapshot(99).frames != held || api.snapshot(99).name() != restored.name {
            return Err("Restored paused sender was missing or continued publishing".into());
        }
        // The overlay has a solid red patch in the upper-left corner. A blank
        // browser startup paint would register the name but be useless to OBS.
        let thumbnail = api.thumbnail(99, OutputView::Stream, 640, 360);
        if !thumbnail
            .as_deref()
            .is_some_and(|image| image.starts_with(&[255, 0, 0, 255]))
        {
            return Err(format!(
                "Restored paused source froze before its page appeared: {:?}",
                thumbnail.as_ref().and_then(|v| v.get(..4))
            ));
        }
        runtime.stop(99);
        let mut b = Source::new(
            2,
            &format!(
                "{}/navigation",
                std::env::var("URL2SPOUT_ORIGIN")
                    .unwrap()
                    .trim_start_matches("http://")
            ),
            Canvas::default(),
        );
        b.name = a.name.clone();
        runtime.start(&b, true)?;
        wait_for_start("second source", || api.snapshot(2).frames >= 3)?;
        if api.snapshot(1).name() == api.snapshot(2).name() {
            return Err("Duplicate active sender name".into());
        }
        // Free the base name. A recreated sender would now lose its suffix.
        let suffix = api.snapshot(2).name();
        runtime.stop(1);
        std::fs::write(profile.join("watch-navigation"), &suffix).map_err(|e| e.to_string())?;
        wait("receiver attached to duplicate sender", || {
            profile.join("nav-attached").exists()
        })?;
        let mut edited = b.clone();
        edited.address = a.address.clone();
        edited.name = format!("  {}  ", b.name);
        runtime.apply(&b, &edited, true)?;
        wait("receiver saw edited local overlay", || {
            profile.join("nav-edited").exists()
        })?;
        runtime.apply(&edited, &b, true)?;
        wait("receiver saw original URL restored", || {
            profile.join("nav-restored").exists()
        })?;
        runtime.set_paused(2, true);
        let paused_frames = api.snapshot(2).frames;
        for (old, new, request, ack) in [
            (&b, &edited, "nav-pause-edit", "nav-paused-edited"),
            (&edited, &b, "nav-pause-undo", "nav-paused-restored"),
        ] {
            runtime.apply(old, new, true)?;
            std::fs::write(profile.join(request), "").map_err(|e| e.to_string())?;
            wait("receiver still saw the frozen sender", || {
                profile.join(ack).exists()
            })?;
            if api.snapshot(2).frames != paused_frames {
                return Err("Published frames during a paused URL edit or undo".into());
            }
        }
        runtime.set_paused(2, false);
        wait(
            "receiver saw fresh frames from the restored URL after Resume",
            || profile.join("nav-resumed").exists(),
        )?;
        if api.snapshot(2).name() != suffix {
            return Err("Navigation changed the duplicate sender registration".into());
        }
        runtime.start(&a, true)?;
        wait_for_start("restored first sender", || api.snapshot(1).frames >= 3)?;
        runtime.pause_all();
        let frozen = api.snapshot(1).frames;
        a.css = "html,body{background:lime!important} i,b,em,output{display:none}".into();
        api.css(&a, true);
        thread::sleep(Duration::from_millis(400));
        let frozen_color = api.thumbnail(1, OutputView::Stream, 1, 1);
        let mutex = ReceiverLock::acquire(&api.snapshot(1).name())?;
        if api.snapshot(1).frames != frozen {
            return Err("Published while paused".into());
        }
        runtime.stop(2);
        runtime.pause_all();
        let during_contention = api.snapshot(1).frames;
        drop(mutex);
        if during_contention != frozen {
            return Err("A skipped send was counted during receiver contention".into());
        }
        if frozen_color != Some(vec![0, 0, 0, 0]) {
            return Err("Pause preview lost the last published pixels".into());
        }
        color(api, 1, [0, 255, 0, 255])?;
        std::fs::write(profile.join("check-green"), "").map_err(|e| e.to_string())?;
        wait("receiver observed static green frame", || {
            profile.join("green-ok").exists()
        })?;
        wait("resume retained static frame", || {
            api.snapshot(1).frames > frozen
        })?;
        let mut resized = a.clone();
        set_browser_size(&mut resized, 721, 1279)?;
        resized.canvas.scale = 1.5;
        runtime.apply(&a, &resized, true)?;
        resized.css="html,body{background:red!important}@media(min-width:480px) and (max-width:482px){html,body{background:blue!important}}".into();
        api.css(&resized, true);
        color(api, 1, [0, 0, 255, 255])?;
        (api.reload)(1);
        color(api, 1, [0, 0, 255, 255])?;
        std::fs::write(profile.join("check-size"), "").map_err(|e| e.to_string())?;
        wait("receiver observed resized blue page", || {
            profile.join("size-ok").exists()
        })?;
        runtime.stop(1);
        runtime.start(&resized, true)?;
        wait_for_start("sender name released after Stop", || {
            api.snapshot(1).frames > 0 && api.snapshot(1).name() == a.name
        })?;
        runtime.stop(1);
        a.css.clear();
        runtime.start(&a, true)?;
        wait_for_start("restarted output", || api.snapshot(1).frames > 0)?;
    } else if kind == "Profile" || kind == "PersistedProfile" {
        let origin = std::env::var("URL2SPOUT_ORIGIN").unwrap();
        let mut b = Source::new(
            2,
            &format!(
                "{origin}/{}",
                if kind == "Profile" { "seed" } else { "check" }
            ),
            Canvas::default(),
        );
        runtime.start(&b, true)?;
        color(api, 2, [0, 255, 0, 255])?;
        if kind == "Profile" {
            b.id = 3;
            b.name = "Profile duplicate".into();
            b.address = format!("{origin}/check");
            runtime.start(&b, true)?;
            color(api, 3, [0, 255, 0, 255])?;
            let count = || {
                std::fs::read_to_string(profile.join("asset-count"))
                    .ok()
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0)
            };
            let before = count();
            if (api.clear_cache)() == 0 {
                return Err("Cache clear timed out".into());
            }
            // A normal navigation requests the cached resource again only if eviction succeeded.
            runtime.stop(3);
            runtime.start(&b, true)?;
            wait("asset refetched after cache clear", || count() > before)?;
            color(api, 3, [0, 255, 0, 255])?;
        }
    }
    std::fs::write(profile.join("ready"), kind).map_err(|e| e.to_string())?;
    let until = Instant::now() + Duration::from_secs(50);
    while Instant::now() < until && !profile.join("quit").exists() {
        let state = api.snapshot(1);
        std::fs::write(
            profile.join("sender-status.txt"),
            format!(
                "path={} frames={} name={} error={}",
                state.path,
                state.frames,
                state.name(),
                state.error()
            ),
        )
        .map_err(|e| e.to_string())?;
        thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}
pub fn run(api: &'static Api, file: &str) -> i32 {
    let dir = Config::path().parent().unwrap().to_owned();
    let kind = std::env::var("URL2SPOUT_CASE").unwrap_or_default();
    match scenarios(api, file, &dir, &kind) {
        Ok(()) => 0,
        Err(e) => {
            let _ = std::fs::write(dir.join("failure"), e);
            1
        }
    }
}
