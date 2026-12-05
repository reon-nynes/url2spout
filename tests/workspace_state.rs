use std::{fs, time::Instant};
use url2spout_ui::{
    config::Config,
    history::{Direction, Entry, History, Playback, SavedSource},
    language::Language,
    project::{ProjectDoc, ProjectStore},
    source::{Canvas, Source},
    workspace_state::{AppPreferences, ViewPair, ViewPose, WorkspaceKey, WorkspaceState},
};

fn pose_pair() -> ViewPair {
    ViewPair {
        browser: ViewPose {
            center_uv: [0.35, 0.75],
            zoom_over_fit: 3.0,
        },
        stream: ViewPose {
            center_uv: [0.65, 0.25],
            zoom_over_fit: 2.0,
        },
    }
}

#[test]
fn local_views_leave_a_read_only_project_and_its_save_point_intact() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().join("profile");
    let path = dir.path().join("main.url2spout");
    let mut doc = ProjectDoc::new_in(dir.path()).unwrap();
    doc.sources
        .push(Source::new(1, "https://example.org", Canvas::default()));
    ProjectStore::write(&doc, doc.base_dir(), &path).unwrap();
    let project_bytes_before = fs::read(&path).unwrap();
    let saved = ProjectStore::read(&path).unwrap().doc;
    let mut read_only = fs::metadata(&path).unwrap().permissions();
    let original_permissions = read_only.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&path, read_only).unwrap();

    let key = WorkspaceKey::for_path(&path).unwrap();
    let mut state = WorkspaceState::load(&profile).unwrap();
    let source_key = doc.sources[0].key.clone();
    state.set_views(&key, &source_key, pose_pair());
    assert!(doc.same_content_as(&saved));
    doc.sources[0].css = "body { color: red; }".into();
    let mut history = History::default();
    history.record(saved.sources[0].clone(), doc.sources[0].clone());
    let last_pose_pair = ViewPair {
        stream: ViewPose::default(),
        ..pose_pair()
    };
    state.set_views(&key, &source_key, last_pose_pair);
    state.flush().unwrap();

    let project_bytes_after = fs::read(&path).unwrap();
    let reopened = WorkspaceState::load(&profile).unwrap();
    fs::set_permissions(&path, original_permissions).unwrap();
    assert_eq!(project_bytes_after, project_bytes_before);
    assert_eq!(reopened.views(&key, &source_key), last_pose_pair);
    assert!(!doc.same_content_as(&saved));

    let Some(Entry::Edit { before, .. }) = history.peek(Direction::Undo) else {
        panic!("expected CSS edit");
    };
    doc.sources[0] = before.clone();
    history.advance(Direction::Undo);
    doc.sources[0].id = 42;
    assert!(doc.same_content_as(&saved));
    assert!(matches!(
        history.peek(Direction::Redo),
        Some(Entry::Edit { .. })
    ));
}

#[test]
fn saving_as_forks_views_and_playback_between_projects_with_equal_source_ids() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().join("profile");
    let original = dir.path().join("main.url2spout");
    let folder = dir.path().join("copies");
    fs::create_dir(&folder).unwrap();
    let copy = folder.join("backup.url2spout");
    let mut doc = ProjectDoc::new_in(dir.path()).unwrap();
    doc.sources
        .push(Source::new(1, "https://example.org", Canvas::default()));
    ProjectStore::write(&doc, doc.base_dir(), &original).unwrap();
    let a = WorkspaceKey::for_path(&original).unwrap();
    let b_before_save = WorkspaceKey::for_path(&copy).unwrap();
    let id = &doc.sources[0].key;
    let mut state = WorkspaceState::load(&profile).unwrap();
    state.set_views(&a, id, pose_pair());
    state.set_last_running(&a, vec![id.clone()]);
    assert_eq!(state.views(&b_before_save, id), ViewPair::default());
    assert!(state.last_running(&b_before_save).is_empty());

    ProjectStore::write(&doc, doc.base_dir(), &copy).unwrap();
    let copied = ProjectStore::read(&copy).unwrap();
    assert_eq!(doc.sources[0].id, copied.doc.sources[0].id);
    let b = WorkspaceKey::for_path(&copy).unwrap();
    assert_eq!(b, b_before_save);
    let alias = WorkspaceKey::for_path(&folder.join("../copies/backup.url2spout")).unwrap();
    assert_eq!(b, alias);
    state.copy_workspace(&a, &b);
    assert_eq!(state.views(&alias, id), pose_pair());
    assert_eq!(state.last_running(&b), &[id.clone()]);
    state.set_views(&b, id, ViewPair::default());
    state.set_last_running(&b, vec![]);
    state.flush().unwrap();

    let reopened = WorkspaceState::load(&profile).unwrap();
    assert_eq!(reopened.views(&a, id), pose_pair());
    assert_eq!(reopened.last_running(&a), &[id.clone()]);
    assert_eq!(reopened.views(&b, id), ViewPair::default());
    assert!(reopened.last_running(&b).is_empty());
}

