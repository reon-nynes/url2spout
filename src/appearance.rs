use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, TextStyle};

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let key = "Noto Sans SC";
    fonts.font_data.insert(
        key.into(),
        FontData::from_static(include_bytes!("../assets/fonts/NotoSansSC.ttf")).into(),
    );
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts.families.entry(family).or_default().push(key.into());
    }
    ctx.set_fonts(fonts);
    for dark in [false, true] {
        let theme = if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        };
        ctx.style_mut_of(theme, |style| {
            let v = &mut style.visuals;
            v.panel_fill = if dark {
                Color32::from_rgb(38, 43, 47)
            } else {
                Color32::from_rgb(252, 251, 248)
            };
            v.window_fill = v.panel_fill;
            v.widgets.noninteractive.fg_stroke.color = if dark {
                Color32::from_rgb(231, 237, 234)
            } else {
                Color32::from_rgb(36, 43, 42)
            };
            v.widgets.inactive.fg_stroke.color = v.widgets.noninteractive.fg_stroke.color;
            v.extreme_bg_color = if dark {
                Color32::from_rgb(29, 33, 36)
            } else {
                Color32::from_rgb(245, 244, 240)
            };
            v.selection.bg_fill = if dark {
                Color32::from_rgb(49, 71, 65)
            } else {
                Color32::from_rgb(207, 231, 220)
            };
            v.selection.stroke.color = accent(dark);
            v.widgets.inactive.weak_bg_fill = if dark {
                Color32::from_rgb(49, 55, 58)
            } else {
                Color32::from_rgb(237, 239, 233)
            };
            style.spacing.item_spacing = egui::vec2(8., 6.);
            style.spacing.button_padding = egui::vec2(10., 5.);
            style.spacing.interact_size.y = 27.;
            style
                .text_styles
                .insert(TextStyle::Heading, FontId::proportional(21.));
            style
                .text_styles
                .insert(TextStyle::Body, FontId::proportional(14.));
            style
                .text_styles
                .insert(TextStyle::Button, FontId::proportional(14.));
        });
    }
}
pub fn accent(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(142, 218, 201)
    } else {
        Color32::from_rgb(25, 105, 87)
    }
}
pub fn panel(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::side_top_panel(&ctx.style()).inner_margin(egui::Margin::symmetric(14, 10))
}
pub fn muted(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(170, 181, 180)
    } else {
        Color32::from_rgb(82, 97, 93)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_font_covers_chinese_labels_and_sender_fields() {
        let ctx = egui::Context::default();
        install(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            for font in [FontId::proportional(14.), FontId::monospace(14.)] {
                assert!(
                    ctx.fonts(|f| f.has_glyphs(&font, "网页来源属性设置简体中文输出演播室字幕"))
                );
            }
        });
    }
}
