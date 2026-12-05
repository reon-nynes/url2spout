use super::{appearance, egui, Language};
use egui::{text::LayoutJob, Response, TextFormat, Ui};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Click,
    Drag,
    ShiftDrag,
    Scroll,
    Type,
    Escape,
    Enter,
    Hover,
    Unavailable,
}

impl Action {
    fn label(self, l: Language) -> &'static str {
        match self {
            Self::Click => l.t("Click", "单击"),
            Self::Drag => l.t("Drag", "拖拽"),
            Self::ShiftDrag => l.t("Shift+Drag", "Shift+拖拽"),
            Self::Scroll => l.t("Scroll", "滚轮"),
            Self::Type => l.t("Type", "输入"),
            Self::Enter => "Enter",
            Self::Escape => "Esc",
            Self::Hover => l.t("Hover", "悬停"),
            Self::Unavailable => l.t("Unavailable", "不可用"),
        }
    }
}

#[derive(Clone)]
struct Hint {
    hovered: bool,
    parts: Vec<(Action, String)>,
}

fn id() -> egui::Id {
    egui::Id::new("workspace-action-hint")
}

pub(super) fn clear(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<Hint>(id()));
}

pub(super) fn actions(response: &Response, parts: &[(Action, &str)]) {
    let hovered = response.contains_pointer() || response.dragged();
    if !hovered && !response.has_focus() {
        return;
    }
    response.ctx.data_mut(|data| {
        if hovered || data.get_temp::<Hint>(id()).is_none_or(|old| !old.hovered) {
            let parts = parts
                .iter()
                .map(|(action, text)| {
                    (
                        if response.enabled() {
                            *action
                        } else {
                            Action::Unavailable
                        },
                        (*text).to_owned(),
                    )
                })
                .collect();
            data.insert_temp(id(), Hint { hovered, parts });
        }
    });
}

fn formatted(ui: &Ui, l: Language, parts: &[(Action, String)]) -> LayoutJob {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let accent = TextFormat::simple(font.clone(), appearance::accent(ui.visuals().dark_mode));
    let normal = TextFormat::simple(font, appearance::muted(ui));
    let mut job = LayoutJob::default();
    for (index, (action, text)) in parts.iter().enumerate() {
        if index != 0 {
            job.append("     ", 0., normal.clone());
        }
        job.append(action.label(l), 0., accent.clone());
        job.append("  ", 0., normal.clone());
        job.append(text, 0., normal.clone());
    }
    job
}

pub(super) fn show(ui: &mut Ui, l: Language) {
    if let Some(hint) = ui.ctx().data(|data| data.get_temp::<Hint>(id())) {
        let job = formatted(ui, l, &hint.parts);
        let tooltip = job.text.clone();
        ui.add(egui::Label::new(job).truncate())
            .on_hover_text(tooltip);
    } else {
        let text = l.t(
            "Hover over a tool or control for help",
            "将鼠标移到工具或控件上查看操作提示",
        );
        ui.add(egui::Label::new(egui::RichText::new(text).color(appearance::muted(ui))).truncate());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gestures_precede_their_explanations_in_both_themes_and_languages() {
        for dark in [false, true] {
            let ctx = egui::Context::default();
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for l in [Language::Chinese, Language::English] {
                        let parts = [
                            (Action::Drag, "one".into()),
                            (Action::ShiftDrag, "two".into()),
                        ];
                        let job = formatted(ui, l, &parts);
                        let colored: Vec<_> = job
                            .sections
                            .iter()
                            .filter(|s| s.format.color == appearance::accent(dark))
                            .map(|s| &job.text[s.byte_range.clone()])
                            .collect();
                        assert_eq!(colored, [Action::Drag.label(l), Action::ShiftDrag.label(l)]);
                        assert!(job.text.starts_with(Action::Drag.label(l)));
                        assert!(
                            job.text.find("one").unwrap()
                                < job.text.find(Action::ShiftDrag.label(l)).unwrap()
                        );
                        assert!(job.text.ends_with("two"));
                    }
                });
            });
        }
    }
}