#[test]
fn reused_runtime_id_fits_and_undo_delete_recovers_the_original_view() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = WorkspaceState::load(dir.path()).unwrap();
    let key = WorkspaceKey::temporary();
    let mut doc = Config::default();
    let id = doc.add("https://example.org", Canvas::default());
    state.set_views(&key, &doc.sources[0].key, pose_pair());

    let mut history = History::default();
    history.push(Entry::Deleted(SavedSource {
        source: doc.sources.remove(0),
        index: 0,
        playback: Playback::Stopped,
        draft: None,
        previous_selection: Some(id),
    }));
    let reused = doc.add("https://example.org", Canvas::default());
    assert_eq!(reused, id);
    assert_eq!(state.views(&key, &doc.sources[0].key), ViewPair::default());

    let Some(Entry::Deleted(deleted)) = history.peek(Direction::Undo) else {
        panic!("expected deleted source");
    };
    let restored = &deleted.source.key;
    assert_eq!(state.views(&key, restored), pose_pair());
    assert_eq!(
        state.views(&WorkspaceKey::temporary(), restored),
        ViewPair::default()
    );

    let named = WorkspaceKey::for_path(&dir.path().join("first-save.url2spout")).unwrap();
    state.copy_workspace(&key, &named);
    state.flush().unwrap();
    let reopened = WorkspaceState::load(dir.path()).unwrap();
    assert_eq!(reopened.views(&named, restored), pose_pair());
    assert_eq!(reopened.views(&key, restored), ViewPair::default());
}

#[test]
fn corrupted_pose_preserves_the_other_pose_and_source() {
    let dir = tempfile::tempdir().unwrap();
    let key = WorkspaceKey::for_path(&dir.path().join("main.url2spout")).unwrap();
    let mut state = WorkspaceState::load(dir.path()).unwrap();
    state.set_views(&key, "damaged", pose_pair());
    state.set_views(&key, "healthy", pose_pair());
    state.flush().unwrap();

    let file = dir.path().join("workspace-views.json");
    let mut raw: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let sources = raw.as_object_mut().unwrap().values_mut().next().unwrap();
    sources["damaged"]["browser"]["zoom_over_fit"] = (-1.0).into();
    fs::write(&file, serde_json::to_vec(&raw).unwrap()).unwrap();

    let reopened = WorkspaceState::load(dir.path()).unwrap();
    assert_eq!(
        reopened.views(&key, "damaged"),
        ViewPair {
            browser: ViewPose::default(),
            ..pose_pair()
        }
    );
    assert_eq!(reopened.views(&key, "healthy"), pose_pair());
}

