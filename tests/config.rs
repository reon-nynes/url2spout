use url2spout_ui::config::Config;
use url2spout_ui::source::Canvas;
#[test]
fn legacy_profiles_get_english_and_chinese_survives_restart() {
    use url2spout_ui::language::Language;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sources.json");
    std::fs::write(&path, r#"{"version":1}"#).unwrap();
    let mut config = Config::load(&path).unwrap();
    assert!(config.language == Language::English);
    config.language = Language::Chinese;
    config.add("https://example.com", Canvas::default());
    config.sources[0].label = "直播聊天".into();
    config.save(&path).unwrap();
    assert!(Config::load(&path).unwrap() == config);
}
#[test]
fn settings_and_duplicate_survive_restart() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let mut c = Config::default();
    let id = c.add("http://localhost", Canvas::default());
    c.sources[0].css = "p { color: red }".into();
    let other = c.duplicate(id).unwrap();
    assert_ne!(id, other);
    assert_ne!(c.sources[0].name, c.sources[1].name);
    c.last_running.push(id);
    c.save(&file).unwrap();
    let loaded = Config::load(&file).unwrap();
    assert_eq!(loaded.sources[1].css, c.sources[0].css);
    assert_eq!(loaded.last_running, [id]);
}
#[test]
fn unknown_version_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    std::fs::write(&file, r#"{"version":99}"#).unwrap();
    assert!(Config::load(&file).is_err());
}

#[test]
fn legacy_tray_setting_is_ignored_and_retired_on_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sources.json");
    for tray in [true, false] {
        std::fs::write(&path, format!(r#"{{"version":1,"tray":{tray}}}"#)).unwrap();
        let loaded = Config::load(&path).unwrap();
        assert!(loaded == Config::default());
        loaded.save(&path).unwrap();
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(json.get("tray").is_none());
    }
}

#[test]
fn interrupted_replace_keeps_last_complete_settings() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sources.json");
    let mut original = Config::default();
    original.add("http://localhost", Canvas::default());
    original.save(&path).unwrap();
    let guard = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&path)
        .unwrap();
    let mut edited = original.clone();
    edited.sources.clear();
    assert!(edited.save(&path).is_err());
    drop(guard);
    assert_eq!(Config::load(&path).unwrap().sources.len(), 1);
}

#[test]
fn invalid_saved_canvas_is_rejected_before_preview_layout() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sources.json");
    let mut c = Config::default();
    c.add("http://localhost", Canvas::default());
    c.sources[0].canvas.width = 0;
    c.save(&path).unwrap();
    assert!(Config::load(&path).is_err());
}
