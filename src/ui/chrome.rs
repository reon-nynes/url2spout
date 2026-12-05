use crate::language::Language;
use eframe::egui::{self, Response, TextureHandle, Ui, Vec2};
use std::collections::HashMap;

pub(super) struct Icons(HashMap<&'static str, TextureHandle>);

impl Icons {
    pub fn new(ctx: &egui::Context) -> Self {
        macro_rules! icons {
            ($($name:literal),+ $(,)?) => {
                Self(HashMap::from([$(
                    ($name, crate::source_row::load_icon(
                        ctx,
                        $name,
                        include_bytes!(concat!("../../assets/coolicons/", $name, ".png")),
                    )),
                )+]))
            };
        }
        icons!(
            "file-plus",
            "folder-open",
            "save",
            "save-plus",
            "close",
            "main-tool",
            "cursor-click",
            "link",
            "link-break",
            "square-expand",
            "reload",
            "eye-off",
            "eye",
            "link-horizontal",
            "copy-alt-1",
            "copy-plus",
            "pause",
            "play",
            "stop",
            "undo",
            "redo",
            "settings",
            "power",
        )
    }

    pub(super) fn button(
        &self,
        ui: &mut Ui,
        key: &str,
        label: &str,
        hint: &str,
        selected: bool,
        enabled: bool,
    ) -> Response {
        let response = ui.add_enabled(enabled, |ui: &mut Ui| {
            let (rect, response) = ui.allocate_exact_size(Vec2::splat(27.), egui::Sense::click());
            let mut style = ui.style().interact_selectable(&response, selected);
            let dark = ui.visuals().dark_mode;
            let red = if dark {
                egui::Color32::from_rgb(255, 156, 152)
            } else {
                egui::Color32::from_rgb(163, 55, 58)
            };
            let link = matches!(key, "link" | "link-break");
            if link {
                style.weak_bg_fill = egui::Color32::TRANSPARENT;
                style.bg_stroke = egui::Stroke::NONE;
                style.fg_stroke.color = if key == "link-break" {
                    red
                } else if dark {
                    egui::Color32::from_rgb(125, 212, 150)
                } else {
                    egui::Color32::from_rgb(47, 123, 70)
                };
            } else if key == "cursor-click" && selected {
                style.weak_bg_fill = if dark {
                    egui::Color32::from_rgb(102, 62, 64)
                } else {
                    egui::Color32::from_rgb(251, 218, 217)
                };
                style.fg_stroke.color = red;
            }
            let outline = if response.has_focus() && !link {
                egui::Stroke::new(2.0_f32, ui.visuals().selection.stroke.color)
            } else {
                style.bg_stroke
            };
            ui.painter().rect(
                rect,
                3.,
                style.weak_bg_fill,
                outline,
                egui::StrokeKind::Inside,
            );
            let icon_size = if link && response.has_focus() {
                21.0
            } else {
                18.0
            };
            ui.painter().image(
                self.0[key].id(),
                egui::Rect::from_center_size(rect.center(), Vec2::splat(icon_size)),
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                style.fg_stroke.color,
            );
            response.widget_info(|| {
                if selected
                    || matches!(
                        key,
                        "main-tool" | "cursor-click" | "link" | "link-break" | "link-horizontal"
                    )
                {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::Button,
                        ui.is_enabled(),
                        selected,
                        label,
                    )
                } else {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
                }
            });
            response
        });
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_description(hint));
        super::status_hint(&response, hint);
        response.on_hover_text(hint).on_disabled_hover_text(hint)
    }
}

pub(super) enum ProjectCommand {
    New,
    Open,
    Save,
    SaveAs,
}

