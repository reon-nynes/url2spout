use crate::{appearance, language::Language, runtime::Active, source::Source};
use eframe::egui::{self, Color32, Rect, Response, TextureHandle, Ui, Vec2};

#[derive(Debug, PartialEq, Eq)]
pub enum RowAction {
    Select(u64),
    Playback(u64),
    Duplicate(u64),
    Delete(u64),
}

pub struct RowIcons {
    play: TextureHandle,
    pause: TextureHandle,
    stop: TextureHandle,
    duplicate: TextureHandle,
    trash: TextureHandle,
}

pub(crate) fn load_icon(ctx: &egui::Context, name: &str, bytes: &[u8]) -> TextureHandle {
    let icon = eframe::icon_data::from_png_bytes(bytes).expect("bundled Coolicons PNG");
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [icon.width as usize, icon.height as usize],
        &icon.rgba,
    );
    ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
}

impl RowIcons {
    pub fn new(ctx: &egui::Context) -> Self {
        Self {
            play: load_icon(ctx, "play", include_bytes!("../assets/coolicons/play.png")),
            pause: load_icon(
                ctx,
                "pause",
                include_bytes!("../assets/coolicons/pause.png"),
            ),
            stop: load_icon(ctx, "stop", include_bytes!("../assets/coolicons/stop.png")),
            duplicate: load_icon(
                ctx,
                "copy-plus",
                include_bytes!("../assets/coolicons/copy-plus.png"),
            ),
            trash: load_icon(
                ctx,
                "trash-full",
                include_bytes!("../assets/coolicons/trash-full.png"),
            ),
        }
    }

