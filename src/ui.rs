mod project_session;
use crate::{
    project::{PreparedProject, ProjectDoc, ProjectStore},
    workspace_state::{AppPreferences, WorkspaceKey, WorkspaceState},
};
use project_session::*;
use std::path::Path;
mod chrome;
#[cfg(test)]
mod default_aspect_tests;
mod lifecycle;
mod output_tools;
mod page_input;
mod properties;
use properties::{confirmed, Field};
mod status;
use crate::native::PreviewPlacement;
use crate::workspace_state::{ViewPair, ViewPose};
use crate::{
    appearance,
    config::Config,
    history::{merge_replayed, Direction, Entry, History, Playback},
    language::Language,
    native::Api,
    output_geometry::{OutputView, Size, SizeEdit},
    runtime::Runtime,
    source::{Canvas, Source},
    source_row::{RowAction, RowIcons},
    transform,
    tray::Tray,
};
use eframe::egui::{self, Color32, RichText, Vec2, ViewportCommand};
use output_tools::ToolMode;
use status::Action;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

const COMPACT_WIDTH: f32 = 1060.;

// Controls report help while they are drawn. The status panel reserves its
// space first, then paints the winning hint after the workspace is laid out.
pub(crate) fn status_hint(response: &egui::Response, text: &str) {
    status::actions(response, &[(Action::Click, text)]);
}
trait ActionHint {
    fn action_hint(self, hint: &str) -> Self;
}
impl ActionHint for egui::Response {
    fn action_hint(self, hint: &str) -> Self {
        status_hint(&self, hint);
        self
    }
}
pub fn run(api: &'static Api) -> i32 {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("url2spout")
            .with_inner_size([1180., 740.])
            .with_min_inner_size([840., 520.]),
        ..Default::default()
    };
    match eframe::run_native(
        "url2spout",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(api, cc)))),
    ) {
        Ok(()) => 0,
        Err(e) => {
            let _ = rfd::MessageDialog::new()
                .set_title("url2spout")
                .set_description(e.to_string())
                .show();
            1
        }
    }
}
struct ShortcutInput {
    key: egui::Key,
    modifiers: egui::Modifiers,
    editing: bool,
    modal: bool,
    drag: bool,
}

fn history_shortcut(input: ShortcutInput) -> Option<Direction> {
    let m = input.modifiers;
    if input.editing || input.modal || input.drag || !m.ctrl || m.alt || m.mac_cmd {
        return None;
    }
    match (input.key, m.shift) {
        (egui::Key::Z, false) => Some(Direction::Undo),
        (egui::Key::Y, false) | (egui::Key::Z, true) => Some(Direction::Redo),
        _ => None,
    }
}

fn editing_text(ctx: &egui::Context) -> bool {
    ctx.memory(|m| m.focused())
        .is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some())
}

fn take_history_commands(ctx: &egui::Context, modal: bool, drag: bool) -> Vec<Direction> {
    let editing = editing_text(ctx);
    let mut commands = Vec::new();
    ctx.input_mut(|i| {
        i.events.retain(|event| {
            if let egui::Event::Key {
                key,
                modifiers,
                pressed: true,
                ..
            } = event
            {
                if let Some(dir) = history_shortcut(ShortcutInput {
                    key: *key,
                    modifiers: *modifiers,
                    editing,
                    modal,
                    drag,
                }) {
                    commands.push(dir);
                    return false;
                }
            }
            true
        })
    });
    commands
}

struct App {
    cache_job: Option<std::thread::JoinHandle<bool>>,
    config: AppPreferences,
    session: ProjectSession,
    workspace: Option<WorkspaceState>,
    hwnd: isize,
    file: PathBuf,

    runtime: Runtime,
    selected: Option<u64>,
    drafts: BTreeMap<u64, Source>,
    aspect_locks: BTreeMap<String, [Option<AspectLock>; 2]>,
    default_aspect_lock: Option<AspectLock>,
    history: History,
    adding: bool,
    new_address: String,
    settings: bool,
    properties: bool,
    delete_target: Option<u64>,
    row_icons: RowIcons,
    chrome: chrome::Icons,
    notice: String,
    tray: Option<Tray>,
    hidden: bool,
    quitting: bool,
    resize_owner: Option<u64>,
    tool: ToolMode,
    browser_pointer: bool,
    scale_edit: Option<u64>,
    page_input: page_input::PageInput,
    input_target: Option<page_input::InputTarget>,
    fallback_views: BTreeMap<WorkspaceKey, BTreeMap<String, ViewPair>>,
    transform: transform::Transform,
    preview: Option<egui::TextureHandle>,
    placed: Option<(u64, PreviewPlacement)>,
    last_preview: Option<(u64, OutputView, u64)>,
    next_preview: Instant,
    next_stats: Instant,
    metrics: Option<std::fs::File>,
    started: Instant,
    preview_reads: u64,
    gesture_started: Option<Instant>,
    gesture_duration_us: Option<u128>,
    gesture_offers: u64,
}
impl App {
    fn new(api: &'static Api, cc: &eframe::CreationContext<'_>) -> Self {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let ctx = &cc.egui_ctx;
        appearance::install(ctx);
        let hwnd = cc
            .window_handle()
            .ok()
            .and_then(|h| match h.as_raw() {
                RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
                _ => None,
            })
            .unwrap_or(0);
        let file = Config::path();
        let (workspace, notice) = match WorkspaceState::load(file.parent().unwrap()) {
            Ok(state) => (Some(state), String::new()),
            Err(error) => (None, error),
        };
        let config = workspace
            .as_ref()
            .map(WorkspaceState::preferences)
            .unwrap_or_default();
        let recent = workspace
            .as_ref()
            .and_then(|w| w.last_project())
            .map(Path::to_owned);
        let metrics = std::env::var_os("URL2SPOUT_BENCHMARK")
            .and_then(|_| std::fs::File::create(file.with_file_name("metrics.tsv")).ok());
        let mut app = Self {
            cache_job: None,
            hwnd,
            metrics,
            started: Instant::now(),
            preview_reads: 0,
            gesture_started: None,
            gesture_duration_us: None,
            gesture_offers: 0,
            config,
            file,
            session: ProjectSession::home(),
            workspace,
            runtime: Runtime {
                api,
                active: BTreeMap::new(),
            },
            selected: None,
            drafts: BTreeMap::new(),
            aspect_locks: BTreeMap::new(),
            default_aspect_lock: None,
            history: History::default(),
            adding: false,
            new_address: String::new(),
            settings: false,
            properties: false,
            delete_target: None,
            row_icons: RowIcons::new(ctx),
            chrome: chrome::Icons::new(ctx),
            notice,
            tray: None,
            hidden: false,
            quitting: false,
            resize_owner: None,
            tool: ToolMode::default(),
            browser_pointer: false,
            scale_edit: None,
            page_input: Default::default(),
            input_target: None,
            fallback_views: BTreeMap::new(),
            transform: transform::Transform::default(),
            preview: None,
            placed: None,
            last_preview: None,
            next_preview: Instant::now(),
            next_stats: Instant::now(),
        };
        app.init_tray(ctx);
        app.start_project(recent, ctx);
        app
    }
    fn start_project(&mut self, recent: Option<PathBuf>, ctx: &egui::Context) {
        // An unsaved project has no file and does not replace the recent path.
        // Start with it so even a missing recent file leaves an editable workspace.
        match ProjectDoc::new_unnamed() {
            Ok(doc) => self.session = ProjectSession::active(doc, None),
            Err(e) => self.notice = e,
        }
        if recent.is_some() {
            self.open_selection(recent, false, ctx);
        }
    }
    fn init_tray(&mut self, ctx: &egui::Context) {
        if self.tray.is_none() {
            match Tray::new(ctx, self.hwnd, self.config.language) {
                Ok(t) => self.tray = Some(t),
                Err(e) => self.notice = e,
            }
        }
    }
    fn finish_gesture_metric(&mut self) {
        if let Some(start) = self.gesture_started.take() {
            self.gesture_duration_us = Some(start.elapsed().as_micros());
        }
    }
    fn cancel_resize(&mut self) {
        self.finish_gesture_metric();
        if let Some(id) = self.scale_edit.take() {
            if let (Some(draft), Some(source)) = (
                self.drafts.get_mut(&id),
                self.session.doc.sources.iter().find(|s| s.id == id),
            ) {
                draft.canvas.scale = source.canvas.scale;
            }
        }
        self.transform.cancel();
        if let Some(id) = self.resize_owner.take() {
            if self.runtime.active.contains_key(&id) {
                if let Some(s) = self.session.doc.sources.iter().find(|s| s.id == id) {
                    (self.runtime.api.end_resize)(id, s.into(), s.canvas.scale, 0);
                }
            }
        }
    }
    fn can_preview(&self, id: u64, minimized: bool) -> bool {
        self.runtime.active.contains_key(&id)
            && !self.config.energy_saving
            && !self.hidden
            && !minimized
    }
    fn gesture(&mut self, id: u64, event: transform::Gesture, minimized: bool) {
        use transform::Gesture::*;
        match event {
            Begin if self.can_preview(id, minimized) => {
                if self.metrics.is_some() {
                    self.gesture_started = Some(Instant::now());
                    self.gesture_offers = 0;
                }
                self.resize_owner = Some(id);
                (self.runtime.api.begin_resize)(id);
            }
            Update([w, h])
                if self.tool.view() == OutputView::Browser
                    && self.resize_owner == Some(id)
                    && self.can_preview(id, minimized) =>
            {
                if self.gesture_started.is_some() {
                    self.gesture_offers += 1;
                }
                if let Some(s) = self.session.doc.sources.iter().find(|s| s.id == id) {
                    (self.runtime.api.offer_viewport)(id, w, h, s.canvas.scale);
                }
            }
            Commit(size) => {
                self.finish_gesture_metric();
                self.resize_from_preview(id, size);
            }
            Cancel => self.cancel_resize(),
            _ => {}
        }
    }
    fn release_input(&mut self) {
        self.input_target = None;
        self.page_input
            .release(|id, e| self.runtime.api.input(id, e));
    }

