use crate::language::Language;
use eframe::egui::{self, Response, TextureHandle, Ui, Vec2};

pub(super) struct Icons {
    new: TextureHandle,
    open: TextureHandle,
    save: TextureHandle,
    save_as: TextureHandle,
    close: TextureHandle,
}

impl Icons {
    pub fn new(ctx: &egui::Context) -> Self {
        macro_rules! icon {
            ($name:literal) => {
                crate::source_row::load_icon(
                    ctx,
                    $name,
                    include_bytes!(concat!("../../assets/coolicons/", $name, ".png")),
                )
            };
        }
        Self {
            new: icon!("file-plus"),
            open: icon!("folder-open"),
            save: icon!("save"),
            save_as: icon!("copy-plus"),
            close: icon!("close"),
        }
    }
}

pub(super) enum ProjectCommand {
    New,
    Open,
    Save,
    SaveAs,
}

fn square_button(ui: &mut Ui, icon: &TextureHandle, label: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.), egui::Sense::click());
    let style = ui.style().interact(&response);
    ui.painter().rect(
        rect,
        3.,
        style.weak_bg_fill,
        style.bg_stroke,
        egui::StrokeKind::Inside,
    );
    ui.painter().image(
        icon.id(),
        egui::Rect::from_center_size(rect.center(), Vec2::splat(16.)),
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
        style.fg_stroke.color,
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    response.on_hover_text(label)
}

pub(super) fn project_toolbar(
    ui: &mut Ui,
    icons: &Icons,
    l: Language,
    active: bool,
) -> Option<ProjectCommand> {
    use ProjectCommand::*;
    let mut action = None;
    for (command, icon, label, enabled) in [
        (New, &icons.new, l.t("New project", "新建工程"), true),
        (Open, &icons.open, l.t("Open project", "打开工程"), true),
        (Save, &icons.save, l.t("Save project", "保存工程"), active),
        (
            SaveAs,
            &icons.save_as,
            l.t("Save project as", "工程另存为"),
            active,
        ),
    ] {
        if ui
            .add_enabled_ui(enabled, |ui| square_button(ui, icon, label))
            .inner
            .clicked()
        {
            action = Some(command);
        }
    }
    action
}

pub(super) fn close_button(ui: &mut Ui, icons: &Icons, l: Language) -> Response {
    square_button(ui, &icons.close, l.t("Close", "关闭"))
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
