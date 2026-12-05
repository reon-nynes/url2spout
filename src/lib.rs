mod appearance;
mod browser_input;
pub mod config;
#[cfg(feature = "verification")]
#[path = "../tests/support/driver.rs"]
mod driver;
pub mod history;
pub mod language;
mod native;
pub mod output_geometry;
pub mod project;
mod runtime;
pub mod source;
mod source_row;
mod transform;
mod tray;
mod ui;
pub mod workspace_state;

#[no_mangle]
/// Called by the matching bootstrap client on the Windows main thread.
///
/// # Safety
/// The host must supply the C ABI table from native/bridge.h for the entire call.
pub unsafe extern "C" fn url2spout_run_v7(api: *const native::Api) -> i32 {
    let Some(api) = api.as_ref() else { return 2 };
    std::panic::catch_unwind(|| {
        #[cfg(feature = "verification")]
        if let Ok(file) = std::env::var("URL2SPOUT_TEST_FILE") {
            return driver::run(api, &file);
        }
        ui::run(api)
    })
    .unwrap_or(1)
}