    fn select(&mut self, id: Option<u64>) {
        self.release_input();
        self.flush_workspace();
        self.cancel_resize();
        self.selected = id;
        if let Some(source) = self.session.doc.sources.iter().find(|s| Some(s.id) == id) {
            self.drafts
                .entry(source.id)
                .or_insert_with(|| source.clone());
        }
        self.preview = None;
        self.last_preview = None;
        self.next_preview = Instant::now();
        self.delete_target = None;
    }
    fn toggle(&mut self, id: u64) {
        let state = if self.playback(id) == Playback::Stopped {
            Playback::Playing
        } else {
            Playback::Stopped
        };
        self.change_playback(id, state);
    }
    fn apply(&mut self) {
        self.finish_scale();
        self.cancel_resize();
        let Some(mut next) = self.selected.and_then(|id| self.drafts.get(&id)).cloned() else {
            return;
        };
        let Some(old) = self.session.doc.sources.iter().find(|s| s.id == next.id) else {
            return;
        };
        if let Err(error) = old.apply_property_sizes(&mut next) {
            self.notice = error;
            return;
        }
        if let Err(error) = self.commit_source(next, true) {
            self.notice = error;
        }
    }
    fn resize_from_preview(&mut self, id: u64, [width, height]: [u32; 2]) {
        let Some(mut next) = self
            .session
            .doc
            .sources
            .iter()
            .find(|s| s.id == id)
            .cloned()
        else {
            return;
        };
        let edit = SizeEdit::Resize(self.tool.view(), Size { width, height });
        if let Err(error) = next
            .edit_size(edit)
            .and_then(|_| self.commit_source(next, true))
        {
            self.cancel_resize();
            self.notice = error;
        }
    }
    fn commit_source(&mut self, next: Source, record: bool) -> Result<(), String> {
        if self.input_target.is_some_and(|t| t.id == next.id) {
            self.release_input();
        }
        let current = self
            .session
            .doc
            .sources
            .iter_mut()
            .find(|s| s.id == next.id)
            .ok_or("The source no longer exists.")?;
        let ending = self.resize_owner == Some(next.id);
        if ending {
            // Validate the final viewport size and page scale before releasing the hold.
            next.validate()?;
            self.resize_owner = None;
            (self.runtime.api.end_resize)(
                next.id,
                (&next).into(),
                next.canvas.scale,
                (*current != next).into(),
            );
        }
        if *current == next {
            return Ok(());
        }
        let stopped_replay = !record && !self.runtime.active.contains_key(&next.id);
        let missing = if stopped_replay {
            // Undo can restore a structurally valid document with an unavailable local file.
            next.validate_properties()?;
            Source::local_path(&next.resolved_url()?)?.filter(|path| !path.is_file())
        } else {
            None
        };
        if !ending && !stopped_replay {
            // A rename reopens the native page under the same source ID.
            if current.name.trim() != next.name.trim()
                && self.placed.is_some_and(|(id, _)| id == next.id)
            {
                (self.runtime.api.detach_preview)(next.id);
                self.placed = None;
            }
            self.runtime
                .apply(current, &next, self.session.doc.transparent)?;
        }
        if let Some(path) = missing {
            self.session.missing.insert(current.key.clone(), path);
        } else {
            self.session.missing.remove(&current.key);
        }
        let before = std::mem::replace(current, next);
        if let Some(draft) = self.drafts.get_mut(&before.id) {
            merge_replayed(draft, &before, current);
        }
        // A history replay that re-links sizes keeps today's observation point.
        // When splitting a linked pair, both sides start at its shared pose.
        let align = before.sizes_linked != current.sizes_linked && (before.sizes_linked || !record);
        let after = record.then(|| current.clone());
        self.last_preview = None;
        self.preview = None;
        self.next_preview = Instant::now();
        if align {
            self.align_poses(&before, self.pose(&before));
        }
        if let Some(after) = after {
            self.history.record(before, after);
        }
        Ok(())
    }
    fn replay(&mut self, dir: Direction) -> Result<(), String> {
        self.cancel_resize();
        let entry = self.history.peek(dir).cloned().ok_or("No history entry.")?;
        let result = match &entry {
            Entry::Edit { before, after } => {
                let next = match dir {
                    Direction::Undo => before,
                    Direction::Redo => after,
                };
                self.commit_source(next.clone(), false)
                    .map(|()| self.select(Some(next.id)))
            }
            _ => self.replay_lifecycle(&entry, dir),
        };
        if let Err(error) = result {
            self.notice.clone_from(&error);
            return Err(error);
        }
        self.history.advance(dir);
        Ok(())
    }
    fn history_modal(&self, ctx: &egui::Context) -> bool {
        self.session.pending.is_some()
            || self.adding
            || self.settings
            || self.delete_target.is_some()
            || (self.properties && ctx.screen_rect().width() < COMPACT_WIDTH)
    }

    fn run_history(&mut self, direction: Direction) {
        if self.history.peek(direction).is_some() {
            if let Err(error) = self.replay(direction) {
                self.notice = error;
            }
        }
    }

