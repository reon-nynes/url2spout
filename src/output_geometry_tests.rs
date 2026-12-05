use crate::{
    output_geometry::{OutputView::*, Size, SizeEdit::*},
    project::{ProjectDoc, ProjectStore},
    source::{Canvas, Source},
};
use serde_json::{json, Value};
use std::fs;

const WIDE: Size = Size {
    width: 1920,
    height: 1080,
};
const SQUARE: Size = Size {
    width: 1080,
    height: 1080,
};
const NARROW: Size = Size {
    width: 1440,
    height: 1080,
};

#[test]
fn resizes_and_syncs_in_either_direction() {
    let square = SQUARE;
    let mut source = Source::new(1, "about:blank", Canvas::default());
    assert!(!source.edit_size(Resize(Stream, WIDE)).unwrap());
    assert!(source.sizes_linked);
    assert!(source.edit_size(Resize(Stream, square)).unwrap());
    assert_eq!(source.stream_size, square);
    assert!(!source.sizes_linked);
    assert_eq!(source.browser_size(), WIDE);

    for (edit, changed, browser, stream, linked) in [
        (Resize(Browser, NARROW), true, NARROW, SQUARE, false),
        (Resize(Stream, NARROW), true, NARROW, NARROW, false),
        (Resize(Stream, NARROW), false, NARROW, NARROW, false),
        (SyncHere(Stream), true, NARROW, NARROW, true),
        (SyncHere(Stream), false, NARROW, NARROW, true),
        (Resize(Browser, WIDE), true, WIDE, WIDE, true),
        (Resize(Stream, SQUARE), true, WIDE, SQUARE, false),
        (SyncHere(Browser), true, SQUARE, SQUARE, true),
        (SyncHere(Browser), false, SQUARE, SQUARE, true),
        (Resize(Browser, NARROW), true, NARROW, NARROW, true),
        (Resize(Stream, SQUARE), true, NARROW, SQUARE, false),
        (SyncHere(Stream), true, NARROW, NARROW, true),
        (Resize(Stream, SQUARE), true, NARROW, SQUARE, false),
        (Resize(Stream, NARROW), true, NARROW, NARROW, false),
        (SyncHere(Browser), true, NARROW, NARROW, true),
    ] {
        assert_eq!(source.edit_size(edit).unwrap(), changed, "{edit:?}");
        assert_eq!(source.browser_size(), browser, "{edit:?}");
        assert_eq!(source.stream_size, stream, "{edit:?}");
        assert_eq!(source.sizes_linked, linked, "{edit:?}");
    }
}

#[test]
fn invalid_resize_leaves_both_sizes_and_binding_intact() {
    let mut source = Source::new(1, "about:blank", Canvas::default());
    for view in [Browser, Stream] {
        assert!(source
            .edit_size(Resize(
                view,
                Size {
                    width: 0,
                    height: 1
                }
            ))
            .is_err());
        assert!(source
            .edit_size(Resize(
                view,
                Size {
                    width: 1,
                    height: 8193
                }
            ))
            .is_err());
        assert_eq!(source.browser_size(), WIDE);
        assert_eq!(source.stream_size, WIDE);
        assert!(source.sizes_linked);
    }
    let limits = Size {
        width: 1,
        height: 8192,
    };
    assert!(source.edit_size(Resize(Browser, limits)).unwrap());
    assert_eq!(source.stream_size, limits);
}

#[test]
fn project_round_trip_persists_independent_equal_sizes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("geometry.url2spout");
    let mut doc = ProjectDoc::new_in(dir.path()).unwrap();
    doc.add("about:blank", Canvas::default());
    let saved = doc.clone();
    doc.sources[0].edit_size(Resize(Stream, SQUARE)).unwrap();
    assert!(!doc.same_content_as(&saved));
    doc.sources[0].edit_size(Resize(Stream, WIDE)).unwrap();
    assert!(!doc.same_content_as(&saved));
    ProjectStore::write(&doc, doc.base_dir(), &path).unwrap();

    let bytes = fs::read(&path).unwrap();
    let file: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        file["sources"][0]["stream_size"],
        json!({"width": 1920, "height": 1080})
    );
    assert_eq!(file["sources"][0]["sizes_linked"], false);
    let reopened = ProjectStore::read(&path).unwrap().doc;
    assert!(reopened.same_content_as(&doc));
    assert!(!reopened.sources[0].sizes_linked);
}

fn old_document() -> Value {
    json!({
        "version": 1, "defaults": Canvas::default(), "transparent": true,
        "sources": [{
            "key": "non-default", "address": "about:blank", "label": "Old",
            "name": "Old", "css": "", "canvas": {"width": 735, "height": 921, "fps": 36, "scale": 1.5}
        }]
    })
}

#[test]
fn old_project_and_legacy_import_migrate_using_source_dimensions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("older.url2spout");
    let old = old_document();
    fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
    let project = ProjectStore::read(&path).unwrap();

    let mut legacy = old;
    let source = legacy["sources"][0].as_object_mut().unwrap();
    source.remove("key");
    source.insert("id".into(), json!(7));
    fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let imported = ProjectStore::import_legacy(&path).unwrap();
    for source in [&project.doc.sources[0], &imported.doc.sources[0]] {
        assert_eq!(
            source.stream_size,
            Size {
                width: 735,
                height: 921
            }
        );
        assert!(source.sizes_linked);
        assert_eq!(source.canvas.fps, 36);
        assert_eq!(source.canvas.scale, 1.5);
    }
}

#[test]
fn project_rejects_invalid_or_incomplete_explicit_geometry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("malformed.url2spout");
    for (size, linked) in [
        (
            Some(json!({"width": 1080, "height": 1080})),
            Some(json!(true)),
        ),
        (
            Some(json!({"width": 0, "height": 1080})),
            Some(json!(false)),
        ),
        (Some(json!({"width": 1080, "height": 1080})), None),
        (None, Some(json!(false))),
        (Some(Value::Null), Some(json!(true))),
        (Some(Value::Null), Some(Value::Null)),
    ] {
        let mut file = old_document();
        let source = file["sources"][0].as_object_mut().unwrap();
        if let Some(value) = size {
            source.insert("stream_size".into(), value);
        }
        if let Some(value) = linked {
            source.insert("sizes_linked".into(), value);
        }
        fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
        assert!(ProjectStore::read(&path).is_err(), "{file}");
    }
}
