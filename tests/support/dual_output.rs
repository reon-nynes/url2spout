use super::{wait, wait_for_start, OutputView, Path, Runtime, Size, SizeEdit, Source};
use crate::native::{PreviewPlacement, PreviewRect};
#[path = "preview_window.rs"]
mod preview_window;

pub(super) fn check(runtime: &mut Runtime, mut a: Source, profile: &Path) -> Result<(), String> {
    let api = runtime.api;
    let observe = |phase: &str| -> Result<(), String> {
        std::fs::write(profile.join(format!("dual-{phase}")), "1").map_err(|e| e.to_string())?;
        wait(phase, || profile.join(format!("dual-{phase}-ok")).exists())
    };
    wait_for_start("actual static page paint", || {
        api.thumbnail(1, OutputView::Stream, 8, 8)
            .is_some_and(|p| p.starts_with(&[255, 0, 0, 255]))
    })?;
    observe("square")?;
    let mut next = a.clone();
    next.edit_size(SizeEdit::Resize(
        OutputView::Stream,
        Size {
            width: 640,
            height: 480,
        },
    ))?;
    std::env::set_var("URL2SPOUT_TEST_HOLD_CAPTURES", "1");
    let browser_serial = api.snapshot(1).browser_frames;
    runtime.apply(&a, &next, true)?;
    observe("static")?;
    if api.snapshot(1).browser_frames != browser_serial {
        return Err("Static resize required another browser frame".into());
    }
    std::env::remove_var("URL2SPOUT_TEST_HOLD_CAPTURES");
    runtime.set_paused(1, true);
    let frozen = api.snapshot(1).frames;
    a.css = "#tl { background: cyan !important }".into();
    runtime.apply(&next, &a, true)?;
    let window = preview_window::Window::open()?;
    for (view, expected) in [
        (OutputView::Browser, [0, 255, 255, 255]),
        (OutputView::Stream, [255, 0, 0, 255]),
    ] {
        let rect = PreviewRect(0, 0, 180, 180);
        let placement = PreviewPlacement::new(view, rect, rect, 1., [[255; 4]; 2]);
        // A missing presentation HWND forces the same rejection used by the UI fallback.
        if (api.place_preview)(1, 0, placement) != 0 {
            return Err("Accepted null presentation HWND".into());
        }
        wait("selected thumbnail pixels while stream is paused", || {
            api.thumbnail(1, view, 8, 8)
                .is_some_and(|p| p.starts_with(&expected))
        })?;
        if (api.place_preview)(1, window.hwnd, placement) == 0 {
            return Err(format!("{view:?} direct placement rejected"));
        }
        window.expect(expected)?;
        (api.detach_preview)(1);
    }
    observe("frozen")?;
    if api.snapshot(1).frames != frozen {
        return Err("Paused stream advanced".into());
    }
    runtime.set_paused(1, false);
    observe("resumed")?;
    // Equal resolutions take a different GPU path. A mutable browser texture
    // aliased as the published result would leak the new paint through the hold.
    let mut same = a.clone();
    same.edit_size(SizeEdit::SyncHere(OutputView::Stream))?;
    let before = api.snapshot(1).frames;
    runtime.apply(&a, &same, true)?;
    wait("native-sized publication", || {
        api.snapshot(1).frames > before
    })?;
    (api.begin_resize)(1);
    let mut held = api.snapshot(1).frames;
    if api.snapshot(1).path == 2 && std::env::var_os("URL2SPOUT_TEST_DUAL_RECOVERY").is_some() {
        // One already dispatched capture may complete when the hold begins.
        std::thread::sleep(std::time::Duration::from_millis(300));
        let browser = api.snapshot(1).browser_frames;
        let mut unseen = same.clone();
        unseen.css = "#tl { background: rgb(170,85,255) !important }".into();
        api.css(&unseen, true);
        std::thread::sleep(std::time::Duration::from_millis(500));
        if api.snapshot(1).browser_frames != browser {
            return Err("Hidden stream hold kept decoding browser snapshots".into());
        }
        (api.end_resize)(1, (&same).into(), a.canvas.scale, 0);
        wait("first post-hold publication", || {
            api.snapshot(1).frames > held
        })?;
        if !api
            .thumbnail(1, OutputView::Stream, 8, 8)
            .is_some_and(|p| p.starts_with(&[170, 85, 255, 255]))
        {
            return Err("Release published the stale pre-hold browser snapshot".into());
        }
        api.css(&same, true);
        wait("restored cyan before next hold", || {
            api.thumbnail(1, OutputView::Stream, 8, 8)
                .is_some_and(|p| p.starts_with(&[0, 255, 255, 255]))
        })?;
        (api.begin_resize)(1);
        held = api.snapshot(1).frames;
    }
    let lock = super::ReceiverLock::acquire(&api.snapshot(1).name())?;
    same.css.clear();
    api.css(&same, true);
    wait("held browser repaint", || {
        api.thumbnail(1, OutputView::Browser, 8, 8)
            .is_some_and(|p| p.starts_with(&[255, 0, 0, 255]))
    })?;
    if !api
        .thumbnail(1, OutputView::Stream, 8, 8)
        .is_some_and(|p| p.starts_with(&[0, 255, 255, 255]))
    {
        return Err("Equal-sized stream aliased the mutable browser frame".into());
    }
    let rect = PreviewRect(0, 0, 180, 180);
    let mut placement = PreviewPlacement::new(OutputView::Browser, rect, rect, 1., [[255; 4]; 2]);
    if (api.place_preview)(1, window.hwnd, placement) == 0 {
        return Err("Held browser placement failed".into());
    }
    window.expect([255, 0, 0, 255])?;
    placement.view = OutputView::Stream;
    if (api.move_preview)(1, placement) != 0 {
        return Err("Asynchronous geometry move accepted a view switch".into());
    }
    window.expect([255, 0, 0, 255])?;
    (api.detach_preview)(1);
    if (api.place_preview)(1, window.hwnd, placement) == 0 {
        return Err("Contended stream switch failed".into());
    }
    window.expect([0, 255, 255, 255])?;
    drop(lock);
    if api.snapshot(1).frames != held {
        return Err("Stream gesture advanced the publisher before release".into());
    }
    (api.end_resize)(1, (&next).into(), a.canvas.scale, 1);
    window.expect([255, 0, 0, 255])?;
    observe("gesture")?;
    if std::env::var_os("URL2SPOUT_TEST_DUAL_RECOVERY").is_some() {
        // Exercise different freeze transitions on the two delivery paths.
        let paused = api.snapshot(1).path == 2;
        let lock = super::ReceiverLock::acquire(&api.snapshot(1).name())?;
        let before_loss = api.snapshot(1).frames;
        // A newer browser frame must diverge before we freeze. A scaled send
        // attempting to overwrite its previous input under contention loses red.
        a.css = "#tl {background: lime !important}".into();
        api.css(&a, true);
        wait("busy receiver has newer browser paint", || {
            api.thumbnail(1, OutputView::Browser, 8, 8)
                .is_some_and(|p| p.starts_with(&[0, 255, 0, 255]))
        })?;
        std::thread::sleep(std::time::Duration::from_millis(200));
        if paused {
            runtime.set_paused(1, true);

            wait("paused browser differs before device loss", || {
                api.thumbnail(1, OutputView::Browser, 8, 8)
                    .is_some_and(|p| p.starts_with(&[0, 255, 0, 255]))
            })?;
        } else {
            placement.view = OutputView::Browser;
            (api.place_preview)(1, window.hwnd, placement);
            (api.begin_resize)(1);
            a.css.clear();
            api.css(&a, true);
            (api.offer_viewport)(1, 800, 450, a.canvas.scale);
            window.expect([255, 0, 255, 255])?;
        }
        if !api
            .thumbnail(1, OutputView::Stream, 8, 8)
            .is_some_and(|p| p.starts_with(&[255, 0, 0, 255]))
        {
            return Err("Contended freeze lost previous scaled pixels".into());
        }
        std::env::set_var("URL2SPOUT_TEST_DEVICE_LOSS", "1");
        wait("device loss detected under receiver mutex", || {
            profile.join("device-loss-detected").exists()
        })?;
        drop(lock);
        wait("stream preview device recreated", || {
            profile.join("device-recovered").exists()
        })?;
        (api.detach_preview)(1);
        placement.view = OutputView::Stream;
        if (api.place_preview)(1, window.hwnd, placement) == 0 {
            return Err("Frozen stream reattachment failed".into());
        }
        window.expect([255, 0, 0, 255])?;
        if api.snapshot(1).frames != before_loss
            || !api
                .thumbnail(1, OutputView::Stream, 8, 8)
                .is_some_and(|p| p.starts_with(&[255, 0, 0, 255]))
        {
            return Err("Lost the frozen stream on device recovery".into());
        }
        observe("frozen-recovery")?;
        if paused {
            runtime.set_paused(1, false);
        } else {
            (api.end_resize)(1, (&next).into(), a.canvas.scale, 0);
        }
        let before = api.snapshot(1).frames;
        a.css = "#tl { background: rgb(255,128,0) !important }".into();
        api.css(&a, true);
        wait("recovered stream published", || {
            api.snapshot(1).frames > before
                && api
                    .thumbnail(1, OutputView::Stream, 8, 8)
                    .is_some_and(|p| p.starts_with(&[255, 128, 0, 255]))
        })?;
        window.expect([255, 128, 0, 255])?;
        runtime.set_paused(1, true);
        a.css.clear();
        api.css(&a, true);
        wait("recovered browser repaint", || {
            api.thumbnail(1, OutputView::Browser, 8, 8)
                .is_some_and(|p| p.starts_with(&[255, 0, 0, 255]))
        })?;
        window.expect([255, 128, 0, 255])?;
        if !api
            .thumbnail(1, OutputView::Stream, 8, 8)
            .is_some_and(|p| p.starts_with(&[255, 128, 0, 255]))
        {
            return Err("Recovered stream lost its frozen texture".into());
        }
        runtime.set_paused(1, false);
    }
    placement.view = OutputView::Browser;
    if (api.place_preview)(1, window.hwnd, placement) == 0 {
        return Err("Browser placement failed".into());
    }
    let path = api.snapshot(1).path;
    (api.begin_resize)(1);
    (api.offer_viewport)(1, 800, 450, a.canvas.scale);
    window.expect([255, 0, 255, 255])?;
    (api.detach_preview)(1);
    wait(
        "fresh browser thumbnail after direct display detached during a drag",
        || {
            api.thumbnail(1, OutputView::Browser, 8, 8)
                .is_some_and(|p| p.starts_with(&[255, 0, 255, 255]))
        },
    )?;
    if api.snapshot(1).path != path {
        return Err("Detaching browser preview changed delivery mode".into());
    }
    (api.end_resize)(1, (&next).into(), a.canvas.scale, 0);
    wait("restored committed viewport after cancel", || {
        api.thumbnail(1, OutputView::Browser, 8, 8)
            .is_some_and(|p| p.starts_with(&[255, 0, 0, 255]))
    })?;

    Ok(())
}