    fn top(&mut self, ctx: &egui::Context) {
        let l = self.config.language;
        egui::TopBottomPanel::top("tools")
            .frame(appearance::panel(ctx))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("url2spout").size(21.).strong());
                    ui.separator();
                    self.project_tools(ui, ctx);
                    ui.spacing_mut().item_spacing.x = 4.;
                    ui.separator();
                    let paused = self.runtime.active.values().any(|a| a.paused);
                    if self
                        .chrome
                        .button(
                            ui,
                            if paused { "play" } else { "pause" },
                            if paused {
                                l.t("Resume all", "全部恢复")
                            } else {
                                l.t("Pause all", "全部暂停")
                            },
                            if paused {
                                l.t("Resume all paused outputs", "恢复所有已暂停的输出")
                            } else {
                                l.t("Pause all running outputs", "暂停所有正在运行的输出")
                            },
                            false,
                            !self.runtime.active.is_empty(),
                        )
                        .clicked()
                    {
                        self.toggle_all_paused();
                    }
                    for (dir, icon, action, chord) in [
                        (Direction::Undo, "undo", l.t("Undo", "撤销"), "Ctrl+Z"),
                        (Direction::Redo, "redo", l.t("Redo", "重做"), "Ctrl+Y"),
                    ] {
                        let entry = self.history.peek(dir);
                        let target = entry.map(|e| {
                            let (id, fallback) = e.target();
                            self.session
                                .doc
                                .sources
                                .iter()
                                .find(|s| s.id == id)
                                .map_or(fallback, |s| s.label.as_str())
                        });
                        let hint = target.map_or_else(
                            || format!("{action} ({chord})"),
                            |label| format!("{action} {label} ({chord})"),
                        );
                        let enabled = entry.is_some()
                            && !self.history_modal(ctx)
                            && self.transform.pending_size().is_none()
                            && !editing_text(ctx);
                        if self
                            .chrome
                            .button(ui, icon, action, &hint, false, enabled)
                            .clicked()
                        {
                            self.run_history(dir);
                        }
                    }
                    if self
                        .chrome
                        .button(
                            ui,
                            "settings",
                            l.t("Settings", "设置"),
                            l.t("Open application and output settings", "打开应用与输出设置"),
                            false,
                            true,
                        )
                        .clicked()
                    {
                        self.settings = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self
                            .chrome
                            .button(
                                ui,
                                "power",
                                l.t("Quit application", "彻底退出"),
                                l.t("Stop all outputs and quit", "停止全部输出并退出"),
                                false,
                                true,
                            )
                            .clicked()
                        {
                            self.quit(ctx);
                        }
                    });
                });
            });
    }
    fn list(&mut self, ctx: &egui::Context) {
        let l = self.config.language;
        let compact = ctx.screen_rect().width() < COMPACT_WIDTH;
        egui::SidePanel::left("sources")
            .frame(appearance::panel(ctx))
            .default_width(if compact { 182. } else { 219. })
            .width_range(160.0..=285.)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let title = self
                        .session
                        .path
                        .as_deref()
                        .and_then(Path::file_name)
                        .map(|n| n.to_string_lossy())
                        .unwrap_or_else(|| l.t("Untitled", "未命名工程").into());
                    ui.strong(format!(
                        "{title}{}",
                        if self.session.is_dirty() { " *" } else { "" }
                    ));
                    ui.colored_label(
                        appearance::muted(ui),
                        self.session.doc.sources.len().to_string(),
                    );
                });
                ui.add_space(5.);
                let add = ui.add_sized(
                    [ui.available_width(), 30.],
                    egui::Button::new(l.t("+  Add source", "+  添加来源")),
                );
                status_hint(
                    &add,
                    l.t(
                        "Add a web page or local HTML file as a source.",
                        "添加网页或本地 HTML 文件作为来源。",
                    ),
                );
                if add.clicked() {
                    self.new_address.clear();
                    self.adding = true;
                }
                ui.add_space(6.);
                let mut action = None;
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for s in &self.session.doc.sources {
                        if let Some(clicked) = self.row_icons.row(
                            ui,
                            l,
                            s,
                            self.runtime.active.get(&s.id),
                            self.selected == Some(s.id),
                        ) {
                            action = Some(clicked);
                        }
                        if let Some(path) = self.session.missing.get(&s.key) {
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                l.t("HTML file missing", "HTML 文件缺失"),
                            )
                            .on_hover_text(path.display().to_string());
                        }
                    }
                });
                match action {
                    Some(RowAction::Select(id)) => self.select(Some(id)),
                    Some(RowAction::Playback(id)) => {
                        if let Some(active) = self.runtime.active.get(&id) {
                            self.change_playback(
                                id,
                                if active.paused {
                                    Playback::Playing
                                } else {
                                    Playback::Paused
                                },
                            );
                        } else {
                            self.toggle(id);
                        }
                    }
                    Some(RowAction::Delete(id)) => self.delete_target = Some(id),
                    Some(RowAction::Duplicate(id)) => {
                        if let Some(copy) = self.session.doc.duplicate(id) {
                            self.record_insertion(copy);
                        }
                    }
                    None => {}
                }
            });
    }
    fn inspector(&mut self, ctx: &egui::Context) {
        if self.selected.is_none() {
            return;
        }
        let compact = ctx.screen_rect().width() < COMPACT_WIDTH;
        if compact && !self.properties && self.scale_edit.is_some() {
            self.finish_scale();
        }
        if compact {
            if self.properties {
                let mut open = true;
                egui::Window::new(self.config.language.t("Properties", "属性"))
                    .id("compact-properties".into())
                    .title_bar(false)
                    .resizable(false)
                    .anchor(egui::Align2::RIGHT_TOP, [-10., 59.])
                    .default_width(275.)
                    .show(ctx, |ui| {
                        ui.set_height((ctx.screen_rect().height() - 158.).max(190.));
                        open = !self.property_fields(ui, true);
                    });
                self.properties = open;
                if !open && self.scale_edit.is_some() {
                    self.finish_scale();
                }
            }
        } else {
            egui::SidePanel::right("inspector")
                .frame(appearance::panel(ctx))
                .default_width(278.)
                .width_range(248.0..=375.)
                .show(ctx, |ui| {
                    self.property_fields(ui, false);
                });
        }
    }
    fn property_fields(&mut self, ui: &mut egui::Ui, compact: bool) -> bool {
        let l = self.config.language;
        let Some(id) = self.selected else {
            return false;
        };
        let mut closed = false;
        ui.horizontal(|ui| {
            ui.strong(l.t("Properties", "属性"));
            if compact {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    closed = chrome::close_button(ui, &self.chrome, l).clicked();
                });
            }
        });
        ui.separator();
        let changed = self
            .selected
            .and_then(|id| self.drafts.get(&id))
            .is_some_and(|d| self.session.doc.sources.iter().find(|s| s.id == d.id) != Some(d));
        egui::TopBottomPanel::bottom("apply-bar").show_inside(ui, |ui| {
            ui.add_space(5.);
            let color = appearance::accent(ui.visuals().dark_mode);
            let text = RichText::new(l.t("Apply changes", "应用更改"))
                .strong()
                .color(ui.visuals().extreme_bg_color);
            let apply = ui.add_enabled(
                changed,
                egui::Button::new(text)
                    .fill(color)
                    .min_size(egui::vec2(ui.available_width(), 32.)),
            );
            status_hint(
                &apply,
                l.t(
                    "Apply these property changes to the selected source.",
                    "将属性更改应用到所选来源。",
                ),
            );
            if apply.clicked() {
                self.apply();
            }
        });
        let mut enter_field = None;
        let mut scale_control = None;
        let Some(draft) = self.drafts.get_mut(&id) else {
            return closed;
        };
        let active_name = self.runtime.active.get(&id).map(|a| a.stats.name());
        let configured_name = self
            .session
            .doc
            .sources
            .iter()
            .find(|s| s.id == id)
            .map_or("", |s| s.name.trim());
        let copy_name = active_name.as_deref().unwrap_or(configured_name);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(6.);
                ui.strong(l.t("Web page", "网页"));
                let label = field(ui, l.t("Display name", "显示名称"), &mut draft.label);
                if confirmed(&label) {
                    enter_field = Some(Field::Label);
                }
                status::actions(
                    &label,
                    &[
                        (
                            Action::Type,
                            l.t(
                                "Name this source in the project list.",
                                "设置工程来源列表中显示的名称。",
                            ),
                        ),
                        (Action::Enter, l.t("Apply this field", "应用当前字段")),
                    ],
                );
                let address = field(
                    ui,
                    l.t("URL or local file", "网址或本地文件"),
                    &mut draft.address,
                );
                if confirmed(&address) {
                    enter_field = Some(Field::Address);
                }
                status::actions(
                    &address,
                    &[
                        (
                            Action::Type,
                            l.t(
                                "Enter the web address or file path for this source.",
                                "输入此来源的网址或文件路径。",
                            ),
                        ),
                        (Action::Enter, l.t("Apply this field", "应用当前字段")),
                    ],
                );
                let choose = ui.small_button(l.t("Choose HTML file…", "选择 HTML 文件…"));
                status_hint(
                    &choose,
                    l.t(
                        "Browse for a local HTML page to display.",
                        "浏览并选择要显示的本地 HTML 网页。",
                    ),
                );
                if choose.clicked() {
                    if let Some(p) = html_file(l) {
                        draft.address = p;
                    }
                }
                ui.add_space(6.);
                ui.separator();
                ui.strong(l.t("Output", "输出"));
                let sender_label = ui.colored_label(
                    appearance::muted(ui),
                    l.t("Spout sender name", "Spout 发送端名称"),
                );
                ui.horizontal(|ui| {
                    let edit_width =
                        (ui.available_width() - 28. - ui.spacing().item_spacing.x).max(1.);
                    let edit = ui
                        .add_sized(
                            [edit_width, 24.],
                            egui::TextEdit::singleline(&mut draft.name),
                        )
                        .labelled_by(sender_label.id);
                    if confirmed(&edit) {
                        enter_field = Some(Field::Sender);
                    }
                    status::actions(
                        &edit,
                        &[
                            (
                                Action::Type,
                                l.t(
                                    "Set the sender name to use when changes are applied.",
                                    "设置应用更改后使用的发送端名称。",
                                ),
                            ),
                            (Action::Enter, l.t("Apply this field", "应用当前字段")),
                        ],
                    );
                    let hint = if active_name.is_some() && copy_name.is_empty() {
                        l.t(
                            "Waiting for Spout to report the active sender name.",
                            "正在等候 Spout 返回实际发送端名称。",
                        )
                    } else if active_name.is_some() {
                        l.t(
                            "Copy the registered sender name for use in a Spout receiver.",
                            "复制已注册的发送端名称，以便在 Spout 接收端中使用。",
                        )
                    } else {
                        l.t(
                            "Copy the configured sender name for this stopped source.",
                            "复制此已停止来源的已配置发送端名称。",
                        )
                    };
                    if self
                        .chrome
                        .button(
                            ui,
                            "copy-alt-1",
                            l.t("Copy sender name", "复制发送端名称"),
                            hint,
                            false,
                            !copy_name.is_empty(),
                        )
                        .clicked()
                    {
                        ui.ctx().copy_text(copy_name.to_owned());
                    }
                });
                ui.add_space(5.);
                let browser = self.tool.view() == OutputView::Browser;
                ui.strong(if browser {
                    l.t("Browser dimensions", "浏览器尺寸")
                } else {
                    l.t("Stream dimensions", "流尺寸")
                });
                let lock = &mut self.aspect_locks.entry(draft.key.clone()).or_default()
                    [usize::from(!browser)];
                let (w, h) = if browser {
                    (&mut draft.canvas.width, &mut draft.canvas.height)
                } else {
                    (&mut draft.stream_size.width, &mut draft.stream_size.height)
                };
                if let Some(axis) = dimensions(ui, w, h, l, lock, &self.chrome) {
                    enter_field = Some(Field::Dimensions(
                        self.tool.view(),
                        lock.is_none().then_some(axis),
                    ));
                }
                if browser {
                    let (fps, scale) =
                        frame_settings(ui, &mut draft.canvas, l, appearance::muted(ui));
                    if confirmed(&fps) {
                        enter_field = Some(Field::Fps);
                    }
                    scale_control = Some((scale, draft.canvas.scale));
                }
                ui.separator();
                let css_header = egui::CollapsingHeader::new(l.t("Custom CSS", "自定义 CSS"))
                    .id_salt("source-css")
                    .show(ui, |ui| {
                        let editor = ui.add(
                            egui::TextEdit::multiline(&mut draft.css)
                                .desired_width(f32::INFINITY)
                                .desired_rows(5)
                                .code_editor(),
                        );
                        status::actions(
                            &editor,
                            &[(
                                Action::Type,
                                l.t(
                                    "Edit the CSS that will be applied to this page.",
                                    "编辑要应用到此网页的 CSS。",
                                ),
                            )],
                        );
                        let clear = ui.small_button(l.t("Clear CSS", "清除 CSS"));
                        status_hint(
                            &clear,
                            l.t(
                                "Remove this source’s custom CSS from the draft.",
                                "从草稿中移除此来源的自定义 CSS。",
                            ),
                        );
                        if clear.clicked() {
                            draft.css.clear();
                        }
                    });
                status_hint(
                    &css_header.header_response,
                    l.t(
                        "Show or hide this page’s custom CSS.",
                        "显示或隐藏此网页的自定义 CSS。",
                    ),
                );
            });
        if let Some((r, value)) = scale_control {
            let editing = r.dragged() || r.has_focus();
            if self.scale_edit == Some(id)
                && ui.input(|i| !i.focused || i.key_pressed(egui::Key::Escape))
            {
                if r.dragged() {
                    r.ctx.stop_dragging();
                }
                self.cancel_resize();
            } else {
                if r.changed() && editing {
                    self.offer_scale(
                        id,
                        value,
                        ui.input(|i| i.viewport().minimized.unwrap_or(false)),
                    );
                }
                if self.scale_edit == Some(id) && (!editing || r.drag_stopped() || confirmed(&r)) {
                    self.finish_scale();
                } else if r.changed() && !editing {
                    self.apply_field(id, Field::Scale);
                }
            }
        }
        if let Some(field) = enter_field {
            self.apply_field(id, field);
        }
        closed
    }
    fn monitor(&mut self, ctx: &egui::Context) {
        let l = self.config.language;
        egui::CentralPanel::default()
            .frame(
                appearance::panel(ctx)
                    .fill(ctx.style().visuals.extreme_bg_color)
                    .inner_margin(16),
            )
            .show(ctx, |ui| {
                let Some(s) = self
                    .selected
                    .and_then(|id| self.session.doc.sources.iter().find(|s| s.id == id))
                    .cloned()
                else {
                    ui.centered_and_justified(|ui| {
                        let add = ui.button(l.t("Add your first web source", "添加第一个网页来源"));
                        status_hint(
                            &add,
                            l.t(
                                "Add a web address or a local HTML file.",
                                "添加网页地址或本地 HTML 文件。",
                            ),
                        );
                        if add.clicked() {
                            self.adding = true;
                        }
                    });
                    return;
                };
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let running = self.runtime.active.contains_key(&s.id);
                        let label = if running {
                            l.t("Stop output", "停止输出")
                        } else {
                            l.t("Start output", "开始输出")
                        };
                        let button = if running {
                            egui::Button::new(label)
                        } else {
                            egui::Button::new(
                                RichText::new(label).color(ui.visuals().extreme_bg_color),
                            )
                            .fill(appearance::accent(ui.visuals().dark_mode))
                        };
                        let output = ui.add(button);
                        status_hint(
                            &output,
                            if running {
                                l.t(
                                    "Stop sending this source to Spout.",
                                    "停止向 Spout 发送此来源。",
                                )
                            } else {
                                l.t(
                                    "Start sending this source to Spout.",
                                    "开始向 Spout 发送此来源。",
                                )
                            },
                        );
                        if output.clicked() {
                            self.toggle(s.id);
                        }
                        if ctx.screen_rect().width() < COMPACT_WIDTH {
                            let properties = ui.button(l.t("Properties", "属性"));
                            status_hint(
                                &properties,
                                l.t(
                                    "Show or hide this source’s properties.",
                                    "显示或隐藏此来源的属性。",
                                ),
                            );
                            if properties.clicked() {
                                self.properties = !self.properties;
                            }
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(&s.label).size(21.).strong())
                                    .truncate(),
                            )
                            .on_hover_text(&s.label);
                        });
                    });
                });
                let size = match self.tool.view() {
                    OutputView::Browser => s.browser_size(),
                    OutputView::Stream => s.stream_size,
                };
                let [width, height] = self
                    .transform
                    .pending_size()
                    .unwrap_or([size.width, size.height]);
                ui.horizontal(|ui| {
                    self.row_icons
                        .show_status(ui, l, self.runtime.active.get(&s.id));
                    ui.colored_label(
                        appearance::muted(ui),
                        format!("{} × {}   ·   {} fps", width, height, s.canvas.fps),
                    );
                });
                ui.add_space(4.);
                ui.separator();
                self.output_toolbar(ui, &s);
                let view = self.tool.view();
                let size = match view {
                    OutputView::Browser => s.browser_size(),
                    OutputView::Stream => s.stream_size,
                };
                let mut pose = self.pose(&s);
                let old_pose = pose;
                let active = self.runtime.active.get(&s.id);
                if let Some(a) = active {
                    let error = a.stats.error();
                    if !error.is_empty() {
                        ui.colored_label(ui.visuals().warn_fg_color, l.diagnostic(&error).as_ref());
                    }
                }
                let available = ui.available_size().max(Vec2::splat(1.));
                let dims = Vec2::new(size.width as f32, size.height as f32);
                let (area, _) = ui.allocate_exact_size(available, egui::Sense::hover());
                let blocked = self.history_modal(ctx) || ctx.memory(|m| m.any_popup_open());
                let (rect, gestures) = if blocked {
                    (
                        transform::page_rect(area, size, pose),
                        self.transform.cancel().into_iter().collect(),
                    )
                } else {
                    // A handle press can switch tools before this frame runs. Keep
                    // the same widget ID registered in both modes for egui hit testing.
                    if self.tool == ToolMode::BrowserPointer {
                        ui.interact(
                            area.intersect(ui.clip_rect()),
                            ui.id().with(("output-transform", s.id)),
                            egui::Sense::drag(),
                        );
                        (transform::page_rect(area, size, pose), Vec::new())
                    } else {
                        self.transform.interact(ui, s.id, area, size, &mut pose)
                    }
                };
                if !blocked {
                    let widget = ui.id().with(("output-transform", s.id));
                    if let Some(response) = ctx.read_response(widget) {
                        let clip = area.intersect(ui.clip_rect());
                        let handle = ctx
                            .pointer_hover_pos()
                            .is_some_and(|p| transform::visible_handle_at(rect, clip, p).is_some());
                        if handle || self.transform.pending_size().is_some() {
                            let resize = if view == OutputView::Stream {
                                l.t("Resize the stream independently", "独立调整流输出尺寸")
                            } else {
                                l.t("Resize the browser window", "调整浏览器窗口尺寸")
                            };
                            status::actions(
                                &response,
                                &[
                                    (Action::Drag, resize),
                                    (Action::ShiftDrag, l.t("Keep proportions", "保持宽高比")),
                                    (Action::Escape, l.t("Cancel resize", "取消调整")),
                                ],
                            );
                        } else if ctx.pointer_hover_pos().is_some_and(|p| rect.contains(p))
                            || response.dragged()
                        {
                            if self.tool == ToolMode::BrowserPointer {
                                status::actions(
                                    &response,
                                    &[
                                        (Action::Click, l.t("Interact with page", "与网页交互")),
                                        (Action::Type, l.t("Enter text", "输入文字")),
                                        (Action::Scroll, l.t("Scroll page", "滚动网页")),
                                        (Action::Escape, l.t("Return to Main", "返回主工具")),
                                    ],
                                );
                            } else {
                                status::actions(
                                    &response,
                                    &[
                                        (Action::Drag, l.t("Pan preview", "平移预览")),
                                        (Action::Scroll, l.t("Zoom preview", "缩放预览")),
                                    ],
                                );
                            }
                        }
                    }
                }
                let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
                let can_preview = self.can_preview(s.id, minimized);
                if self
                    .last_preview
                    .is_some_and(|(id, previous, _)| id != s.id || previous != view)
                {
                    self.preview = None;
                    self.last_preview = None;
                    self.next_preview = Instant::now();
                }
                let direct = if can_preview && !blocked {
                    let px = ctx.pixels_per_point();
                    let placement = PreviewPlacement::new(
                        view,
                        physical_rect(rect, px),
                        physical_rect(area.intersect(ui.clip_rect()), px),
                        px,
                        [
                            ui.visuals().panel_fill.to_array(),
                            appearance::accent(ui.visuals().dark_mode).to_array(),
                        ],
                    );
                    if self.placed != Some((s.id, placement)) {
                        let accepted = if self
                            .placed
                            .is_some_and(|(id, old)| id == s.id && old.view == view)
                        {
                            (self.runtime.api.move_preview)(s.id, placement) != 0
                        } else {
                            if let Some((old, _)) = self.placed.take() {
                                (self.runtime.api.detach_preview)(old);
                            }
                            (self.runtime.api.place_preview)(s.id, self.hwnd, placement) != 0
                        };
                        if !accepted && self.placed.is_some() {
                            (self.runtime.api.detach_preview)(s.id);
                        }
                        self.placed = accepted.then_some((s.id, placement));
                    }
                    self.placed.is_some()
                } else {
                    if let Some((id, _)) = self.placed.take() {
                        (self.runtime.api.detach_preview)(id);
                    }
                    false
                };
                if can_preview && !direct {
                    let a = active.unwrap();
                    let serial = match view {
                        OutputView::Browser => a.stats.browser_frames,
                        OutputView::Stream => a.stats.frames,
                    };
                    // Demand a fresh pixel capture only for a visible frozen
                    // browser thumbnail; there may be no first serial yet.
                    let demand = (self.resize_owner == Some(s.id) || a.paused)
                        && view == OutputView::Browser;
                    if (Some((s.id, view, serial)) != self.last_preview || demand)
                        && Instant::now() >= self.next_preview
                        && (serial > 0 || demand)
                    {
                        let scale = (640. / dims.x.max(dims.y)).min(1.);
                        let (w, h) = (
                            (dims.x * scale).round().max(1.) as u32,
                            (dims.y * scale).round().max(1.) as u32,
                        );
                        self.preview_reads += 1;
                        if let Some(bytes) = self.runtime.api.thumbnail(s.id, view, w, h) {
                            let img = egui::ColorImage::from_rgba_premultiplied(
                                [w as usize, h as usize],
                                &bytes,
                            );
                            if let Some(t) = &mut self.preview {
                                t.set(img, egui::TextureOptions::LINEAR);
                            } else {
                                self.preview = Some(ctx.load_texture(
                                    "selected-page",
                                    img,
                                    egui::TextureOptions::LINEAR,
                                ));
                            }
                            self.last_preview = Some((s.id, view, serial));
                        }
                        self.next_preview = Instant::now() + Duration::from_millis(100);
                    }
                }
                let page_scale = self
                    .scale_edit
                    .filter(|&id| id == s.id)
                    .and_then(|id| self.drafts.get(&id))
                    .map_or(s.canvas.scale, |d| d.canvas.scale);
                self.input_target = (self.tool == ToolMode::BrowserPointer
                    && !blocked
                    && can_preview
                    && active.is_some_and(|a| {
                        !a.paused && a.stats.failed == 0 && a.stats.browser_frames > 0
                    })
                    && (direct || self.preview.is_some()))
                .then(|| page_input::InputTarget {
                    pixels_per_point: ctx.pixels_per_point(),
                    id: s.id,
                    page: rect,
                    clip: area.intersect(ui.clip_rect()),
                    css: (dims / page_scale).round().max(Vec2::splat(1.)),
                });
                let painter = ui.painter_at(rect.intersect(area));
                painter.rect_filled(rect, 3., Color32::from_rgb(51, 57, 58));
                if can_preview && (direct || self.preview.is_some()) {
                    let side = 11.;
                    let visible = painter.clip_rect();
                    let row0 = ((visible.top() - rect.top()) / side).floor();
                    let col0 = ((visible.left() - rect.left()) / side).floor();
                    let mut row = row0 as i32;
                    let mut y = rect.top() + row0 * side;
                    while y < visible.bottom() {
                        let mut x = rect.left()
                            + col0 * side
                            + if (col0 as i32 + row) % 2 == 0 {
                                0.
                            } else {
                                side
                            };
                        while x < visible.right() {
                            painter.rect_filled(
                                egui::Rect::from_min_size(egui::pos2(x, y), Vec2::splat(side)),
                                0.,
                                Color32::from_rgb(60, 66, 67),
                            );
                            x += side * 2.;
                        }
                        y += side;
                        row += 1;
                    }
                    if !direct {
                        painter.image(
                            self.preview.as_ref().unwrap().id(),
                            rect,
                            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                            Color32::WHITE,
                        );
                    }
                } else {
                    let text = if active.is_none() {
                        l.t("Output stopped", "输出已停止")
                    } else if self.config.energy_saving {
                        l.t("Preview hidden", "预览已隐藏")
                    } else {
                        l.t("Waiting for a frame", "等待画面")
                    };
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        text,
                        egui::FontId::proportional(16.),
                        Color32::LIGHT_GRAY,
                    );
                }
                transform::paint(ui, area, rect, !direct);
                if old_pose != pose {
                    self.navigate(&s, pose);
                    ctx.request_repaint();
                }
                for event in gestures {
                    self.gesture(s.id, event, minimized);
                    ctx.request_repaint();
                }
            });
    }
    fn dialogs(&mut self, ctx: &egui::Context) {
        let l = self.config.language;
        if self.adding {
            let mut open = true;
            egui::Window::new(l.t("Add source", "添加来源"))
                .id("add-source".into())
                .title_bar(false)
                .resizable(false)
                .show(ctx, |ui| {
                    if chrome::window_heading(ui, &self.chrome, l, l.t("Add source", "添加来源"))
                    {
                        open = false;
                    }
                    field(
                        ui,
                        l.t("Web address or local HTML", "网址或本地 HTML 文件"),
                        &mut self.new_address,
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .button(l.t("Choose HTML file…", "选择 HTML 文件…"))
                            .clicked()
                        {
                            if let Some(p) = html_file(l) {
                                self.new_address = p;
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(l.t("Add source", "添加来源")).clicked() {
                                let trial = self
                                    .session
                                    .doc
                                    .source_candidate(&self.new_address, self.session.doc.defaults);
                                match trial.validate() {
                                    Ok(()) => {
                                        let id = self
                                            .session
                                            .doc
                                            .add(&self.new_address, self.session.doc.defaults);
                                        self.record_insertion(id);
                                        self.adding = false;
                                    }
                                    Err(e) => self.notice = e,
                                }
                            }
                        });
                    });
                });
            self.adding &= open;
        }
        if let Some(id) = self.delete_target {
            egui::Window::new(l.t("Delete this source?", "删除此来源？"))
                .id("delete-source".into())
                .title_bar(false)
                .resizable(false)
                .show(ctx, |ui| {
                    if chrome::window_heading(
                        ui,
                        &self.chrome,
                        l,
                        l.t("Delete this source?", "删除此来源？"),
                    ) {
                        self.delete_target = None;
                    }
                    if let Some(source) = self.session.doc.sources.iter().find(|s| s.id == id) {
                        ui.strong(&source.label);
                    }
                    ui.label(l.t(
                        "Its output will stop and its saved settings will be removed.",
                        "删除后将停止输出，并移除此来源的设置。",
                    ));
                    ui.horizontal(|ui| {
                        if ui.button(l.t("Cancel", "取消")).clicked() {
                            self.delete_target = None;
                        }
                        if ui.button(l.t("Delete source", "删除来源")).clicked() {
                            self.delete_target = None;
                            self.delete_source(id);
                        }
                    });
                });
        }
        if self.settings {
            let before = self.config;
            let was_transparent = self.session.doc.transparent;
            let mut open = true;
            egui::Window::new(l.t("Settings", "设置"))
                .id("global-settings".into())
                .title_bar(false)
                .show(ctx, |ui| {
                    if chrome::window_heading(ui, &self.chrome, l, l.t("Settings", "设置")) {
                        open = false;
                    }
                    // Reserve the scrollbar gutter so it cannot cover the dimension lock.
                    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
                    egui::ScrollArea::vertical()
                        .id_salt("settings-body")
                        .max_height(ui.available_height())
                        .auto_shrink([false, true])
                        .show(ui, |ui| self.settings_fields(ui, ctx));
                });
            self.settings = open;
            if self.config != before || self.session.doc.transparent != was_transparent {
                if before.language != self.config.language {
                    if let Some(tray) = &self.tray {
                        tray.set_language(self.config.language);
                    }
                }
                if self.session.doc.transparent != was_transparent {
                    for s in &self.session.doc.sources {
                        if self.runtime.active.contains_key(&s.id) {
                            self.runtime.api.css(s, self.session.doc.transparent);
                        }
                    }
                }
                if self.config.energy_saving {
                    self.preview = None;
                    self.last_preview = None;
                }
                self.schedule_workspace();
            }
        }
    }

    fn settings_fields(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let l = self.config.language;
        ui.horizontal(|ui| {
            ui.label(l.t("Language", "语言"));
            ui.selectable_value(&mut self.config.language, Language::English, "English");
            ui.selectable_value(&mut self.config.language, Language::Chinese, "简体中文");
        });
        ui.checkbox(&mut self.config.dark, l.t("Dark theme", "深色主题"))
            .action_hint(l.t(
                "Switch between the dark and light themes.",
                "切换深色与浅色主题。",
            ));
        ui.separator();
        ui.strong(l.t("Startup and output", "启动与输出"));
        ui.checkbox(
            &mut self.config.autostart,
            l.t(
                "Restart previously active sources on launch",
                "启动时恢复上次运行的来源",
            ),
        )
        .action_hint(l.t(
            "Restore sources that were running when this project closed.",
            "打开工程时恢复上次正在运行的来源。",
        ));

        ui.checkbox(
            &mut self.config.energy_saving,
            l.t("Disable preview to save resources", "关闭预览以节省资源"),
        )
        .action_hint(l.t(
            "Hide the local preview while Spout outputs keep running.",
            "隐藏本地预览；Spout 输出继续运行。",
        ));
        ui.label(l.t(
            "Closing the window keeps outputs running in the system tray.",
            "关闭窗口后，应用会继续在系统托盘中输出。",
        ));

        ui.separator();
        if self.session.active {
            ui.checkbox(
                &mut self.session.doc.transparent,
                l.t("Force transparent page background", "强制网页背景透明"),
            )
            .action_hint(l.t(
                "Override the page background with transparency.",
                "将网页背景设为透明。",
            ));
            ui.strong(l.t("New-source defaults", "新来源默认值"));
            let c = &mut self.session.doc.defaults;
            dimensions(
                ui,
                &mut c.width,
                &mut c.height,
                l,
                &mut self.default_aspect_lock,
                &self.chrome,
            );
            frame_settings(ui, c, l, appearance::muted(ui));
        } else {
            ui.label(l.t(
                "Create or open a project to change its output settings.",
                "新建或打开工程后，即可更改其输出设置。",
            ));
        }
        ui.separator();
        if ui
            .add_enabled(
                self.cache_job.is_none(),
                egui::Button::new(l.t("Clear browser cache", "清除浏览器缓存")),
            )
            .action_hint(l.t(
                "Clear cached browser resources for this edition.",
                "清除此版本的浏览器资源缓存。",
            ))
            .clicked()
        {
            let clear = self.runtime.api.clear_cache;
            self.begin_cache_clear(move || clear() != 0);
            ctx.request_repaint();
        }
        self.import_button(ui, ctx);
        if ui
            .button(l.t("Quit application", "彻底退出"))
            .action_hint(l.t("Stop all outputs and quit.", "停止全部输出并退出。"))
            .clicked()
        {
            self.quit(ctx);
        }
    }

    fn begin_cache_clear(&mut self, work: impl FnOnce() -> bool + Send + 'static) {
        if self.cache_job.is_none() {
            match std::thread::Builder::new()
                .name("browser-cache".into())
                .spawn(work)
            {
                Ok(job) => {
                    self.cache_job = Some(job);
                    self.notice = self
                        .config
                        .language
                        .t("Clearing browser cache…", "正在清除浏览器缓存…")
                        .into();
                }
                Err(e) => self.notice = e.to_string(),
            }
        }
    }
    fn poll_cache_clear(&mut self, ctx: &egui::Context) {
        if let Some(job) = &self.cache_job {
            if job.is_finished() {
                let ok = self.cache_job.take().unwrap().join().unwrap_or(false);
                self.notice = if ok {
                    "Browser cache cleared."
                } else {
                    "Could not clear browser cache."
                }
                .into();
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
    }

    fn quit(&mut self, ctx: &egui::Context) {
        self.request_action(PendingAction::Quit, ctx);
    }
}
// Both native hosts outlive the UI call. Finish the worker before returning to
// the host so it cannot call a browser that is shutting down.
impl Drop for App {
    fn drop(&mut self) {
        if let Some(job) = self.cache_job.take() {
            let _ = job.join();
        }
    }
}
impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let valid = self.tool == ToolMode::BrowserPointer
            && !self.history_modal(ctx)
            && !ctx.memory(|m| m.any_popup_open())
            && !self.config.energy_saving
            && !self.hidden
            && !raw.viewport().minimized.unwrap_or(false)
            && !raw.viewport().close_requested()
            && raw.screen_rect.is_none_or(|r| r == ctx.screen_rect());
        let target =
            self.input_target.filter(|t| {
                valid
                    && self.selected == Some(t.id)
                    && self.runtime.active.get(&t.id).is_some_and(|a| {
                        !a.paused && a.stats.failed == 0 && a.stats.browser_frames > 0
                    })
            });
        let was_focused = self.page_input.focused();
        let exit = self
            .page_input
            .route(raw, target, |id, e| self.runtime.api.input(id, e));
        if !was_focused && self.page_input.focused() {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        if exit
            || (self.tool == ToolMode::BrowserPointer
                && valid
                && target.is_none()
                && raw.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key {
                            key: egui::Key::Escape,
                            pressed: true,
                            ..
                        }
                    )
                }))
        {
            self.set_tool(ToolMode::BrowserMain);
        }
    }
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(tray) = &self.tray {
            if tray.restored.swap(false, Ordering::AcqRel) {
                self.hidden = false;
            }
            if tray.quit.swap(false, Ordering::AcqRel) {
                self.request_tray_quit(ctx);
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.init_tray(ctx);
            // Keep the window accessible if Windows could not register the icon.
            if self.tray.is_some() {
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                self.cancel_resize();
                self.flush_workspace();
                self.hidden = true;
                self.preview = None;
                self.last_preview = None;
            }
        }
        if ctx.input(|i| {
            !i.focused || i.viewport().minimized.unwrap_or(false) || i.viewport().close_requested()
        }) {
            self.cancel_resize();
        }
        if self.hidden || self.placed.is_some_and(|(id, _)| Some(id) != self.selected) {
            if let Some((id, _)) = self.placed.take() {
                (self.runtime.api.detach_preview)(id);
            }
        }
        self.poll_cache_clear(ctx);
        self.check_workspace_flush(ctx);
        if self.hidden {
            self.release_input();
            return;
        }
        ctx.set_theme(if self.config.dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        if (self.resize_owner.is_none() || self.placed.is_none())
            && Instant::now() >= self.next_stats
        {
            self.runtime.refresh();
            if let Some(file) = &mut self.metrics {
                use std::io::Write;
                for (&id, active) in &self.runtime.active {
                    let _ = writeln!(
                        file,
                        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                        self.started.elapsed().as_millis(),
                        id,
                        active.stats.frames,
                        active.stats.path,
                        self.preview_reads,
                        u8::from(self.placed.is_some_and(|(source, _)| source == id)),
                        self.gesture_duration_us.unwrap_or_default(),
                        self.gesture_offers
                    );
                }
            }
            self.next_stats = Instant::now() + Duration::from_millis(150);
        }
        for dir in take_history_commands(
            ctx,
            self.history_modal(ctx),
            self.transform.pending_size().is_some(),
        ) {
            self.run_history(dir);
        }
        status::clear(ctx);
        if self.session.pending.is_none() {
            self.top(ctx);
        }
        let mut hint_slot = None;
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            let l = self.config.language;
            if !self.notice.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(l.diagnostic(&self.notice).as_ref());
                    if ui.small_button(l.t("Dismiss", "关闭提示")).clicked() {
                        self.notice.clear();
                    }
                });
            }
            ui.horizontal(|ui| {
                let live = self
                    .runtime
                    .active
                    .values()
                    .filter(|a| !a.paused && a.stats.failed == 0 && a.stats.frames > 0)
                    .count();
                self.row_icons.show_live_count(ui, l, live);
                let details = self
                    .selected
                    .and_then(|id| self.runtime.active.get(&id))
                    .filter(|a| a.stats.frames > 0)
                    .map(|a| {
                        format!(
                            "{} · {} {}",
                            if a.stats.path == 1 {
                                "D3D11"
                            } else {
                                l.t("Pixel buffer", "像素缓冲")
                            },
                            l.t("Frames", "帧数"),
                            a.stats.frames
                        )
                    });
                let spout = ui.colored_label(appearance::muted(ui), "Spout2");
                let help = details
                    .as_deref()
                    .unwrap_or(l.t("Spout video output", "Spout 视频输出"));
                status::actions(&spout, &[(Action::Hover, help)]);
                spout.on_hover_text(help);
                ui.separator();
                hint_slot = Some(
                    ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(ui.available_rect_before_wrap())
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    ),
                );
            });
        });
        if self.session.pending.is_some() {
            self.release_input();
            if let Some((id, _)) = self.placed.take() {
                (self.runtime.api.detach_preview)(id);
            }
            self.project_prompt(ctx);
        } else if self.session.active {
            self.list(ctx);
            self.inspector(ctx);
            self.monitor(ctx);
            self.dialogs(ctx);
        } else {
            self.home(ctx);
            self.dialogs(ctx);
        }
        if let Some(mut slot) = hint_slot {
            status::show(&mut slot, self.config.language);
        }
        if self.history_modal(ctx)
            || ctx.memory(|m| m.any_popup_open())
            || self.input_target.is_none()
        {
            self.release_input();
        }
        self.check_workspace_flush(ctx);
        if !self.runtime.active.is_empty() {
            ctx.request_repaint_after(if self.config.energy_saving {
                Duration::from_secs(1)
            } else {
                Duration::from_millis(150)
            });
        }
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.release_input();
        self.cancel_resize();
        self.remember_running();
        self.flush_workspace();
    }
}
fn physical_rect(r: egui::Rect, px: f32) -> crate::native::PreviewRect {
    crate::native::PreviewRect(
        (r.left() * px).round() as _,
        (r.top() * px).round() as _,
        (r.right() * px).round() as _,
        (r.bottom() * px).round() as _,
    )
}
fn field(ui: &mut egui::Ui, name: &str, value: &mut String) -> egui::Response {
    let label = ui.colored_label(appearance::muted(ui), name);
    let edit = ui
        .add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY))
        .labelled_by(label.id);
    ui.add_space(5.);
    edit
}
fn html_file(l: Language) -> Option<String> {
    rfd::FileDialog::new()
        .set_title(l.t("Choose a local HTML file", "选择本地 HTML 文件"))
        .add_filter("HTML", &["html", "htm"])
        .pick_file()
        .map(|p| p.to_string_lossy().into_owned())
}
#[derive(Clone, Copy)]
struct AspectLock {
    original: [u32; 2],
    last: [u32; 2],
}