#[test]
fn oversized_number_resets_one_pose_and_keeps_healthy_records_after_flush() {
    let dir = tempfile::tempdir().unwrap();
    let key = WorkspaceKey::for_path(&dir.path().join("main.url2spout")).unwrap();
    let other = WorkspaceKey::for_path(&dir.path().join("other.url2spout")).unwrap();
    let mut state = WorkspaceState::load(dir.path()).unwrap();
    let damaged = ViewPair {
        browser: ViewPose {
            zoom_over_fit: 9876.0,
            ..pose_pair().browser
        },
        ..pose_pair()
    };
    state.set_views(&key, "damaged", damaged);
    state.set_views(&key, "healthy", pose_pair());
    state.set_views(&other, "peer", pose_pair());
    state.flush().unwrap();

    let file = dir.path().join("workspace-views.json");
    let text = fs::read_to_string(&file).unwrap();
    let oversized = text.replace("9876.0", "1e400");
    assert_ne!(oversized, text);
    fs::write(&file, oversized).unwrap();

    let expected = ViewPair {
        browser: ViewPose::default(),
        ..pose_pair()
    };
    let mut reopened = WorkspaceState::load(dir.path()).unwrap();
    assert_eq!(reopened.views(&key, "damaged"), expected);
    assert_eq!(reopened.views(&key, "healthy"), pose_pair());
    assert_eq!(reopened.views(&other, "peer"), pose_pair());
    reopened.set_views(&key, "new", pose_pair());
    reopened.flush().unwrap();

    let reopened = WorkspaceState::load(dir.path()).unwrap();
    assert_eq!(reopened.views(&key, "damaged"), expected);
    assert_eq!(reopened.views(&key, "healthy"), pose_pair());
    assert_eq!(reopened.views(&other, "peer"), pose_pair());
    assert_eq!(reopened.views(&key, "new"), pose_pair());
}

#[test]
fn unreadable_views_allow_session_recovery_and_pending_edits_merge_after_read() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("workspace-views.json");
    let blocked_file = dir.path().join("saved-views.json");
    let recent = dir.path().join("main.url2spout");
    let key = WorkspaceKey::for_path(&recent).unwrap();
    let copy = WorkspaceKey::for_path(&dir.path().join("copy.url2spout")).unwrap();
    let mut state = WorkspaceState::load(dir.path()).unwrap();
    state.set_last_project(&recent).unwrap();
    state.set_last_running(&key, vec!["saved".into()]);
    state.set_views(&key, "saved", pose_pair());
    state.set_views(&key, "reset", pose_pair());
    state.flush().unwrap();
    let original = fs::read(&file).unwrap();
    fs::rename(&file, &blocked_file).unwrap();
    fs::create_dir(&file).unwrap();

    let mut reopened = WorkspaceState::load(dir.path()).unwrap();
    assert_eq!(reopened.last_project(), Some(recent.as_path()));
    assert_eq!(reopened.last_running(&key), &["saved"]);
    assert!(reopened.next_flush().is_some());
    assert!(reopened
        .flush()
        .unwrap_err()
        .contains("workspace-views.json"));
    reopened.set_views(&key, "new", pose_pair());
    reopened.set_views(&key, "reset", ViewPair::default());
    reopened.copy_workspace(&key, &copy);
    assert!(reopened.flush().is_err());
    assert!(file.is_dir());
    assert_eq!(fs::read(&blocked_file).unwrap(), original);
    assert_eq!(reopened.views(&key, "new"), pose_pair());

    fs::remove_dir(&file).unwrap();
    let malformed = b"{\n";
    fs::write(&file, malformed).unwrap();
    assert!(reopened.flush().is_err());
    assert_eq!(fs::read(&file).unwrap(), malformed);
    fs::remove_file(&file).unwrap();
    fs::rename(&blocked_file, &file).unwrap();
    reopened.flush().unwrap();
    assert_eq!(reopened.next_flush(), None);
    let reopened = WorkspaceState::load(dir.path()).unwrap();
    for workspace in [&key, &copy] {
        assert_eq!(reopened.views(workspace, "saved"), pose_pair());
        assert_eq!(reopened.views(workspace, "new"), pose_pair());
        assert_eq!(reopened.views(workspace, "reset"), ViewPair::default());
    }
}

