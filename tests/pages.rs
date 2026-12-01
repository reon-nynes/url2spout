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