impl AspectLock {
    fn new(size: [u32; 2]) -> Self {
        Self {
            original: size,
            last: size,
        }
    }

    // A preset, preview resize, or undo may have replaced the draft dimensions.
    fn observe(&mut self, size: [u32; 2]) {
        if self.last != size {
            *self = Self::new(size);
        }
    }

    fn edit(&mut self, axis: usize, value: u32) -> [u32; 2] {
        let [w, h] = self.original.map(f64::from);
        let factor = (f64::from(value) / f64::from(self.original[axis]))
            .clamp(1. / w.min(h), 8192. / w.max(h));
        self.last = [w, h].map(|v| (v * factor).round() as u32);
        self.last
    }
}

fn dimensions(
    ui: &mut egui::Ui,
    width: &mut u32,
    height: &mut u32,
    l: Language,
    lock: &mut Option<AspectLock>,
    icons: &chrome::Icons,
) -> Option<usize> {
    let mut enter = None;
    let hint = appearance::muted(ui);
    let gap = ui.spacing().item_spacing.x;
    let field_width = ((ui.available_width() - 28. - 2. * gap) / 2.).max(1.);
    let mut size = [*width, *height];
    if let Some(ratio) = lock {
        ratio.observe(size);
    }
    let before = size;
    egui::Grid::new("manual-dimensions")
        .min_col_width(0.)
        .show(ui, |ui| {
            let labels = [l.t("Width", "宽度"), l.t("Height", "高度")]
                .map(|text| ui.colored_label(hint, text).id);
            ui.end_row();
            for (axis, value) in size.iter_mut().enumerate() {
                let edit = ui
                    .add_sized(
                        [field_width, 24.],
                        egui::DragValue::new(value).range(1..=8192).suffix(" px"),
                    )
                    .labelled_by(labels[axis]);
                if confirmed(&edit) {
                    enter = Some(axis);
                }
                status::actions(
                    &edit,
                    &[
                        (Action::Drag, l.t("Adjust the dimension", "调整尺寸")),
                        (Action::Click, l.t("Enter a pixel value", "输入像素值")),
                    ],
                );
            }
            let locked = lock.is_some();
            let label = if locked {
                l.t("Unlock aspect ratio", "解锁宽高比")
            } else {
                l.t("Lock aspect ratio", "锁定宽高比")
            };
            let help = if locked {
                l.t(
                    "Edit width and height independently.",
                    "分别编辑宽度和高度。",
                )
            } else {
                l.t(
                    "Keep the current proportions when editing width or height.",
                    "更改宽度或高度时保持当前宽高比。",
                )
            };
            if icons
                .button(ui, "link-horizontal", label, help, locked, true)
                .clicked()
            {
                *lock = (!locked).then(|| AspectLock::new(size));
            }
            ui.end_row();
        });
    if let Some(ratio) = lock {
        if let Some(axis) = (0..2).find(|&i| before[i] != size[i]) {
            size = ratio.edit(axis, size[axis]);
        }
    }
    ui.horizontal_wrapped(|ui| {
        for (label, w, h) in [
            ("720p", 1280, 720),
            ("1080p", 1920, 1080),
            (l.t("Portrait", "竖屏"), 720, 1280),
            ("4K", 3840, 2160),
        ] {
            let preset = ui.small_button(label);
            status_hint(
                &preset,
                &format!("{} {w} × {h} px", l.t("Set dimensions to", "将尺寸设为")),
            );
            if preset.clicked() {
                size = [w, h];
                if let Some(ratio) = lock {
                    *ratio = AspectLock::new(size);
                }
            }
        }
    });
    [*width, *height] = size;
    enter
}