#[test]
fn flush_coalesces_views_and_retries_pending_changes_after_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let view_file = dir.path().join("workspace-views.json");
    let key = WorkspaceKey::for_path(&dir.path().join("main.url2spout")).unwrap();
    let mut state = WorkspaceState::load(dir.path()).unwrap();
    assert_eq!(state.next_flush(), None);
    let before = Instant::now();
    state.set_views(&key, "one", pose_pair());
    state.set_views(&key, "two", pose_pair());
    assert!(state.next_flush().unwrap() > before);
    assert!(!view_file.exists());

    fs::create_dir(&view_file).unwrap();
    let target = dir.path().join("main.url2spout");
    state.set_last_project(&target).unwrap();
    assert!(state.flush().is_err());
    assert!(state.next_flush().is_some());
    assert_eq!(state.views(&key, "two"), pose_pair());
    fs::remove_dir(&view_file).unwrap();
    assert_eq!(
        WorkspaceState::load(dir.path()).unwrap().last_project(),
        Some(target.as_path())
    );
    state.flush().unwrap();
    assert_eq!(state.next_flush(), None);
    let reopened = WorkspaceState::load(dir.path()).unwrap();
    assert_eq!(reopened.views(&key, "one"), pose_pair());
    assert_eq!(reopened.views(&key, "two"), pose_pair());
}

#[test]
fn preferences_migrate_from_legacy_once_with_recent_project_kept_in_profile() {
    let dir = tempfile::tempdir().unwrap();
    let legacy_file = dir.path().join("sources.json");
    let mut old = Config::default();
    old.autostart = true;
    old.energy_saving = true;
    old.dark = false;
    old.language = Language::Chinese;
    old.save(&legacy_file).unwrap();
    let legacy_bytes = fs::read(&legacy_file).unwrap();
    let mut state = WorkspaceState::load(dir.path()).unwrap();
    assert!(state.preferences() == AppPreferences::from(&old));
    assert!(state.last_project().is_none());

    let target = dir.path().join("recent.url2spout");
    state.set_last_project(&target).unwrap();
    let prefs = AppPreferences {
        dark: true,
        language: Language::English,
        ..state.preferences()
    };
    state.set_preferences(prefs);
    state.flush().unwrap();
    let reopened = WorkspaceState::load(dir.path()).unwrap();
    assert!(reopened.preferences() == prefs);
    assert_eq!(reopened.last_project(), Some(target.as_path()));
    assert_eq!(fs::read(&legacy_file).unwrap(), legacy_bytes);
}

#[test]
fn legacy_preferences_are_restored_even_when_legacy_sources_are_invalid() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("sources.json"),
        br#"{"version":1,"sources":"invalid","autostart":true,"dark":false,"language":"zh-CN"}"#,
    )
    .unwrap();

    let reopened = WorkspaceState::load(dir.path()).unwrap();
    let prefs = reopened.preferences();
    assert!(prefs.autostart);
    assert!(!prefs.dark);
    assert!(prefs.language == Language::Chinese);
}

#[test]
fn two_writers_preserve_independent_views_restart_lists_and_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = WorkspaceState::load(dir.path()).unwrap();
    let mut b = WorkspaceState::load(dir.path()).unwrap();
    let p = dir.path().join("a.url2spout");
    let ka = WorkspaceKey::for_path(&p).unwrap();
    let kb = WorkspaceKey::for_path(&dir.path().join("b.url2spout")).unwrap();
    a.set_views(&ka, "A", pose_pair());
    a.set_last_project(&p).unwrap();
    a.set_last_running(&ka, vec!["A".into()]);
    a.set_preferences(AppPreferences {
        dark: false,
        ..a.preferences()
    });
    b.set_views(&kb, "B", pose_pair());
    b.set_last_running(&kb, vec!["B".into()]);
    b.set_preferences(AppPreferences {
        energy_saving: true,
        ..b.preferences()
    });
    a.flush().unwrap();
    b.flush().unwrap();
    let disk = WorkspaceState::load(dir.path()).unwrap();
    assert_eq!(disk.views(&ka, "A"), pose_pair());
    assert_eq!(disk.views(&kb, "B"), pose_pair());
    assert_eq!(disk.last_running(&ka), ["A"]);
    assert_eq!(disk.last_running(&kb), ["B"]);
    assert_eq!(disk.last_project(), Some(p.as_path()));
    assert!(!disk.preferences().dark && disk.preferences().energy_saving);
}
