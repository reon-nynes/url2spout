pub mod config;
mod native;
mod runtime;
pub mod source;
mod tray;
mod ui;

#[no_mangle]
/// Called by the matching bootstrap client on the Windows main thread.
///
/// # Safety
/// The host must supply the C ABI table from native/bridge.h for the entire call.
pub unsafe extern "C" fn url2spout_run(api: *const native::Api) -> i32 {
    let Some(api) = api.as_ref() else { return 2 };
    std::panic::catch_unwind(|| {
        if let Ok(file) = std::env::var("URL2SPOUT_TEST_FILE") {
            return smoke_source(api, &file);
        }
        ui::run(api)
    })
    .unwrap_or(1)
}
fn smoke_source(api: &native::Api, file: &str) -> i32 {
    use std::time::{Duration, Instant};
    let mut source = source::Source::new(1, file, source::Canvas::default());
    source.name = std::env::var("URL2SPOUT_TEST_NAME").unwrap_or_else(|_| "Overlay test".into());
    let profile = config::Config::path().parent().unwrap().to_owned();
    let report = profile.join("sender-status.txt");
    if let Err(e) = api.start(&source, true) {
        let _ = std::fs::write(report, e);
        return 1;
    }
    let until = Instant::now() + Duration::from_secs(40);
    while Instant::now() < until && !profile.join("quit").exists() {
        let state = api.snapshot(1);
        let _ = std::fs::write(
            &report,
            format!(
                "path={} frames={} name={} error={}",
                state.path,
                state.frames,
                state.name(),
                state.error()
            ),
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    (api.close)(1);
    0
}
