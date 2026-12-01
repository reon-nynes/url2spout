use url2spout_ui::config::Config;
use url2spout_ui::source::Canvas;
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
