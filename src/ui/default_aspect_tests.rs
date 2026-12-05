use super::{appearance, egui, history_tests::fixture, App};
use egui::accesskit::{Action, ActionData, ActionRequest, NodeId, Role, Toggled, TreeUpdate};

struct SettingsUi(egui::Context);

impl SettingsUi {
    fn new() -> Self {
        let ctx = egui::Context::default();
        appearance::install(&ctx);
        ctx.enable_accesskit();
        Self(ctx)
    }

    fn frame(&self, app: &mut App, events: Vec<egui::Event>) -> TreeUpdate {
        self.0
            .run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1180., 740.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    app.top(ctx);
                    app.dialogs(ctx);
                },
            )
            .platform_output
            .accesskit_update
            .unwrap()
    }

    fn action(
        &self,
        app: &mut App,
        role: Role,
        label: &str,
        action: Action,
        data: Option<ActionData>,
    ) {
        let tree = self.frame(app, vec![]);
        let target = node_id(&tree, role, label);
        self.frame(
            app,
            vec![egui::Event::AccessKitActionRequest(ActionRequest {
                target,
                action,
                data,
            })],
        );
    }

    fn click(&self, app: &mut App, label: &str) {
        self.action(app, Role::Button, label, Action::Click, None);
    }

    fn set(&self, app: &mut App, label: &str, pixels: u32) {
        self.action(
            app,
            Role::SpinButton,
            label,
            Action::SetValue,
            Some(ActionData::NumericValue(pixels.into())),
        );
    }

    fn assert_locked(&self, app: &mut App, locked: bool) {
        let tree = self.frame(app, vec![]);
        let label = if locked {
            "Unlock aspect ratio"
        } else {
            "Lock aspect ratio"
        };
        let id = node_id(&tree, Role::Button, label);
        let node = &tree.nodes.iter().find(|(n, _)| *n == id).unwrap().1;
        assert_eq!(
            node.toggled(),
            Some(if locked {
                Toggled::True
            } else {
                Toggled::False
            })
        );
    }
}

fn node_id(tree: &TreeUpdate, role: Role, label: &str) -> NodeId {
    tree.nodes
        .iter()
        .find_map(|(id, node)| {
            (node.role() == role
                && (node.label() == Some(label)
                    || node.labelled_by().iter().any(|wanted| {
                        tree.nodes
                            .iter()
                            .any(|(id, n)| id == wanted && n.value() == Some(label))
                    })))
            .then_some(*id)
        })
        .unwrap_or_else(|| panic!("Missing Settings {role:?} {label}"))
}

fn dimensions(app: &App) -> [u32; 2] {
    let c = app.session.doc.defaults;
    [c.width, c.height]
}

#[test]
fn default_aspect_toggle_is_clean_and_scales_new_sources_only() {
    let (mut app, _dir) = fixture();
    app.drafts.get_mut(&1).unwrap().label = "Unapplied title".into();
    let drafts = app.drafts.clone();
    let sources = app.session.doc.sources.clone();
    let ui = SettingsUi::new();
    ui.click(&mut app, "Settings");
    ui.assert_locked(&mut app, false);
    ui.click(&mut app, "Lock aspect ratio");
    ui.assert_locked(&mut app, true);
    assert!(!app.session.is_dirty());
    ui.set(&mut app, "Width", 1600);
    assert_eq!(dimensions(&app), [1600, 900]);
    assert!(app.session.is_dirty());
    let candidate = app
        .session
        .doc
        .source_candidate("https://new.test", app.session.doc.defaults);
    assert_eq!(
        [candidate.canvas.width, candidate.canvas.height],
        [1600, 900]
    );
    ui.set(&mut app, "Height", 1080);
    assert_eq!(dimensions(&app), [1920, 1080]);
    assert!(!app.session.is_dirty());
    ui.click(&mut app, "Unlock aspect ratio");
    ui.assert_locked(&mut app, false);
    assert!(!app.session.is_dirty());
    ui.set(&mut app, "Height", 600);
    assert_eq!(dimensions(&app), [1920, 600]);
    assert!(app.drafts == drafts);
    assert!(app.session.doc.sources == sources);
}

#[test]
fn reopening_settings_keeps_the_original_default_ratio_after_rounding() {
    let (mut app, _dir) = fixture();
    let ui = SettingsUi::new();
    ui.click(&mut app, "Settings");
    ui.click(&mut app, "Lock aspect ratio");
    ui.set(&mut app, "Width", 77);
    assert_eq!(dimensions(&app), [77, 43]);
    ui.click(&mut app, "Close");
    assert!(!app.settings);
    ui.click(&mut app, "Settings");
    ui.assert_locked(&mut app, true);
    ui.set(&mut app, "Height", 1080);
    assert_eq!(dimensions(&app), [1920, 1080]);
    assert!(!app.session.is_dirty());
}