pub(super) fn project_toolbar(
    ui: &mut Ui,
    icons: &Icons,
    l: Language,
    active: bool,
) -> Option<ProjectCommand> {
    use ProjectCommand::*;
    let mut action = None;
    for (command, key, label, hint, enabled) in [
        (
            New,
            "file-plus",
            l.t("New project", "新建工程"),
            l.t("Create a new project.", "新建一个工程。"),
            true,
        ),
        (
            Open,
            "folder-open",
            l.t("Open project", "打开工程"),
            l.t("Open a project file.", "打开已有的工程文件。"),
            true,
        ),
        (
            Save,
            "save",
            l.t("Save project", "保存工程"),
            l.t("Save the current project.", "保存当前工程。"),
            active,
        ),
        (
            SaveAs,
            "save-plus",
            l.t("Save project as", "工程另存为"),
            l.t(
                "Save the current project to a new file.",
                "将当前工程另存为新文件。",
            ),
            active,
        ),
    ] {
        if icons.button(ui, key, label, hint, false, enabled).clicked() {
            action = Some(command);
        }
    }
    action
}

pub(super) fn close_button(ui: &mut Ui, icons: &Icons, l: Language) -> Response {
    icons.button(
        ui,
        "close",
        l.t("Close", "关闭"),
        l.t("Close this window.", "关闭此窗口。"),
        false,
        true,
    )
}

pub(super) fn window_heading(ui: &mut Ui, icons: &Icons, l: Language, title: &str) -> bool {
    ui.horizontal(|ui| {
        ui.strong(title);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            close_button(ui, icons, l).clicked()
        })
        .inner
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_color_is_on_the_glyph_only_and_pointer_selection_has_a_red_fill() {
        for dark in [false, true] {
            let ctx = egui::Context::default();
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let icons = Icons::new(&ctx);
            for (key, selected, enabled) in [
                ("cursor-click", true, true),
                ("link", true, true),
                ("link-break", false, true),
                ("link-break", false, false),
            ] {
                let mut rect = egui::Rect::NOTHING;
                let frame = ctx.run(Default::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        rect = icons
                            .button(ui, key, "Sync", "Match sizes.", selected, enabled)
                            .rect;
                    });
                });
                let background = frame.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.rect == rect => Some(r),
                    _ => None,
                });
                let mesh = frame
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Mesh(m) if m.texture_id == icons.0[key].id() => Some(m),
                        _ => None,
                    })
                    .unwrap();
                if key == "cursor-click" {
                    let fill = background.unwrap().fill;
                    assert!(fill.r() > fill.g() && fill.r() > fill.b());
                } else {
                    assert!(background.is_none_or(|r| r.fill.a() == 0 && r.stroke.is_empty()));
                    assert!(!mesh.vertices.is_empty());
                    for v in &mesh.vertices {
                        let c = v.color;
                        if key == "link" {
                            assert!(c.g() > c.r() && c.g() > c.b());
                        } else {
                            assert!(c.r() > c.g() && c.r() > c.b());
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn toolbar_buttons_expose_their_state_and_respect_keyboard_activation() {
        for key in [egui::Key::Enter, egui::Key::Space] {
            for enabled in [true, false] {
                let ctx = egui::Context::default();
                ctx.enable_accesskit();
                let icons = Icons::new(&ctx);
                let label = "Main";
                let hint = "Pan the preview.";
                let _ = ctx.run(Default::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        icons
                            .button(ui, "main-tool", label, hint, true, true)
                            .request_focus();
                    });
                });
                let input = egui::RawInput {
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                };
                let frame = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let r = icons.button(ui, "main-tool", label, hint, true, enabled);
                        assert_eq!(r.clicked(), enabled);
                        assert_eq!(r.rect.size(), Vec2::splat(27.));
                    });
                });
                let tree = frame.platform_output.accesskit_update.unwrap();
                let (_, node) = tree
                    .nodes
                    .iter()
                    .find(|(_, n)| n.label() == Some(label))
                    .unwrap();
                assert_eq!(node.role(), egui::accesskit::Role::Button);
                assert_eq!(node.toggled(), Some(egui::accesskit::Toggled::True));
                assert_eq!(node.description(), Some(hint));
                assert_eq!(node.is_disabled(), !enabled);
            }
        }
    }
}
