use std::{fs, path::Path};
use url2spout_ui::{
    config::Config,
    project::{ProjectDoc, ProjectStore},
    source::{Canvas, Source},
};

#[test]
fn moving_the_project_directory_moves_relative_html() {
    let root = tempfile::tempdir().unwrap();
    let original = root.path().join("original");
    let moved = root.path().join("moved");
    fs::create_dir_all(original.join("pages")).unwrap();
    fs::write(original.join("pages/index.html"), "Page").unwrap();
    let mut doc = ProjectDoc::new_in(&original).unwrap();
    doc.sources.push(Source::new_in(
        1,
        "./pages/index.html",
        Canvas::default(),
        doc.base_dir(),
    ));
    ProjectStore::write(&doc, doc.base_dir(), &original.join("scene.url2spout")).unwrap();
    fs::rename(&original, &moved).unwrap();
    let reopened = ProjectStore::read(&moved.join("scene.url2spout")).unwrap();
    assert!(reopened.missing_assets.is_empty());
    let source = &reopened.doc.sources[0];
    assert_eq!(source.address, "./pages/index.html");
    assert_eq!(
        source.location().unwrap(),
        url::Url::from_file_path(moved.join("pages/index.html"))
            .unwrap()
            .as_str()
    );
}

#[test]
fn save_as_relocates_file_urls_without_dropping_parameters() {
    let root = tempfile::tempdir().unwrap();
    let assets = root.path().join("assets");
    let destination = root.path().join("copies");
    fs::create_dir(&assets).unwrap();
    fs::create_dir(&destination).unwrap();
    let page = assets.join("cards #1.html");
    fs::write(&page, "Page").unwrap();
    let mut file_url = url::Url::from_file_path(page).unwrap();
    file_url.set_query(Some("key=x%2Fy"));
    file_url.set_fragment(Some("layer%20one"));

    let mut doc = ProjectDoc::new_in(root.path()).unwrap();
    let network = " Example.COM/overlay?token=x#layer ";
    doc.sources
        .push(Source::new(1, file_url.as_str(), Canvas::default()));
    doc.sources.push(Source::new(2, network, Canvas::default()));
    let original = root.path().join("scene.url2spout");
    ProjectStore::write(&doc, doc.base_dir(), &original).unwrap();
    let before = ProjectStore::read(&original).unwrap();
    let before_url = before.doc.sources[0].location().unwrap();
    assert_eq!(before_url, file_url.as_str());

    let save_as = destination.join("copy.url2spout");
    ProjectStore::write(&before.doc, before.doc.base_dir(), &save_as).unwrap();
    let after = ProjectStore::read(&save_as).unwrap();
    let after_save_as_url = after.doc.sources[0].location().unwrap();
    assert_eq!(before_url, after_save_as_url);
    assert!(after.doc.sources[0].address.contains("../assets/"));
    assert_eq!(after.doc.sources[1].address, network);
}

#[cfg(windows)]
#[test]
fn save_as_rebases_to_a_verbatim_destination_on_the_same_drive() {
    let dir = tempfile::tempdir().unwrap();
    let copies = dir.path().join("copies");
    fs::create_dir(&copies).unwrap();
    let page = dir.path().join("overlay #1.html");
    fs::write(&page, "Page").unwrap();
    let mut file_url = url::Url::from_file_path(page).unwrap();
    file_url.set_query(Some("key=x%2Fy"));
    file_url.set_fragment(Some("layer%20one"));
    let mut project = ProjectDoc::new_in(dir.path()).unwrap();
    project
        .sources
        .push(Source::new(1, file_url.as_str(), Canvas::default()));

    let target = fs::canonicalize(&copies).unwrap().join("copy.url2spout");
    ProjectStore::write(&project, project.base_dir(), &target).unwrap();
    let reopened = ProjectStore::read(&target).unwrap();
    assert_eq!(
        reopened.doc.sources[0].address,
        "file:../overlay%20%231.html?key=x%2Fy#layer%20one"
    );
    assert_eq!(
        reopened.doc.sources[0].location().unwrap(),
        file_url.as_str()
    );
}

#[cfg(windows)]
#[test]
fn save_as_matches_unc_server_case_and_distinguishes_shares() {
    let folder = Path::new(r"\\example.test\Media\scene");
    let mut project = ProjectDoc::new_in(folder).unwrap();
    let address = "file://example.test/Media/scene/assets/overlay.html?key=x%2Fy#layer";
    project
        .sources
        .push(Source::new(1, address, Canvas::default()));

    for path in [
        r"\\EXAMPLE.TEST\Media\scene\copies",
        r"\\?\UNC\EXAMPLE.TEST\Media\scene\copies",
    ] {
        let destination = project.rebased_to(Path::new(path)).unwrap();
        assert_eq!(
            destination.sources[0].address,
            "file:../assets/overlay.html?key=x%2Fy#layer"
        );
    }
    let different_share = project
        .rebased_to(Path::new(r"\\EXAMPLE.TEST\Backups\scene"))
        .unwrap();
    assert_eq!(different_share.sources[0].address, address);
}