fn frame_settings(
    ui: &mut egui::Ui,
    c: &mut Canvas,
    l: Language,
    hint: Color32,
) -> (egui::Response, egui::Response) {
    ui.columns(2, |col| {
        let fps_label = col[0].colored_label(hint, l.t("Frame rate", "帧率"));
        let fps = col[0]
            .add(
                egui::DragValue::new(&mut c.fps)
                    .range(1..=60)
                    .suffix(" fps"),
            )
            .labelled_by(fps_label.id);
        status::actions(
            &fps,
            &[(
                Action::Drag,
                l.t(
                    "Set the target number of frames per second.",
                    "设置每秒目标帧数。",
                ),
            )],
        );
        let scale_label = col[1].colored_label(hint, l.t("Page scale", "网页缩放"));
        let scale = col[1]
            .add(
                egui::DragValue::new(&mut c.scale)
                    .speed(0.1)
                    .range(0.5..=4.0)
                    .suffix("×"),
            )
            .labelled_by(scale_label.id);
        status::actions(
            &scale,
            &[(
                Action::Drag,
                l.t(
                    "Change the scale at which the browser renders page content.",
                    "更改浏览器渲染页面内容的缩放比例。",
                ),
            )],
        );
        (fps, scale)
    })
}

#[cfg(test)]
mod history_tests {
    use super::*;
    #[test]
    fn settings_scrollbar_and_content_stay_below_the_fixed_header() {
        let (mut app, _temp) = fixture();
        app.settings = true;
        let ctx = egui::Context::default();
        appearance::install(&ctx);
        ctx.enable_accesskit();
        let mut frame = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(640., 340.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| app.dialogs(ctx),
            )
            .platform_output
            .accesskit_update
            .unwrap()
        };
        let bounds = |tree: &egui::accesskit::TreeUpdate, label: &str| {
            tree.nodes
                .iter()
                .find_map(|(_, n)| {
                    (n.role() != egui::accesskit::Role::Window
                        && (n.label() == Some(label) || n.value() == Some(label)))
                    .then(|| n.bounds())
                    .flatten()
                })
                .unwrap_or_else(|| panic!("Missing {label}"))
        };
        for _ in 0..6 {
            frame(vec![]);
        }
        let before = frame(vec![]);
        let close = bounds(&before, "Close");
        let title = bounds(&before, "Settings");
        let language = bounds(&before, "English");
        let scrollbar = |tree: &egui::accesskit::TreeUpdate| {
            tree.nodes
                .iter()
                .filter_map(|(_, n)| n.bounds())
                .find(|r| {
                    r.width() <= 20. && r.height() > 100. && (close.x0..=close.x1).contains(&r.x0)
                })
                .expect("Missing vertical scrollbar track")
        };
        assert!(language.y0 >= close.y1.max(title.y1));
        assert!(scrollbar(&before).y0 >= close.y1.max(title.y1));
        let over_body = egui::pos2((language.x0 + 3.) as f32, (language.y1 + 20.) as f32);
        frame(vec![
            egui::Event::PointerMoved(over_body),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., -72.),
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        let after = frame(vec![]);
        assert_eq!(bounds(&after, "Close"), close);
        assert_eq!(bounds(&after, "Settings"), title);
        assert_eq!(scrollbar(&after).y0, scrollbar(&before).y0);
        assert!(
            bounds(&after, "English").y0 < language.y0,
            "Settings content did not scroll"
        );
        frame(vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., -1000.),
            modifiers: egui::Modifiers::NONE,
        }]);
        let bottom = frame(vec![]);
        let lock = bounds(&bottom, "Lock aspect ratio");
        assert!(
            lock.x1 <= scrollbar(&bottom).x0,
            "Settings scrollbar overlaps the aspect lock"
        );
    }

    #[test]
    fn aspect_lock_keeps_original_ratio_across_rounded_edits_and_external_resizes() {
        let mut lock = AspectLock::new([1920, 1080]);
        for _ in 0..8 {
            let rounded = lock.edit(0, 77);
            assert_eq!(rounded, [77, 43]);
            lock.observe(rounded);
            assert_eq!(lock.edit(1, 1080), [1920, 1080]);
        }
        lock.observe([720, 1280]);
        assert_eq!(lock.edit(1, 640), [360, 640]);
    }

    #[test]
    fn aspect_lock_stops_both_dimensions_when_either_reaches_a_limit() {
        let mut wide = AspectLock::new([1920, 1080]);
        assert_eq!(wide.edit(1, 8192), [8192, 4608]);
        assert_eq!(wide.edit(0, 1), [2, 1]);
        let mut tall = AspectLock::new([1, 8192]);
        assert_eq!(tall.edit(0, 500), [1, 8192]);
        assert_eq!(tall.edit(1, 1), [1, 8192]);
    }
    fn linked(w: u32, h: u32) -> crate::native::OutputSizes {
        crate::native::OutputSizes {
            browser_w: w,
            browser_h: h,
            stream_w: w,
            stream_h: h,
        }
    }
    use crate::{
        history::Direction::{Redo, Undo},
        native::test_backend::{Event, API, EVENTS},
    };

    pub(super) fn fixture() -> (App, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut doc = ProjectDoc::new_in(dir.path()).unwrap();
        doc.add("https://a.example", doc.defaults);
        doc.add("https://b.example", doc.defaults);
        let mut app = App {
            config: AppPreferences::default(),
            session: ProjectSession::active(doc, None),
            workspace: Some(WorkspaceState::load(dir.path()).unwrap()),
            file: dir.path().join("sources.json"),
            runtime: Runtime {
                api: &API,
                active: BTreeMap::new(),
            },
            selected: None,
            drafts: BTreeMap::new(),
            aspect_locks: BTreeMap::new(),
            default_aspect_lock: None,
            history: History::default(),
            adding: false,
            new_address: String::new(),
            settings: false,
            properties: false,
            delete_target: None,
            row_icons: RowIcons::new(&ctx),
            chrome: chrome::Icons::new(&ctx),
            notice: String::new(),
            tray: None,
            hidden: false,
            quitting: false,
            resize_owner: None,
            tool: ToolMode::default(),
            browser_pointer: false,
            scale_edit: None,
            page_input: Default::default(),
            input_target: None,
            fallback_views: BTreeMap::new(),
            transform: transform::Transform::default(),
            preview: None,
            placed: None,
            last_preview: None,
            next_preview: Instant::now(),
            next_stats: Instant::now(),
            metrics: None,
            started: Instant::now(),
            preview_reads: 0,
            gesture_started: None,
            gesture_duration_us: None,
            gesture_offers: 0,
            cache_job: None,
            hwnd: 0,
        };
        EVENTS.with_borrow_mut(Vec::clear);
        app.select(Some(1));
        (app, dir)
    }

    #[test]
    fn cache_clear_leaves_pause_and_stop_responsive() {
        use std::sync::mpsc;
        let (mut app, _dir) = fixture();
        app.change_playback(1, Playback::Playing);
        let (release, pending) = mpsc::channel();
        app.begin_cache_clear(move || pending.recv_timeout(Duration::from_secs(2)).is_ok());
        app.change_playback(1, Playback::Paused);
        assert_eq!(app.playback(1), Playback::Paused);
        app.change_playback(1, Playback::Stopped);
        assert_eq!(app.playback(1), Playback::Stopped);
        app.begin_cache_clear(|| panic!("started a second cache job"));
        release
            .send(())
            .expect("cache clear waited on the UI thread");
        let ctx = egui::Context::default();
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.cache_job.is_some() && Instant::now() < deadline {
            app.poll_cache_clear(&ctx);
            std::thread::yield_now();
        }
        assert_eq!(app.notice, "Browser cache cleared.");
    }

    #[test]
    fn lifecycle_history_restores_deleted_paused_source_and_prior_edits() {
        let (mut app, _temp) = fixture();
        let id = app
            .session
            .doc
            .add("https://new.example", app.session.doc.defaults);
        app.record_insertion(id);
        app.change_playback(id, Playback::Playing);
        app.drafts.get_mut(&id).unwrap().label = "overlay".into();
        app.apply();
        app.change_playback(id, Playback::Paused);
        app.toggle(id); // Stop while paused.
        app.replay(Undo).unwrap();
        assert_eq!(app.playback(id), Playback::Paused);
        app.drafts.get_mut(&id).unwrap().css = "unapplied".into();
        app.delete_source(id);
        assert!(!app.runtime.active.contains_key(&id));
        assert_eq!(app.session.doc.sources.len(), 2);
        app.replay(Undo).unwrap();
        assert_eq!(app.selected, Some(id));
        assert_eq!(app.session.doc.sources[2].label, "overlay");
        assert_eq!(app.drafts[&id].css, "unapplied");
        assert_eq!(app.playback(id), Playback::Paused);
        app.replay(Undo).unwrap();
        assert_eq!(app.playback(id), Playback::Playing);
        app.replay(Undo).unwrap();
        assert_eq!(app.session.doc.sources[2].label, "new.example");
        app.replay(Undo).unwrap();
        assert_eq!(app.playback(id), Playback::Stopped);
        app.replay(Undo).unwrap();
        assert_eq!(app.selected, Some(1));
        assert_eq!(app.session.doc.sources.len(), 2);
        for _ in 0..5 {
            app.replay(Redo).unwrap();
        }
        assert!(app.session.doc.sources.iter().all(|s| s.id != id));
        assert!(app.history.peek(Redo).is_none());
    }

    #[test]
    fn replay_group_resume_keeps_unaffected_sources_running() {
        let (mut app, _temp) = fixture();
        app.change_playback(1, Playback::Playing);
        app.change_playback(2, Playback::Playing);
        app.toggle_all_paused();
        app.replay(Undo).unwrap();
        assert_eq!(
            (app.playback(1), app.playback(2)),
            (Playback::Playing, Playback::Playing)
        );
        app.replay(Redo).unwrap();
        app.change_playback(1, Playback::Playing);
        app.select(Some(1));
        app.toggle_all_paused();
        app.replay(Undo).unwrap();
        assert_eq!(app.selected, Some(2));
        assert_eq!(
            (app.playback(1), app.playback(2)),
            (Playback::Playing, Playback::Paused)
        );
        app.replay(Redo).unwrap();
        assert_eq!(app.playback(2), Playback::Playing);
    }

    #[test]
    fn undo_delete_retries_if_a_running_local_file_is_missing() {
        let (mut app, dir) = fixture();
        let file = dir.path().join("overlay.html");
        std::fs::write(&file, "hello").unwrap();
        app.session.doc.sources[0].address = "./overlay.html".into();
        let source_key = app.session.doc.sources[0].key.clone();
        app.change_playback(1, Playback::Playing);
        assert_eq!(app.playback(1), Playback::Playing);
        app.delete_source(1);
        std::fs::remove_file(&file).unwrap();
        assert!(app.replay(Undo).is_err());
        assert_eq!(app.selected, Some(2));
        assert_eq!(app.session.doc.sources.len(), 1);
        std::fs::write(&file, "again").unwrap();
        app.replay(Undo).unwrap();
        assert_eq!(app.session.doc.sources[0].id, 1);
        assert_eq!(app.session.doc.sources[0].key, source_key);
        assert_eq!(app.playback(1), Playback::Playing);
    }

    #[test]
    fn placement_key_includes_zoom_even_when_physical_rect_is_unchanged() {
        let rect = crate::native::PreviewRect(0, 0, 320, 180);
        assert_ne!(
            PreviewPlacement::new(OutputView::Browser, rect, rect, 1.25, [[255; 4]; 2]),
            PreviewPlacement::new(OutputView::Browser, rect, rect, 1.5, [[255; 4]; 2])
        );
    }
    #[test]
    fn renaming_a_sender_invalidates_its_old_presentation() {
        let (mut app, _profile) = fixture();
        let mut source = app.session.doc.sources[0].clone();
        let rect = crate::native::PreviewRect(0, 0, 320, 180);
        app.runtime.start(&source, true).unwrap();
        app.placed = Some((
            source.id,
            PreviewPlacement::new(OutputView::Browser, rect, rect, 1.0, [[255; 4]; 2]),
        ));
        source.name.push_str("-renamed");
        app.commit_source(source, true).unwrap();
        assert!(app.placed.is_none());
    }
    #[test]
    fn preview_edges_round_client_coordinates_at_fractional_window_scale() {
        let r = egui::Rect::from_min_max(egui::pos2(-2.4, 15.2), egui::pos2(199.6, 330.4));
        let crate::native::PreviewRect(l, t, r, b) = physical_rect(r, 1.25);
        assert_eq!([l, t, r, b], [-3, 19, 250, 413]);
    }

    #[test]
    fn replay_apply_restores_url_and_css_without_autosave() {
        let (mut app, _dir) = fixture();
        let draft = app.drafts.get_mut(&app.selected.unwrap()).unwrap();
        draft.address = "https://edited.example/path".into();
        draft.css = "body { color: red }".into();
        app.apply();

        app.select(Some(2));

        app.replay(Undo).unwrap();
        assert_eq!(app.selected, Some(1));
        assert!(!app.file.exists());
        let saved = &app.session.doc;
        assert_eq!(saved.sources[0].address, "https://a.example");
        assert_eq!(saved.sources[0].css, "");
        assert!(app.replay(Undo).is_err());

        app.replay(Redo).unwrap();
        assert!(!app.file.exists());
        let saved = &app.session.doc;
        assert_eq!(saved.sources[0].address, "https://edited.example/path");
        assert_eq!(saved.sources[0].css, "body { color: red }");
    }

    #[test]
    fn output_geometry_property_edits_apply_both_sizes_as_one_history_entry() {
        let (mut app, _dir) = fixture();
        let id = app.selected.unwrap();
        let draft = app.drafts.get_mut(&id).unwrap();
        draft.canvas.width = 1440;
        draft.canvas.fps = 48;
        draft.canvas.scale = 1.5;
        draft.stream_size = Size {
            width: 720,
            height: 720,
        };

        assert!(app.session.doc.sources[0].sizes_linked);
        app.apply();
        let source = &app.session.doc.sources[0];
        assert_eq!(source.canvas.width, 1440);
        assert_eq!(source.canvas.height, 1080);
        assert_eq!(
            source.stream_size,
            Size {
                width: 720,
                height: 720
            }
        );
        assert_eq!(source.canvas.fps, 48);
        assert_eq!(source.canvas.scale, 1.5);
        assert!(!source.sizes_linked);
        assert!(app.drafts[&id] == *source);

        app.replay(Undo).unwrap();
        assert!(app.history.peek(Undo).is_none());
        assert!(app.session.doc.sources[0].sizes_linked);
        assert_eq!(app.session.doc.sources[0].canvas.width, 1920);
        assert_eq!(app.session.doc.sources[0].stream_size.width, 1920);
        app.replay(Redo).unwrap();
        assert!(!app.session.doc.sources[0].sizes_linked);
    }

    #[test]
    fn output_geometry_binding_only_history_preserves_unrelated_draft_and_saved_state() {
        let (mut app, dir) = fixture();
        let mut next = app.session.doc.sources[0].clone();
        next.edit_size(SizeEdit::Resize(
            OutputView::Stream,
            Size {
                width: 720,
                height: 720,
            },
        ))
        .unwrap();
        next.edit_size(SizeEdit::Resize(
            OutputView::Stream,
            Size {
                width: 1920,
                height: 1080,
            },
        ))
        .unwrap();
        app.commit_source(next, false).unwrap();
        app.session = ProjectSession::active(
            app.session.doc.clone(),
            Some(dir.path().join("geometry.url2spout")),
        );

        let id = app.selected.unwrap();
        let draft = app.drafts.get_mut(&id).unwrap();
        draft.css = "body { color: red }".into();
        draft.canvas.fps = 48;

        let mut next = app.session.doc.sources[0].clone();
        assert!(next
            .edit_size(SizeEdit::SyncHere(OutputView::Stream))
            .unwrap());
        app.commit_source(next.clone(), true).unwrap();
        assert!(!next
            .edit_size(SizeEdit::SyncHere(OutputView::Browser))
            .unwrap());
        app.commit_source(next, true).unwrap();
        assert!(app.session.is_dirty());
        assert!(app.drafts[&id].sizes_linked);

        app.replay(Undo).unwrap();
        assert!(app.history.peek(Undo).is_none());
        assert!(!app.session.is_dirty());
        assert!(!app.drafts[&id].sizes_linked);
        assert_eq!(app.drafts[&id].css, "body { color: red }");
        assert_eq!(app.drafts[&id].canvas.fps, 48);
        app.replay(Redo).unwrap();
        assert!(app.session.is_dirty());
        assert!(app.drafts[&id].sizes_linked);
    }

    #[test]
    fn replay_completed_resize_updates_runtime_and_document() {
        let (mut app, _dir) = fixture();
        app.runtime
            .start(&app.session.doc.sources[1], true)
            .unwrap();
        app.select(Some(2));
        app.gesture(2, transform::Gesture::Begin, false);
        app.gesture(2, transform::Gesture::Update([1280, 720]), false);
        app.gesture(2, transform::Gesture::Commit([1280, 720]), false);
        app.resize_from_preview(2, [1280, 720]);
        assert_eq!(
            app.session.doc.sources[1].stream_size,
            Size {
                width: 1280,
                height: 720
            }
        );
        assert!(app.session.doc.sources[1].sizes_linked);
        app.select(Some(1));

        app.replay(Undo).unwrap();
        assert_eq!(app.selected, Some(2));
        assert!(!app.file.exists());
        let saved = &app.session.doc;
        assert_eq!(saved.sources[1].canvas.width, 1920);
        assert_eq!(saved.sources[1].canvas.height, 1080);
        assert_eq!(
            saved.sources[1].stream_size,
            Size {
                width: 1920,
                height: 1080
            }
        );
        EVENTS.with_borrow(|events| {
            assert_eq!(
                events,
                &[
                    Event::Open(2),
                    Event::Begin(2),
                    Event::Offer(2, 1280, 720, 1.0),
                    Event::End(2, linked(1280, 720), 1.0, 1),
                    Event::Resize(2, linked(1920, 1080))
                ]
            );
        });
        assert!(app.replay(Undo).is_err());
    }

    #[test]
    fn monitored_gesture_records_duration_and_viewport_offers() {
        let (mut app, dir) = fixture();
        app.metrics = Some(std::fs::File::create(dir.path().join("metrics.tsv")).unwrap());
        app.runtime
            .start(&app.session.doc.sources[1], true)
            .unwrap();
        app.gesture(2, transform::Gesture::Begin, false);
        app.gesture(2, transform::Gesture::Update([900, 700]), false);
        app.gesture(2, transform::Gesture::Update([901, 700]), false);
        app.gesture(2, transform::Gesture::Commit([901, 700]), false);
        assert_eq!(app.gesture_offers, 2);
        assert!(app.gesture_duration_us.is_some());
    }

    #[test]
    fn canceled_and_rejected_gestures_release_the_owner_without_saving() {
        let (mut app, _dir) = fixture();
        app.runtime
            .start(&app.session.doc.sources[0], true)
            .unwrap();
        app.gesture(1, transform::Gesture::Begin, false);
        app.select(Some(2));
        app.select(Some(1));
        app.gesture(1, transform::Gesture::Begin, false);
        app.gesture(1, transform::Gesture::Commit([0, 0]), false);
        assert!(!app.notice.is_empty());
        assert!(!app.file.exists());
        assert!(app.history.peek(Undo).is_none());
        assert_eq!(
            app.session.doc.sources[0].stream_size,
            Size {
                width: 1920,
                height: 1080
            }
        );
        assert!(app.session.doc.sources[0].sizes_linked);
        EVENTS.with_borrow(|events| {
            assert_eq!(
                events,
                &[
                    Event::Open(1),
                    Event::Begin(1),
                    Event::End(1, linked(1920, 1080), 1.0, 0),
                    Event::Begin(1),
                    Event::End(1, linked(1920, 1080), 1.0, 0)
                ]
            )
        });
    }
    #[test]
    fn hidden_preview_drag_only_resizes_on_commit() {
        use transform::Gesture::*;
        for paused in [false, true] {
            let (mut app, _dir) = fixture();
            app.config.energy_saving = true;
            app.runtime
                .start(&app.session.doc.sources[0], true)
                .unwrap();
            if paused {
                app.runtime.set_paused(1, true);
            }
            EVENTS.with_borrow_mut(|events| events.clear());
            for finish in [Cancel, Commit([500, 450])] {
                app.gesture(1, Begin, false);
                app.gesture(1, Update([540, 460]), false);
                app.gesture(1, Update([500, 450]), false);
                EVENTS.with_borrow(|events| assert!(events.is_empty()));
                app.gesture(1, finish, false);
                if matches!(finish, Cancel) {
                    assert!(!app.file.exists());
                    assert_eq!(app.session.doc.sources[0].canvas.width, 1920);
                    assert!(app.history.peek(Undo).is_none());
                    EVENTS.with_borrow(|events| assert!(events.is_empty()));
                }
            }
            assert!(!app.file.exists());
            assert_eq!(app.session.doc.sources[0].canvas.width, 500);
            assert_eq!(app.runtime.active[&1].paused, paused);
            EVENTS.with_borrow(|events| assert_eq!(events, &[Event::Resize(1, linked(500, 450))]));
            app.replay(Undo).unwrap();
            assert!(app.history.peek(Undo).is_none());
        }
    }

    #[test]
    fn stopped_gesture_only_edits_the_document() {
        let (mut app, _dir) = fixture();
        app.gesture(1, transform::Gesture::Begin, false);
        app.gesture(1, transform::Gesture::Update([500, 450]), false);
        app.gesture(1, transform::Gesture::Commit([500, 450]), false);
        assert!(!app.file.exists());
        assert_eq!(app.session.doc.sources[0].canvas.width, 500);
        assert!(app.history.peek(Undo).is_some());
        EVENTS.with_borrow(|events| assert!(events.is_empty()));
    }

    #[test]
    fn rejected_navigation_keeps_active_source_and_configuration() {
        let (mut app, _dir) = fixture();
        let old = app.session.doc.sources[0].clone();
        app.runtime.start(&old, true).unwrap();
        app.runtime.set_paused(old.id, true);
        let draft = app.drafts.get_mut(&old.id).unwrap();
        draft.address = "https://reject.example/".into();
        draft.canvas.width = 720;
        app.apply();
        assert!(app.notice.contains("could not accept"));
        assert!(app.session.doc.sources[0] == old);
        assert!(!app.file.exists());
        assert!(app.runtime.active[&old.id].paused);
        EVENTS.with_borrow(|events| {
            assert_eq!(
                events,
                &[
                    Event::Open(old.id),
                    Event::Navigate(old.id, "https://reject.example/".into())
                ]
            )
        });
    }

    #[test]
    fn replay_rejected_when_local_file_is_missing_can_be_retried() {
        let (mut app, dir) = fixture();
        let file = dir.path().join("page.html");
        std::fs::write(&file, "<p>Test</p>").unwrap();
        app.session.doc.sources[0].address = file.to_str().unwrap().into();
        app.runtime
            .start(&app.session.doc.sources[0], true)
            .unwrap();
        app.drafts.get_mut(&app.selected.unwrap()).unwrap().address =
            "https://edited.example".into();
        app.apply();
        app.select(Some(2));
        app.drafts.get_mut(&app.selected.unwrap()).unwrap().label = "B draft".into();
        std::fs::remove_file(&file).unwrap();

        let error = app.replay(Undo).unwrap_err();
        assert!(error.contains("missing"));
        assert_eq!(app.notice, error);
        assert_eq!(app.selected, Some(2));
        assert_eq!(
            app.drafts.get(&app.selected.unwrap()).unwrap().label,
            "B draft"
        );
        assert!(!app.file.exists());
        assert_eq!(app.session.doc.sources[0].address, "https://edited.example");
        EVENTS.with_borrow(|events| {
            assert_eq!(
                events,
                &[
                    Event::Open(1),
                    Event::Navigate(1, "https://edited.example/".into())
                ]
            );
        });

        std::fs::write(&file, "<p>Test</p>").unwrap();
        app.replay(Undo).unwrap();
        assert_eq!(app.selected, Some(1));
        assert_eq!(app.session.doc.sources[0].address, file.to_str().unwrap());
    }

    #[test]
    fn replay_keeps_stopped_source_stopped() {
        let (mut app, _dir) = fixture();
        app.drafts.get_mut(&app.selected.unwrap()).unwrap().name = "Updated sender".into();
        app.apply();

        app.replay(Undo).unwrap();
        assert_eq!(app.session.doc.sources[0].name, "a.example");
        assert!(app.runtime.active.is_empty());
        EVENTS.with_borrow(|events| assert!(events.is_empty()));
    }

    #[test]
    fn replay_cross_source_refreshes_affected_fields_and_preserves_dirty_drafts() {
        let (mut app, _dir) = fixture();
        app.drafts.get_mut(&app.selected.unwrap()).unwrap().css = "body { color: red }".into();
        app.apply();
        let draft = app.drafts.get_mut(&app.selected.unwrap()).unwrap();
        draft.css = "body { color: blue }".into();
        draft.label = "A draft".into();

        app.select(Some(2));
        let draft = app.drafts.get_mut(&app.selected.unwrap()).unwrap();
        draft.address = "https://b-draft.example".into();
        draft.canvas.fps = 48;

        app.replay(Undo).unwrap();
        assert_eq!(app.selected, Some(1));
        assert_eq!(app.drafts.get(&app.selected.unwrap()).unwrap().css, "");
        assert_eq!(
            app.drafts.get(&app.selected.unwrap()).unwrap().label,
            "A draft"
        );

        app.select(Some(2));
        assert_eq!(
            app.drafts.get(&app.selected.unwrap()).unwrap().address,
            "https://b-draft.example"
        );
        assert_eq!(
            app.drafts.get(&app.selected.unwrap()).unwrap().canvas.fps,
            48
        );

        app.replay(Redo).unwrap();
        assert_eq!(app.selected, Some(1));
        assert_eq!(
            app.drafts.get(&app.selected.unwrap()).unwrap().css,
            "body { color: red }"
        );
        assert_eq!(
            app.drafts.get(&app.selected.unwrap()).unwrap().label,
            "A draft"
        );
    }
}

