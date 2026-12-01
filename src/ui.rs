use crate::{
    config::Config,
    native::Api,
    runtime::Runtime,
    source::{Canvas, Source},
    tray::Tray,
};
use eframe::egui::{self, Color32, RichText, Vec2, ViewportCommand};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

const MINT: Color32 = Color32::from_rgb(92, 210, 179);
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
struct App {
    config: Config,
    hwnd: isize,
    file: PathBuf,
    writable: bool,
    runtime: Runtime,
    selected: Option<u64>,
    draft: Option<Source>,
    adding: bool,
    new_address: String,
    settings: bool,
    delete: bool,
    notice: String,
    tray: Option<Tray>,
    hidden: bool,
    quitting: bool,
    preview: Option<egui::TextureHandle>,
    last_preview: Option<(u64, u64)>,
    next_preview: Instant,
    next_stats: Instant,
    metrics: Option<std::fs::File>,
    started: Instant,
    preview_reads: u64,
}
impl App {
    fn new(api: &'static Api, cc: &eframe::CreationContext<'_>) -> Self {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let ctx = &cc.egui_ctx;
        let hwnd = cc
            .window_handle()
            .ok()
            .and_then(|h| match h.as_raw() {
                RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
                _ => None,
            })
            .unwrap_or(0);
        let file = Config::path();
        let (config, writable, notice) = match Config::load(&file) {
            Ok(c) => (c, true, String::new()),
            Err(e) => (
                Config::default(),
                false,
                format!("Could not load settings. Saving is disabled for this session. {e}"),
            ),
        };
        let metrics = std::env::var_os("URL2SPOUT_BENCHMARK")
            .and_then(|_| std::fs::File::create(file.with_file_name("metrics.tsv")).ok());
        let mut app = Self {
            hwnd,
            metrics,
            started: Instant::now(),
            preview_reads: 0,
            config,
            file,
            writable,
            runtime: Runtime {
                api,
                active: BTreeMap::new(),
            },
            selected: None,
            draft: None,
            adding: false,
            new_address: String::new(),
            settings: false,
            delete: false,
            notice,
            tray: None,
            hidden: false,
            quitting: false,
            preview: None,
            last_preview: None,
            next_preview: Instant::now(),
            next_stats: Instant::now(),
        };
        if app.config.tray {
            app.init_tray(ctx);
        }
        if app.config.autostart {
            for s in &app.config.sources {
                if app.config.last_running.contains(&s.id) {
                    if let Err(e) = app.runtime.start(s, app.config.transparent) {
                        app.notice = format!("{}: {e}", s.label);
                    }
                }
            }
        }
        app.select(app.config.sources.first().map(|s| s.id));
        app
    }
    fn init_tray(&mut self, ctx: &egui::Context) {
        if self.tray.is_none() {
            match Tray::new(ctx, self.hwnd) {
                Ok(t) => self.tray = Some(t),
                Err(e) => {
                    self.config.tray = false;
                    self.notice = e;
                }
            }
        }
    }
    fn save(&mut self) {
        if self.writable {
            if let Err(e) = self.config.save(&self.file) {
                self.notice = format!("Could not save settings: {e}");
            }
        }
    }
    fn select(&mut self, id: Option<u64>) {
        self.selected = id;
        self.draft = self
            .config
            .sources
            .iter()
            .find(|s| Some(s.id) == id)
            .cloned();
        self.preview = None;
        self.last_preview = None;
        self.next_preview = Instant::now();
        self.delete = false;
    }
    fn toggle(&mut self, id: u64) {
        if self.runtime.active.contains_key(&id) {
            self.runtime.stop(id);
        } else if let Some(s) = self.config.sources.iter().find(|s| s.id == id) {
            if let Err(e) = self.runtime.start(s, self.config.transparent) {
                self.notice = e;
            }
        }
        self.last_preview = None;
        self.preview = None;
    }
    fn apply(&mut self) {
        let Some(new) = self.draft.clone() else {
            return;
        };
        let Some(old) = self.config.sources.iter_mut().find(|s| s.id == new.id) else {
            return;
        };
        match self.runtime.apply(old, &new, self.config.transparent) {
            Ok(()) => {
                *old = new;
                self.save();
                self.last_preview = None;
            }
            Err(e) => self.notice = e,
        }
    }
    fn top(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("tools").show(ctx, |ui| {
            ui.add_space(8.);
            ui.horizontal(|ui| {
                ui.heading("url2spout");
                ui.separator();
                ui.label("Browser sources");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Settings").clicked() {
                        self.settings = true;
                    }
                    let paused = self.runtime.active.values().any(|a| a.paused);
                    if ui
                        .add_enabled(
                            !self.runtime.active.is_empty(),
                            egui::Button::new(if paused {
                                "Resume outputs"
                            } else {
                                "Pause outputs"
                            }),
                        )
                        .clicked()
                    {
                        self.runtime.pause_all();
                    }
                    if ui
                        .checkbox(&mut self.config.energy_saving, "Preview off")
                        .changed()
                    {
                        self.preview = None;
                        self.last_preview = None;
                        self.save();
                    }
                });
            });
            ui.add_space(8.);
        });
    }
    fn list(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("sources")
            .default_width(210.)
            .width_range(155.0..=300.0)
            .show(ctx, |ui| {
                ui.add_space(12.);
                ui.horizontal(|ui| {
                    ui.heading("Sources");
                    ui.weak(self.config.sources.len().to_string());
                });
                ui.add_space(8.);
                if ui
                    .add_sized(
                        [ui.available_width(), 32.],
                        egui::Button::new("＋  Add source"),
                    )
                    .clicked()
                {
                    self.adding = true;
                    self.new_address.clear();
                }
                ui.add_space(10.);
                let mut pick = None;
                let mut toggle = None;
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for s in &self.config.sources {
                        let active = self.runtime.active.get(&s.id);
                        ui.horizontal(|ui| {
                            if ui
                                .small_button(if active.is_some() { "■" } else { "▶" })
                                .on_hover_text("Start or stop output")
                                .clicked()
                            {
                                toggle = Some(s.id);
                            }
                            if ui
                                .selectable_label(self.selected == Some(s.id), &s.label)
                                .clicked()
                            {
                                pick = Some(s.id);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(25.);
                            ui.weak(format!(
                                "{} × {}   {} fps",
                                s.canvas.width, s.canvas.height, s.canvas.fps
                            ));
                        });
                        ui.separator();
                    }
                });
                if let Some(id) = pick {
                    self.select(Some(id));
                }
                if let Some(id) = toggle {
                    self.toggle(id);
                }
            });
    }
    fn inspector(&mut self, ctx: &egui::Context) {
        if self.draft.is_none() {
            return;
        }
        egui::SidePanel::right("inspector")
            .default_width(282.)
            .width_range(230.0..=400.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_space(12.);
                    ui.heading("Source settings");
                    ui.add_space(10.);
                    let draft = self.draft.as_mut().unwrap();
                    field(ui, "Display name", &mut draft.label);
                    field(ui, "Web address or local path", &mut draft.address);
                    if ui.small_button("Choose HTML file…").clicked() {
                        if let Some(path) = html_file() {
                            draft.address = path;
                        }
                    }
                    ui.add_space(8.);
                    field(ui, "Spout sender name", &mut draft.name);
                    ui.separator();
                    ui.strong("Output canvas");
                    canvas(ui, &mut draft.canvas);
                    ui.separator();
                    ui.collapsing("Custom CSS", |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut draft.css)
                                .desired_width(f32::INFINITY)
                                .desired_rows(5)
                                .code_editor(),
                        );
                        if ui.small_button("Clear CSS").clicked() {
                            draft.css.clear();
                        }
                    });
                    ui.add_space(8.);
                    let id = draft.id;
                    if ui
                        .add_sized(
                            [ui.available_width(), 30.],
                            egui::Button::new("Apply changes"),
                        )
                        .clicked()
                    {
                        self.apply();
                    }
                    ui.add_space(8.);
                    ui.horizontal(|ui| {
                        if ui.button("Duplicate").clicked() {
                            let copy = self.config.duplicate(id);
                            self.select(copy);
                            self.save();
                        }
                        if ui.button("Delete…").clicked() {
                            self.delete = true;
                        }
                    });
                });
            });
    }
    fn monitor(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            let Some(s) = self
                .selected
                .and_then(|id| self.config.sources.iter().find(|s| s.id == id))
                .cloned()
            else {
                ui.centered_and_justified(|ui| {
                    if ui.button("Add your first web source").clicked() {
                        self.adding = true;
                    }
                });
                return;
            };
            ui.add_space(10.);
            ui.horizontal(|ui| {
                ui.heading(&s.label);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let running = self.runtime.active.contains_key(&s.id);
                    if ui
                        .button(if running { "Stop" } else { "Start output" })
                        .clicked()
                    {
                        self.toggle(s.id);
                    }
                    if ui
                        .add_enabled(running, egui::Button::new("Reload"))
                        .clicked()
                    {
                        (self.runtime.api.reload)(s.id);
                    }
                });
            });
            ui.add_space(6.);
            let active = self.runtime.active.get(&s.id);
            let name = active
                .map(|a| a.stats.name())
                .filter(|s| !s.is_empty())
                .unwrap_or(s.name);
            ui.horizontal_wrapped(|ui| {
                ui.monospace(&name);
                if ui.small_button("Copy name").clicked() {
                    ctx.copy_text(name);
                }
            });
            if let Some(a) = active {
                let error = a.stats.error();
                if !error.is_empty() {
                    ui.colored_label(ui.visuals().warn_fg_color, error);
                }
            }
            ui.add_space(12.);
            let available = ui.available_size();
            let dims = Vec2::new(s.canvas.width as f32, s.canvas.height as f32);
            let fit = (available.x / dims.x).min(available.y / dims.y).max(0.01);
            let (area, _) = ui.allocate_exact_size(available, egui::Sense::hover());
            let rect = egui::Rect::from_center_size(area.center(), dims * fit);
            let can_preview = active.is_some()
                && !self.config.energy_saving
                && !self.hidden
                && !ctx.input(|i| i.viewport().minimized.unwrap_or(false));
            if can_preview {
                let a = active.unwrap();
                if Some((s.id, a.stats.frames)) != self.last_preview
                    && Instant::now() >= self.next_preview
                    && a.stats.frames > 0
                {
                    let scale = (640. / dims.x.max(dims.y)).min(1.);
                    let (w, h) = (
                        (dims.x * scale).round().max(1.) as u32,
                        (dims.y * scale).round().max(1.) as u32,
                    );
                    if let Some(bytes) = self.runtime.api.thumbnail(s.id, w, h) {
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
                        self.last_preview = Some((s.id, a.stats.frames));
                        self.preview_reads += 1;
                    }
                    self.next_preview = Instant::now() + Duration::from_millis(100);
                }
            }
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 3., Color32::from_rgb(33, 39, 45));
            if let (true, Some(preview)) = (can_preview, &self.preview) {
                let side = 18.;
                let mut row = 0;
                let mut y = rect.top();
                while y < rect.bottom() {
                    let mut x = rect.left() + if row % 2 == 0 { 0. } else { side };
                    while x < rect.right() {
                        painter.rect_filled(
                            egui::Rect::from_min_size(egui::pos2(x, y), Vec2::splat(side)),
                            0.,
                            Color32::from_gray(48),
                        );
                        x += side * 2.;
                    }
                    y += side;
                    row += 1;
                }
                painter.image(
                    preview.id(),
                    rect,
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                    Color32::WHITE,
                );
            } else {
                let text = if active.is_none() {
                    "Output stopped"
                } else if self.config.energy_saving {
                    "Preview off"
                } else {
                    "Waiting for a frame"
                };
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    text,
                    egui::FontId::proportional(16.),
                    Color32::LIGHT_GRAY,
                );
            }
        });
    }
    fn dialogs(&mut self, ctx: &egui::Context) {
        if self.adding {
            let mut open = true;
            egui::Window::new("Add source")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    field(ui, "Web address or local HTML", &mut self.new_address);
                    if ui.button("Choose HTML file…").clicked() {
                        if let Some(p) = html_file() {
                            self.new_address = p;
                        }
                    }
                    if ui.button("Add source").clicked() {
                        let trial = Source::new(0, &self.new_address, self.config.defaults);
                        match trial.validate() {
                            Ok(()) => {
                                let id = self.config.add(&self.new_address, self.config.defaults);
                                self.select(Some(id));
                                self.adding = false;
                                self.save();
                            }
                            Err(e) => self.notice = e,
                        }
                    }
                });
            self.adding &= open;
        }
        if self.delete {
            egui::Window::new("Delete this source?")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label("Its output will stop and its saved settings will be removed.");
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            self.delete = false;
                        }
                        if ui.button("Delete source").clicked() {
                            if let Some(id) = self.selected {
                                self.runtime.stop(id);
                                self.config.sources.retain(|s| s.id != id);
                                self.select(self.config.sources.first().map(|s| s.id));
                                self.save();
                            }
                        }
                    });
                });
        }
        if self.settings {
            let before = self.config.clone();
            let mut open = true;
            egui::Window::new("Settings")
                .open(&mut open)
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.checkbox(
                        &mut self.config.autostart,
                        "Restart previously active sources on launch",
                    );
                    ui.checkbox(
                        &mut self.config.transparent,
                        "Force transparent page background",
                    );
                    ui.checkbox(
                        &mut self.config.energy_saving,
                        "Disable preview to save resources",
                    );
                    ui.checkbox(&mut self.config.tray, "Close window to system tray");
                    ui.checkbox(&mut self.config.dark, "Dark theme");
                    ui.separator();
                    ui.strong("New-source defaults");
                    canvas(ui, &mut self.config.defaults);
                    ui.separator();
                    if ui.button("Clear browser cache").clicked() {
                        self.notice = if (self.runtime.api.clear_cache)() != 0 {
                            "Browser cache cleared.".into()
                        } else {
                            "Cache clearing timed out.".into()
                        };
                    }
                    if ui.button("Quit application").clicked() {
                        self.quitting = true;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                });
            self.settings = open;
            if self.config != before {
                if self.config.transparent != before.transparent {
                    for s in &self.config.sources {
                        if self.runtime.active.contains_key(&s.id) {
                            self.runtime.api.css(s, self.config.transparent);
                        }
                    }
                }
                if self.config.tray {
                    self.init_tray(ctx);
                }
                if self.config.energy_saving {
                    self.preview = None;
                    self.last_preview = None;
                }
                self.save();
            }
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(tray) = &self.tray {
            if tray.restored.swap(false, Ordering::AcqRel) {
                self.hidden = false;
            }
            if tray.quit.load(Ordering::Acquire) {
                self.quitting = true;
            }
        }
        if ctx.input(|i| i.viewport().close_requested())
            && self.config.tray
            && !self.quitting
            && self.tray.is_some()
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            self.hidden = true;
            self.preview = None;
            self.last_preview = None;
        }
        if self.hidden {
            return;
        }
        ctx.set_theme(if self.config.dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        if Instant::now() >= self.next_stats {
            self.runtime.refresh();
            if let Some(file) = &mut self.metrics {
                use std::io::Write;
                for (&id, active) in &self.runtime.active {
                    let _ = writeln!(
                        file,
                        "{}\t{}\t{}\t{}\t{}",
                        self.started.elapsed().as_millis(),
                        id,
                        active.stats.frames,
                        active.stats.path,
                        self.preview_reads
                    );
                }
            }
            self.next_stats = Instant::now() + Duration::from_millis(150);
        }
        self.top(ctx);
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("●  {} active", self.runtime.active.len())).color(MINT),
                );
                if let Some(active) = self.selected.and_then(|id| self.runtime.active.get(&id)) {
                    ui.separator();
                    ui.label(if active.stats.failed != 0 {
                        "Error"
                    } else if active.paused {
                        "Paused"
                    } else if active.stats.frames == 0 {
                        "Loading"
                    } else {
                        "Publishing"
                    });
                    ui.label(if active.stats.path == 1 {
                        "D3D11"
                    } else {
                        "Pixel buffer"
                    });
                    ui.monospace(format!("{} frames", active.stats.frames));
                }
                if !self.notice.is_empty() {
                    ui.separator();
                    ui.label(&self.notice);
                    if ui.small_button("Dismiss").clicked() {
                        self.notice.clear();
                    }
                }
            });
        });
        self.list(ctx);
        self.inspector(ctx);
        self.monitor(ctx);
        self.dialogs(ctx);
        if !self.runtime.active.is_empty() {
            ctx.request_repaint_after(if self.config.energy_saving {
                Duration::from_secs(1)
            } else {
                Duration::from_millis(150)
            });
        }
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.config.last_running = self.runtime.active.keys().copied().collect();
        self.save();
    }
}
fn field(ui: &mut egui::Ui, name: &str, value: &mut String) {
    ui.label(name);
    ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY));
    ui.add_space(5.);
}
fn html_file() -> Option<String> {
    rfd::FileDialog::new()
        .add_filter("HTML", &["html", "htm"])
        .pick_file()
        .map(|p| p.to_string_lossy().into_owned())
}
fn canvas(ui: &mut egui::Ui, c: &mut Canvas) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Width");
        ui.add(egui::DragValue::new(&mut c.width).range(1..=8192));
        ui.label("Height");
        ui.add(egui::DragValue::new(&mut c.height).range(1..=8192));
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("FPS");
        ui.add(egui::DragValue::new(&mut c.fps).range(1..=60));
        ui.label("Device scale");
        ui.add(
            egui::DragValue::new(&mut c.scale)
                .speed(0.1)
                .range(0.5..=4.0),
        );
    });
    ui.horizontal_wrapped(|ui| {
        for (label, w, h) in [
            ("720p", 1280, 720),
            ("1080p", 1920, 1080),
            ("Portrait", 720, 1280),
            ("4K", 3840, 2160),
        ] {
            if ui.small_button(label).clicked() {
                c.width = w;
                c.height = h;
            }
        }
    });
}
