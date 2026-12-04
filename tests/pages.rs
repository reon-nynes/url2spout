use url2spout_ui::source::{Canvas, Source};
#[test]
fn dimensions_and_scale() {
    let mut c = Canvas::default();
    assert_eq!((c.width, c.height, c.fps, c.scale), (1920, 1080, 24, 1.0));
    c.width = 720;
    c.height = 1280;
    c.scale = 2.0;
    assert_eq!(c.viewport().unwrap(), (360, 640));
    c.scale = f32::NAN;
    assert!(c.viewport().is_err());
}
#[test]
fn tokens_stay_out_of_labels() {
    let s = Source::new(
        1,
        "https://localhost/overlay?session=secret#more",
        Canvas::default(),
    );
    assert_eq!(s.label, "localhost");
    assert!(!s.summary().contains("secret"));
    assert!(s.location().unwrap().contains("secret"));
}

#[test]
fn resolves_browser_addresses_for_validation_and_navigation() {
    for (input, expected, label) in [
        (
            " example.COM/overlay?key=secret#layer ",
            "https://example.com/overlay?key=secret#layer",
            "example.com",
        ),
        (
            "www.example.com",
            "https://www.example.com/",
            "www.example.com",
        ),
        (
            "example.com:8443/live",
            "https://example.com:8443/live",
            "example.com",
        ),
        (
            "//www.example.com/a b",
            "https://www.example.com/a%20b",
            "www.example.com",
        ),
        (
            "localhost:3000/#scene",
            "http://localhost:3000/#scene",
            "localhost",
        ),
        ("booth:8000/live", "http://booth:8000/live", "booth"),
        (
            "bücher.example",
            "https://xn--bcher-kva.example/",
            "xn--bcher-kva.example",
        ),
        (
            "studio.local/clock",
            "http://studio.local/clock",
            "studio.local",
        ),
        (
            "192.168.1.8:8080/view",
            "http://192.168.1.8:8080/view",
            "192.168.1.8",
        ),
        ("[::1]:9000", "http://[::1]:9000/", "[::1]"),
        ("localhost:443", "https://localhost/", "localhost"),
        ("example.com:80", "http://example.com/", "example.com"),
        (
            "https://localhost:8443",
            "https://localhost:8443/",
            "localhost",
        ),
        ("http://example.com", "http://example.com/", "example.com"),
        (
            "https://user:secret@example.com/secret",
            "https://user:secret@example.com/secret",
            "example.com",
        ),
        (
            "data:text/html,<p>secret</p>",
            "data:text/html,<p>secret</p>",
            "Data URL",
        ),
        ("about:blank#secret", "about:blank#secret", "about:blank"),
        (
            "about:version?key=secret",
            "about:version?key=secret",
            "Browser page",
        ),
        ("edge://version/", "edge://version/", "version"),
        (
            "chrome://history/?q=secret",
            "chrome://history/?q=secret",
            "history",
        ),
        (
            "blob:https://example.org/secret",
            "blob:https://example.org/secret",
            "Blob URL",
        ),
        ("blob:null/secret", "blob:null/secret", "Blob URL"),
        (
            "view-source:https://example.org/secret?key=secret#secret",
            "view-source:https://example.org/secret?key=secret#secret",
            "Page source",
        ),
    ] {
        let s = Source::new(1, input, Canvas::default());
        assert_eq!(s.location().unwrap(), expected, "{input}");
        assert_eq!(s.label, label, "{input}");
        assert!(!s.name.contains("secret"), "{input}");
        s.validate().unwrap();
    }
}

#[test]
fn file_url_and_path_share_a_label_and_preserve_file_url_parameters() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("overlay #1.html");
    std::fs::write(&file, "<title>Test</title>").unwrap();
    let path = Source::new(1, file.to_str().unwrap(), Canvas::default());
    let mut url = url::Url::from_file_path(&file).unwrap();
    assert_eq!(path.location().unwrap(), url.as_str());
    url.set_query(Some("key=secret"));
    url.set_fragment(Some("secret"));
    let uri = Source::new(2, url.as_str(), Canvas::default());
    assert_eq!(uri.location().unwrap(), url.as_str());
    assert_eq!(path.label, "overlay #1.html");
    assert_eq!(uri.label, path.label);
    std::fs::remove_file(file).unwrap();
    assert!(uri.validate().unwrap_err().contains("missing"));
}

#[test]
fn rejects_external_protocols_invalid_addresses_and_searches_without_echoing_input() {
    for address in [
        "",
        "search for secret",
        "mailto:secret@example.com",
        "tel:12345",
        "mailto:42",
        "ws://localhost:3000/",
        "javascript:alert('secret')",
        "custom://example.com/secret",
        "about:",
        "chrome://",
        "edge:secret",
        "view-source:mailto:secret@example.org",
        "view-source:javascript:alert('secret')",
        "blob:secret",
        "blob:null/",
        "blob:javascript:alert('secret')/id",
        "blob:https://example.org/secret/id",
        "example.com:99999/secret",
        "http://",
        "?secret",
        "#secret",
    ] {
        let s = Source::new(1, address, Canvas::default());
        assert!(s.validate().is_err(), "{address}");
        assert!(!s.summary().contains("secret"), "{address}");
        assert!(!s.name.contains("secret"), "{address}");
    }
}

#[test]
fn explicit_relative_paths_open_as_files() {
    let dir = tempfile::tempdir_in(".").unwrap();
    let path = dir.path().join("relative.html");
    std::fs::write(&path, "hello").unwrap();
    let relative = format!(
        "./{}/relative.html",
        dir.path().file_name().unwrap().to_str().unwrap()
    );
    let source = Source::new(1, &relative, Canvas::default());
    assert_eq!(source.label, "relative.html");
    assert_eq!(
        source.location().unwrap(),
        url::Url::from_file_path(path).unwrap().as_str()
    );
}