#[cfg(test)]
mod shortcuts {
    use super::*;
    use egui::{Event, Key, Modifiers};

    fn key(key: Key, shift: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers {
                ctrl: true,
                command: true,
                shift,
                ..Default::default()
            },
        }
    }
    #[test]
    fn history_shortcut_dispatch() {
        for (k, shift, wanted) in [
            (Key::Z, false, "undo"),
            (Key::Y, false, "redo"),
            (Key::Z, true, "redo"),
        ] {
            let ctx = egui::Context::default();
            let _ = ctx.run(
                egui::RawInput {
                    events: vec![key(k, shift)],
                    ..Default::default()
                },
                |ctx| {
                    for (modal, drag) in [(true, false), (false, true)] {
                        assert!(take_history_commands(ctx, modal, drag).is_empty());
                    }
                    let commands = take_history_commands(ctx, false, false);
                    assert_eq!(commands.len(), 1);
                    assert_eq!(
                        match commands[0] {
                            Direction::Undo => "undo",
                            Direction::Redo => "redo",
                        },
                        wanted
                    );
                    assert!(take_history_commands(ctx, false, false).is_empty());
                },
            );
        }
    }
    #[test]
    fn history_shortcut_editors_keep_the_event_once() {
        for kind in ["url", "css", "numeric"] {
            let ctx = egui::Context::default();
            let mut value = String::new();
            let mut number = 13;
            let mut draw = |ctx: &egui::Context| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let response = match kind {
                        "url" => ui.text_edit_singleline(&mut value),
                        "css" => ui.text_edit_multiline(&mut value),
                        _ => ui.add(egui::DragValue::new(&mut number)),
                    };
                    response.request_focus();
                });
            };
            for _ in 0..2 {
                let _ = ctx.run(Default::default(), &mut draw);
            }
            let _ = ctx.run(
                egui::RawInput {
                    events: vec![key(Key::Z, false)],
                    ..Default::default()
                },
                |ctx| {
                    assert!(
                        take_history_commands(ctx, false, false).is_empty(),
                        "{kind}"
                    );
                    assert_eq!(
                        ctx.input(|i| i
                            .events
                            .iter()
                            .filter(|e| matches!(e, Event::Key { key: Key::Z, .. }))
                            .count()),
                        1
                    );
                    draw(ctx);
                },
            );
        }
    }
}