#[cfg(windows)]
#[test]
fn save_across_drives_uses_an_absolute_file_url() {
    let destination = tempfile::tempdir().unwrap();
    let is_on_z = destination
        .path()
        .to_string_lossy()
        .to_ascii_uppercase()
        .starts_with("Z:");
    let old_dir = if is_on_z {
        r"Y:\project"
    } else {
        r"Z:\project"
    };
    let mut doc = ProjectDoc::new_in(Path::new(old_dir)).unwrap();
    let address = "file:./index.html?query=one#chapter";
    doc.sources.push(Source::new_in(
        1,
        address,
        Canvas::default(),
        doc.base_dir(),
    ));
    let target = destination.path().join("cross-drive.url2spout");
    ProjectStore::write(&doc, doc.base_dir(), &target).unwrap();
    let reopened = ProjectStore::read(&target).unwrap();
    let drive = &old_dir[..2];
    assert_eq!(
        reopened.doc.sources[0].address,
        format!("file:///{drive}/project/index.html?query=one#chapter")
    );
}

#[test]
fn import_keeps_legacy_bytes_and_interprets_addresses_under_legacy_rules() {
    let dir = tempfile::tempdir().unwrap();
    let old_path = dir.path().join("sources.json");
    let relative = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
    fs::write(relative.path().join("old.html"), "Legacy page").unwrap();
    let address = format!(
        "./{}/old.html",
        relative.path().file_name().unwrap().to_str().unwrap()
    );
    let legacy_bytes = serde_json::to_vec(&serde_json::json!({
        "version": 1, "transparent": false, "autostart": true,
        "sources": [{"id": 7, "address": address, "label": "Legacy", "name": "Legacy", "css": "body {}", "canvas": Canvas::default()}]
    })).unwrap();
    fs::write(&old_path, &legacy_bytes).unwrap();

    let imported = ProjectStore::import_legacy(&old_path).unwrap();
    assert!(imported.missing_assets.is_empty());
    assert!(!imported.doc.transparent);
    assert_eq!(imported.doc.sources[0].id, 1);
    assert_eq!(imported.doc.sources[0].address, address);
    assert_eq!(
        imported.doc.sources[0].location().unwrap(),
        url::Url::from_file_path(relative.path().join("old.html"))
            .unwrap()
            .as_str()
    );
    let imported_again = ProjectStore::import_legacy(&old_path).unwrap();
    assert_eq!(
        imported.doc.sources[0].key,
        imported_again.doc.sources[0].key
    );

    let target = dir.path().join("imported.url2spout");
    ProjectStore::write(&imported.doc, imported.doc.base_dir(), &target).unwrap();
    assert_eq!(legacy_bytes, fs::read(old_path).unwrap());
    let reopened = ProjectStore::read(&target).unwrap();
    assert_eq!(
        imported.doc.sources[0].location(),
        reopened.doc.sources[0].location()
    );
    let saved_json: serde_json::Value =
        serde_json::from_slice(&fs::read(&target).unwrap()).unwrap();
    assert!(saved_json.get("autostart").is_none());
    assert!(saved_json["sources"][0].get("id").is_none());
}

#[test]
fn duplicated_and_replacement_sources_get_distinct_keys() {
    let mut config = Config::default();
    let id = config.add("https://example.org", Canvas::default());
    let original_key = config.sources[0].key.clone();
    config.duplicate(id).unwrap();
    let duplicate_key = &config.sources[1].key;
    assert_ne!(&original_key, duplicate_key);
    config.sources.clear();
    let replacement = config.add("https://example.org", Canvas::default());
    assert_eq!(replacement, id);
    assert_ne!(original_key, config.sources[0].key);
}

#[test]
fn missing_assets_are_reported_without_rejecting_the_document() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("missing.url2spout");
    let mut doc = ProjectDoc::new_in(dir.path()).unwrap();
    let missing = Source::new_in(1, "./missing.html", Canvas::default(), doc.base_dir());
    let missing_key = missing.key.clone();
    doc.sources.push(missing);
    ProjectStore::write(&doc, doc.base_dir(), &target).unwrap();
    let reopened = ProjectStore::read(&target).unwrap();
    assert_eq!(reopened.missing_assets.len(), 1);
    assert_eq!(reopened.missing_assets[0].source_key, missing_key);
    assert_eq!(
        reopened.missing_assets[0].path,
        dir.path().join("missing.html")
    );
    assert!(reopened.doc.sources[0].validate().is_err());
}

#[test]
fn malformed_documents_and_duplicate_keys_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("bad.url2spout");
    fs::write(&target, "{").unwrap();
    assert!(ProjectStore::read(&target).is_err());
    fs::write(&target, r#"{"version":99}"#).unwrap();
    assert!(ProjectStore::read(&target)
        .err()
        .unwrap()
        .contains("version 99"));

    let mut doc = ProjectDoc::new_in(dir.path()).unwrap();
    let a = Source::new(1, "https://example.org", Canvas::default());
    let b = Source::new(2, "https://example.net", Canvas::default());
    doc.sources.extend([a, b]);
    ProjectStore::write(&doc, doc.base_dir(), &target).unwrap();
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&target).unwrap()).unwrap();
    json["sources"][1]["key"] = json["sources"][0]["key"].clone();
    fs::write(&target, serde_json::to_vec(&json).unwrap()).unwrap();
    assert!(ProjectStore::read(&target)
        .err()
        .unwrap()
        .contains("Duplicate source"));
}

#[cfg(windows)]
#[test]
fn unsuccessful_atomic_replace_keeps_the_previous_project_bytes() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("locked.url2spout");
    let mut doc = ProjectDoc::new_in(dir.path()).unwrap();
    ProjectStore::write(&doc, doc.base_dir(), &target).unwrap();
    let previous = fs::read(&target).unwrap();
    let guard = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&target)
        .unwrap();
    doc.transparent = !doc.transparent;
    assert!(ProjectStore::write(&doc, doc.base_dir(), &target).is_err());
    drop(guard);
    assert_eq!(fs::read(&target).unwrap(), previous);
}