    pub fn show_status(&self, ui: &mut Ui, l: Language, active: Option<&Active>) {
        let (icon, text, color) = self.source_state(ui, l, active);
        let galley = ui.painter().layout_no_wrap(
            text.into(),
            egui::TextStyle::Body.resolve(ui.style()),
            color,
        );
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(16. + 3. + galley.size().x, galley.size().y.max(16.)),
            egui::Sense::hover(),
        );
        paint_status(ui.painter(), rect.left_center(), icon, 16., galley, color);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text));
    }

    pub fn show_live_count(&self, ui: &mut Ui, l: Language, live: usize) {
        ui.colored_label(
            appearance::accent(ui.visuals().dark_mode),
            format!("{live} {}", l.t("live", "路正在输出")),
        );
    }

    fn source_state(
        &self,
        ui: &Ui,
        l: Language,
        active: Option<&Active>,
    ) -> (&TextureHandle, &'static str, Color32) {
        match active {
            None => (&self.stop, l.t("Stopped", "已停止"), appearance::muted(ui)),
            Some(a) if a.stats.failed != 0 => (
                &self.stop,
                l.t("Error", "错误"),
                ui.visuals().error_fg_color,
            ),
            Some(a) if a.paused => (
                &self.pause,
                l.t("Paused", "已暂停"),
                ui.visuals().warn_fg_color,
            ),
            Some(a) if a.stats.frames == 0 => {
                (&self.play, l.t("Loading", "加载中"), appearance::muted(ui))
            }
            Some(_) => (
                &self.play,
                l.t("Live", "输出中"),
                appearance::accent(ui.visuals().dark_mode),
            ),
        }
    }

    pub fn row(
        &self,
        ui: &mut Ui,
        l: Language,
        s: &Source,
        active: Option<&Active>,
        selected: bool,
    ) -> Option<RowAction> {
        let (_, row) = ui.allocate_space(egui::vec2(ui.available_width(), 52.));
        let id = ui.make_persistent_id(("source-row", s.id));
        let button_size = Vec2::splat(28.);
        let trash_rect =
            Rect::from_center_size(egui::pos2(row.right() - 20., row.center().y), button_size);
        let play_rect = trash_rect.translate(egui::vec2(-30., 0.));
        let duplicate_rect = play_rect.translate(egui::vec2(-30., 0.));
        let response = ui.interact(row, id, egui::Sense::click());
        let duplicate = ui.interact(duplicate_rect, id.with("duplicate"), egui::Sense::click());
        let playback = ui.interact(play_rect, id.with("playback"), egui::Sense::click());
        let delete = ui.interact(trash_rect, id.with("delete"), egui::Sense::click());
        let show_actions = ui.rect_contains_pointer(row)
            || response.has_focus()
            || duplicate.has_focus()
            || playback.has_focus()
            || delete.has_focus();
        let visuals = ui.style().interact_selectable(&response, selected);
        ui.painter().rect(
            row,
            visuals.corner_radius,
            visuals.weak_bg_fill,
            visuals.bg_stroke,
            egui::StrokeKind::Inside,
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, &s.label)
        });

        let mut bounds = row.shrink2(egui::vec2(9., 3.));
        if show_actions {
            bounds.max.x = duplicate_rect.left() - 4.;
        }
        let (icon, state, color) = self.source_state(ui, l, active);
        let title = ui.painter().layout_no_wrap(
            s.label.clone(),
            egui::FontId::proportional(15.),
            ui.visuals().strong_text_color(),
        );
        let font = egui::FontId::proportional(12.);
        let state_text = ui
            .painter()
            .layout_no_wrap(state.into(), font.clone(), color);
        let dimensions = ui.painter().layout_no_wrap(
            format!("{} × {}", s.canvas.width, s.canvas.height),
            font,
            appearance::muted(ui),
        );
        let size = 14.;
        let height = state_text.size().y.max(dimensions.size().y).max(size);
        let top = bounds.center().y - (title.size().y + height) / 2.;
        let center_y = top + title.size().y + height / 2.;
        let painter = ui
            .painter()
            .with_clip_rect(bounds.intersect(ui.clip_rect()));
        painter.galley(
            egui::pos2(bounds.left(), top),
            title,
            ui.visuals().text_color(),
        );
        let end = paint_status(
            &painter,
            egui::pos2(bounds.left(), center_y),
            icon,
            size,
            state_text,
            color,
        );
        painter.galley(
            egui::pos2(end + 8., center_y - dimensions.mesh_bounds.center().y),
            dimensions,
            appearance::muted(ui),
        );

        let (icon, label) = match active {
            None => (&self.play, l.t("Start output", "开始输出")),
            Some(a) if a.paused => (&self.play, l.t("Resume output", "恢复输出")),
            Some(_) => (&self.pause, l.t("Pause output", "暂停输出")),
        };
        if show_actions {
            let dark = ui.visuals().dark_mode;
            paint_button(ui, &duplicate, &self.duplicate, appearance::accent(dark));
            paint_button(ui, &playback, icon, appearance::accent(dark));
            let delete_color = if dark {
                Color32::from_rgb(255, 147, 141)
            } else {
                Color32::from_rgb(169, 49, 52)
            };
            paint_button(ui, &delete, &self.trash, delete_color);
        }
        let delete_label = l.t("Delete source", "删除来源");
        let duplicate_label = l.t("Duplicate source", "复制来源");
        crate::ui::status_hint(
            &response,
            l.t(
                "Select this source to see its preview and properties.",
                "选择此来源以查看预览和属性。",
            ),
        );
        crate::ui::status_hint(
            &duplicate,
            l.t(
                "Create a copy of this source with its current settings.",
                "使用当前设置创建此来源的副本。",
            ),
        );
        crate::ui::status_hint(&playback, label);
        crate::ui::status_hint(
            &delete,
            l.t(
                "Remove this source from the project.",
                "从工程中移除此来源。",
            ),
        );
        duplicate.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                format!("{duplicate_label} · {}", s.label),
            )
        });
        playback.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                format!("{label} · {}", s.label),
            )
        });
        delete.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                format!("{delete_label} · {}", s.label),
            )
        });
        if duplicate.on_hover_text(duplicate_label).clicked() {
            Some(RowAction::Duplicate(s.id))
        } else if playback.on_hover_text(label).clicked() {
            Some(RowAction::Playback(s.id))
        } else if delete.on_hover_text(delete_label).clicked() {
            Some(RowAction::Delete(s.id))
        } else if response.on_hover_text(&s.label).clicked() {
            Some(RowAction::Select(s.id))
        } else {
            None
        }
    }
}

fn paint_button(ui: &Ui, response: &Response, texture: &TextureHandle, accent: Color32) {
    let color = if response.is_pointer_button_down_on() || response.clicked() {
        let towards = if ui.visuals().dark_mode {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        accent.lerp_to_gamma(towards, 0.5)
    } else if response.hovered() || response.has_focus() {
        accent
    } else {
        appearance::muted(ui)
    };
    ui.painter().image(
        texture.id(),
        Rect::from_center_size(response.rect.center(), Vec2::splat(17.)),
        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
        color,
    );
}

// The font's line box includes uneven space above and below the visible glyphs,
// particularly with CJK fallback fonts. Align the icon and text by their ink.
fn paint_status(
    painter: &egui::Painter,
    left_center: egui::Pos2,
    icon: &TextureHandle,
    size: f32,
    text: std::sync::Arc<egui::Galley>,
    color: Color32,
) -> f32 {
    painter.image(
        icon.id(),
        Rect::from_center_size(left_center + egui::vec2(size / 2., 0.), Vec2::splat(size)),
        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
        color,
    );
    let x = left_center.x + size + 3.;
    let end = x + text.size().x;
    painter.galley(
        egui::pos2(x, left_center.y - text.mesh_bounds.center().y),
        text,
        color,
    );
    end
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2, Event, PointerButton, RawInput, Shape};
    #[test]
    fn status_icons_follow_visible_glyphs_in_rows_and_badges() {
        for (language, stopped) in [
            (Language::English, "Stopped"),
            (Language::Chinese, "已停止"),
        ] {
            let ctx = egui::Context::default();
            appearance::install(&ctx);
            let icons = RowIcons::new(&ctx);
            let source = Source::new(1, "https://one.test", Default::default());
            let output = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    icons.row(ui, language, &source, None, false);
                    icons.show_status(ui, language, None);
                    icons.show_live_count(ui, language, 1);
                });
            });
            let mut centers = Vec::new();
            let mut glyphs = Vec::new();
            for shape in output.shapes {
                match shape.shape {
                    Shape::Mesh(m) if m.texture_id == icons.stop.id() => {
                        centers.push(m.calc_bounds().center().y);
                    }
                    Shape::Mesh(m) => assert_ne!(m.texture_id, icons.play.id()),
                    Shape::Text(t) if t.galley.job.text == stopped => {
                        glyphs.push(t.pos.y + t.galley.mesh_bounds.center().y);
                    }
                    _ => {}
                }
            }
            assert_eq!((centers.len(), glyphs.len()), (2, 2));
            for (icon, text) in centers.into_iter().zip(glyphs) {
                assert!((icon - text).abs() <= 0.5);
            }
        }
    }

    #[test]
    fn focused_duplicate_button_accepts_enter_without_pointer_hover() {
        let ctx = egui::Context::default();
        let icons = RowIcons::new(&ctx);
        let source = Source::new(8, "https://other.test", Default::default());
        let frame = |events, focus| {
            let mut action = None;
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if focus {
                            let id = ui
                                .make_persistent_id(("source-row", source.id))
                                .with("duplicate");
                            ui.memory_mut(|m| m.request_focus(id));
                        }
                        action = icons.row(ui, Language::English, &source, None, false);
                    });
                },
            );
            action
        };
        frame(vec![], true);
        let key = Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        assert_eq!(frame(vec![key], false), Some(RowAction::Duplicate(8)));
    }

    #[test]
    fn diagnostics_keep_their_labels_and_colors_with_playback_icons() {
        let ctx = egui::Context::default();
        let icons = RowIcons::new(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut active = Active {
                    paused: false,
                    stats: Default::default(),
                };
                for (frames, failed, icon, text, color) in [
                    (0, 0, &icons.play, "加载中", appearance::muted(ui)),
                    (
                        1,
                        0,
                        &icons.play,
                        "输出中",
                        appearance::accent(ui.visuals().dark_mode),
                    ),
                    (1, 1, &icons.stop, "错误", ui.visuals().error_fg_color),
                ] {
                    active.stats.frames = frames;
                    active.stats.failed = failed;
                    let (actual, label, tint) =
                        icons.source_state(ui, Language::Chinese, Some(&active));
                    assert_eq!((actual.id(), label, tint), (icon.id(), text, color));
                }
            });
        });
    }

    #[test]
    fn icon_only_buttons_change_stroke_on_hover_and_press_in_both_themes() {
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let ctx = egui::Context::default();
            appearance::install(&ctx);
            ctx.set_theme(theme);
            let icons = RowIcons::new(&ctx);
            let source = Source::new(1, "https://one.test", Default::default());
            let frame = |events| {
                let output = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(240., 100.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            icons.row(ui, Language::English, &source, None, true);
                        });
                    },
                );
                let mut strokes = Vec::new();
                for shape in output.shapes {
                    match shape.shape {
                        Shape::Mesh(m)
                            if m.texture_id == icons.play.id()
                                || m.texture_id == icons.trash.id() =>
                        {
                            strokes.push(m.vertices[0].color);
                        }
                        Shape::Rect(r) => assert_ne!(r.rect.size(), Vec2::splat(28.)),
                        _ => {}
                    }
                }
                strokes
            };
            frame(Vec::new());
            let idle = frame(vec![Event::PointerMoved(pos2(40., 34.))]);
            assert_eq!(idle.len(), 2);
            for (index, pos) in [pos2(182., 34.), pos2(212., 34.)].into_iter().enumerate() {
                let hover = frame(vec![Event::PointerMoved(pos)]);
                let button = |pressed| Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                let pressed = frame(vec![button(true)]);
                assert_ne!(hover[index], idle[index]);
                assert_ne!(pressed[index], hover[index]);
                assert_ne!(pressed[index], idle[index]);
                assert_eq!(pressed[1 - index], idle[1 - index]);
                frame(vec![button(false)]);
            }
        }
    }

    #[test]
    fn hovering_and_clicking_actions_on_an_unselected_row() {
        let ctx = egui::Context::default();
        let icons = RowIcons::new(&ctx);
        let first = Source::new(1, "https://one.test", Default::default());
        let second = Source::new(2, "https://two.test", Default::default());
        let frame = |events, state: Option<bool>| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(240., 200.))),
                events,
                ..Default::default()
            };
            let active = state.map(|paused| Active {
                paused,
                stats: Default::default(),
            });
            let mut action = None;
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    action = icons.row(ui, Language::English, &first, None, true);
                    action = icons
                        .row(ui, Language::English, &second, active.as_ref(), false)
                        .or(action.take());
                });
            });
            let textures: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Mesh(m) => Some(m.texture_id),
                    _ => None,
                })
                .collect();
            (action, textures)
        };
        let playback = pos2(182., 89.);
        let duplicate = pos2(152., 89.);
        let trash = pos2(212., 89.);
        let outside = pos2(120., 176.);
        let away = || vec![Event::PointerMoved(outside)];
        let (_, hidden) = frame(away(), None);
        assert!(!hidden.contains(&icons.trash.id()));
        for (state, status, action) in [
            (None, &icons.stop, &icons.play),
            (Some(false), &icons.play, &icons.pause),
            (Some(true), &icons.pause, &icons.play),
        ] {
            let (_, hidden) = frame(away(), state);
            assert_eq!(hidden, [icons.stop.id(), status.id()]);
            let (_, shown) = frame(vec![Event::PointerMoved(playback)], state);
            assert_eq!(
                shown,
                [
                    icons.stop.id(),
                    status.id(),
                    icons.duplicate.id(),
                    action.id(),
                    icons.trash.id()
                ]
            );
        }
        for (pos, expected) in [
            (playback, RowAction::Playback(2)),
            (duplicate, RowAction::Duplicate(2)),
            (trash, RowAction::Delete(2)),
            (pos2(40., 89.), RowAction::Select(2)),
        ] {
            for pressed in [true, false] {
                let (action, _) = frame(
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                    Some(false),
                );
                if !pressed {
                    assert_eq!(action.as_ref(), Some(&expected));
                }
            }
            let (_, hidden) = frame(away(), Some(false));
            assert!(!hidden.contains(&icons.trash.id()));
        }
    }
}
