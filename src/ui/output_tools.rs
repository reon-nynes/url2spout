use super::{App, OutputView, SizeEdit, Source, ViewPair, ViewPose};
use eframe::egui;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum ToolMode {
    #[default]
    BrowserMain,
    BrowserPointer,
    StreamMain,
}

impl ToolMode {
    pub(super) fn view(self) -> OutputView {
        match self {
            Self::BrowserMain | Self::BrowserPointer => OutputView::Browser,
            Self::StreamMain => OutputView::Stream,
        }
    }
}

impl App {
    pub(super) fn set_tool(&mut self, tool: ToolMode) {
        if tool != ToolMode::StreamMain {
            self.browser_pointer = tool == ToolMode::BrowserPointer;
        }
        if self.tool != tool {
            self.release_input();
            self.cancel_resize();
            self.tool = tool;
        }
    }

    fn poses(&self, s: &Source) -> ViewPair {
        let pair = self.workspace.as_ref().map_or_else(
            || {
                self.fallback_views
                    .get(&self.session.key)
                    .and_then(|sources| sources.get(&s.key))
                    .copied()
                    .unwrap_or_default()
            },
            |w| w.views(&self.session.key, &s.key),
        );
        // The project may have been reverted on disk while its local views persisted.
        if s.sizes_linked {
            ViewPair {
                stream: pair.browser,
                ..pair
            }
        } else {
            pair
        }
    }

    pub(super) fn pose(&self, s: &Source) -> ViewPose {
        let pair = self.poses(s);
        match self.tool.view() {
            OutputView::Browser => pair.browser,
            OutputView::Stream => pair.stream,
        }
    }

    fn store_pair(&mut self, s: &Source, pair: ViewPair) {
        if let Some(w) = &mut self.workspace {
            w.set_views(&self.session.key, &s.key, pair);
        } else {
            self.fallback_views
                .entry(self.session.key.clone())
                .or_default()
                .insert(s.key.clone(), pair);
        }
    }

    pub(super) fn align_poses(&mut self, s: &Source, pose: ViewPose) {
        self.store_pair(
            s,
            ViewPair {
                browser: pose,
                stream: pose,
            },
        );
    }

    pub(super) fn navigate(&mut self, s: &Source, pose: ViewPose) {
        if s.sizes_linked {
            self.align_poses(s, pose);
        } else {
            let mut pair = self.poses(s);
            match self.tool.view() {
                OutputView::Browser => pair.browser = pose,
                OutputView::Stream => pair.stream = pose,
            }
            self.store_pair(s, pair);
        }
    }

    pub(super) fn sync_here(&mut self, s: &Source) {
        self.cancel_resize();
        let pair = self.poses(s);
        let view = self.tool.view();
        let reference = match view {
            OutputView::Browser => pair.stream,
            OutputView::Stream => pair.browser,
        };
        let mut next = s.clone();
        match next
            .edit_size(SizeEdit::SyncHere(view))
            .and_then(|_| self.commit_source(next, true))
        {
            Ok(()) => self.align_poses(s, reference),
            Err(error) => self.notice = error,
        }
    }

    pub(super) fn output_toolbar(&mut self, ui: &mut egui::Ui, s: &Source) {
        let compact = ui.available_width() < 500.;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = if compact { 2. } else { 5. };
            ui.spacing_mut().button_padding.x = if compact { 4. } else { 8. };
            self.output_tabs(ui, compact);
            if !compact {
                ui.separator();
            }
            self.navigation_tools(ui, s);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.preview_controls(ui, s);
            });
        });
    }

    fn output_tabs(&mut self, ui: &mut egui::Ui, compact: bool) {
        let l = self.config.language;
        for (tool, label, short, hint) in [
            (
                if self.browser_pointer {
                    ToolMode::BrowserPointer
                } else {
                    ToolMode::BrowserMain
                },
                l.t("Browser output", "浏览器输出"),
                l.t("Browser", "浏览器"),
                l.t(
                    "View the page at its browser dimensions.",
                    "按浏览器尺寸查看网页。",
                ),
            ),
            (
                ToolMode::StreamMain,
                l.t("Stream output", "流输出"),
                l.t("Stream", "流"),
                l.t(
                    "View the frame sent to Spout receivers.",
                    "查看发送给 Spout 接收端的画面。",
                ),
            ),
        ] {
            let tab = ui.selectable_label(
                self.tool.view() == tool.view(),
                if compact { short } else { label },
            );
            ui.ctx()
                .accesskit_node_builder(tab.id, |node| node.set_label(label));
            super::status_hint(&tab, hint);
            if tab.on_hover_text(hint).clicked() {
                self.set_tool(tool);
            }
        }
    }

    fn navigation_tools(&mut self, ui: &mut egui::Ui, s: &Source) {
        let l = self.config.language;
        let browser = self.tool.view() == OutputView::Browser;
        let main_hint = l.t(
            "Select Main to pan, zoom and resize.",
            "选择主工具以平移、缩放和调整尺寸。",
        );
        if self
            .chrome
            .button(
                ui,
                "main-tool",
                l.t("Main", "主工具"),
                main_hint,
                self.tool != ToolMode::BrowserPointer,
                true,
            )
            .clicked()
        {
            self.set_tool(if browser {
                ToolMode::BrowserMain
            } else {
                ToolMode::StreamMain
            });
        }
        if browser {
            let live =
                self.runtime.active.get(&s.id).is_some_and(|a| {
                    !a.paused && a.stats.failed == 0 && a.stats.browser_frames > 0
                }) && !self.config.energy_saving;
            let pointer = self.tool == ToolMode::BrowserPointer;
            let hint = if pointer {
                l.t("Return to Main (Esc).", "返回主工具（Esc）。")
            } else if live {
                l.t(
                    "Select Pointer to interact with the page.",
                    "选择指针工具以与网页交互。",
                )
            } else {
                l.t(
                    "Start or resume output and show the preview to interact with the page.",
                    "启动或继续输出并显示预览后，即可与网页交互。",
                )
            };
            if self
                .chrome
                .button(
                    ui,
                    "cursor-click",
                    l.t("Pointer", "指针"),
                    hint,
                    self.tool == ToolMode::BrowserPointer,
                    live || pointer,
                )
                .clicked()
            {
                self.set_tool(if self.tool == ToolMode::BrowserPointer {
                    ToolMode::BrowserMain
                } else {
                    ToolMode::BrowserPointer
                });
            }
        }
        self.sync_button(ui, s);
        if self
            .chrome
            .button(
                ui,
                "square-expand",
                l.t("Fit view", "适配视图"),
                l.t(
                    "Center the preview and fit it to the available space.",
                    "将预览居中，并缩放至可用空间。",
                ),
                false,
                true,
            )
            .clicked()
        {
            self.cancel_resize();
            self.navigate(s, ViewPose::default());
        }
        let zoom = ui.small(format!("{:.0}%", 100. * self.pose(s).zoom_over_fit));
        super::status::actions(
            &zoom,
            &[(
                super::Action::Hover,
                l.t("Zoom relative to Fit view.", "相对于适配视图的缩放比例。"),
            )],
        );
    }

    fn sync_button(&mut self, ui: &mut egui::Ui, s: &Source) {
        let l = self.config.language;
        let browser = self.tool.view() == OutputView::Browser;
        let label = if browser {
            l.t("Sync to stream", "与流输出同步")
        } else {
            l.t("Sync to browser", "与浏览器输出同步")
        };
        let state = if s.sizes_linked {
            l.t("Sizes linked.", "尺寸已同步。")
        } else {
            l.t("Independent sizes.", "尺寸独立。")
        };
        let direction = if browser {
            l.t(
                "Match the browser dimensions and view to the stream.",
                "将浏览器尺寸和视图与流输出对齐。",
            )
        } else {
            l.t(
                "Match the stream dimensions and view to the browser.",
                "将流输出尺寸和视图与浏览器对齐。",
            )
        };
        let hint = format!("{state} {direction}");
        let sync = self.chrome.button(
            ui,
            if s.sizes_linked { "link" } else { "link-break" },
            label,
            &hint,
            s.sizes_linked,
            true,
        );
        ui.ctx()
            .accesskit_node_builder(sync.id, |node| node.set_description(hint));
        if sync.clicked() {
            self.sync_here(s);
        }
    }

    fn preview_controls(&mut self, ui: &mut egui::Ui, s: &Source) {
        let l = self.config.language;
        let (icon, label, hint) = if self.config.energy_saving {
            (
                "eye",
                l.t("Show preview", "显示预览"),
                l.t(
                    "Show this source in the local preview.",
                    "在本地预览中显示此来源。",
                ),
            )
        } else {
            (
                "eye-off",
                l.t("Hide preview", "隐藏预览"),
                l.t(
                    "Hide the local preview. Spout output continues.",
                    "隐藏本地预览。Spout 输出将继续。",
                ),
            )
        };
        if self
            .chrome
            .button(ui, icon, label, hint, false, true)
            .clicked()
        {
            self.config.energy_saving = !self.config.energy_saving;
            self.preview = None;
            self.last_preview = None;
            self.schedule_workspace();
        }
        let running = self.runtime.active.contains_key(&s.id);
        if self
            .chrome
            .button(
                ui,
                "reload",
                l.t("Reload", "重新加载"),
                if running {
                    l.t("Reload the current web page.", "重新加载当前网页。")
                } else {
                    l.t(
                        "Start output to reload the web page.",
                        "启动输出后即可重新加载网页。",
                    )
                },
                false,
                running,
            )
            .clicked()
        {
            (self.runtime.api.reload)(s.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ToolMode, ViewPose};
    use crate::ui::history_tests::fixture;
    use crate::{
        history::Direction::{Redo, Undo},
        native::test_backend::{Event, EVENTS},
        transform,
    };

    #[test]
    fn output_toolbar_stays_in_one_row_and_exposes_sync_state() {
        use eframe::egui;
        let (mut app, _temp) = fixture();
        let ctx = egui::Context::default();
        crate::appearance::install(&ctx);
        ctx.enable_accesskit();
        let mut source = app.session.doc.sources[0].clone();

        for (width, browser, linked, hidden) in [
            (375., true, true, false),
            (375., false, false, true),
            (650., true, false, true),
            (650., false, true, false),
        ] {
            app.set_tool(if browser {
                ToolMode::BrowserMain
            } else {
                ToolMode::StreamMain
            });
            source.sizes_linked = linked;
            app.config.energy_saving = hidden;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 100.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.output_toolbar(ui, &source));
                },
            );
            let tree = output.platform_output.accesskit_update.unwrap();
            let node = |name| {
                tree.nodes
                    .iter()
                    .find_map(|(_, n)| (n.label() == Some(name)).then_some(n))
            };
            let sync = if browser {
                "Sync to stream"
            } else {
                "Sync to browser"
            };
            assert!(node(sync)
                .unwrap()
                .description()
                .unwrap()
                .starts_with(if linked {
                    "Sizes linked."
                } else {
                    "Independent sizes."
                }));
            let mut controls = vec!["Browser output", "Stream output", "Main"];
            if browser {
                controls.push("Pointer");
            }
            controls.extend([
                sync,
                "Fit view",
                "Reload",
                if hidden {
                    "Show preview"
                } else {
                    "Hide preview"
                },
            ]);
            let mut right = 0.;
            let center_y = |rect: egui::accesskit::Rect| (rect.y0 + rect.y1) / 2.;
            let top = center_y(node("Main").unwrap().bounds().unwrap());
            for name in controls {
                let rect = node(name).unwrap().bounds().unwrap();
                assert!(
                    (center_y(rect) - top).abs() < 1.,
                    "{name} moved to another row"
                );
                assert!(
                    rect.x0 >= right && rect.x1 <= f64::from(width),
                    "{name} overlaps or clips at {width}: {rect:?}"
                );
                right = rect.x1;
            }
        }
    }

    #[test]
    fn no_history_for_navigation() {
        use ToolMode::*;
        let (mut app, _temp) = fixture();
        let source = app.session.doc.sources[0].clone();
        app.resize_from_preview(1, [720, 480]);
        app.replay(Undo).unwrap();
        app.set_tool(StreamMain);
        let pose = ViewPose {
            center_uv: [0.3, 0.2],
            zoom_over_fit: 2.,
        };
        app.navigate(&source, pose);
        app.set_tool(BrowserMain);
        assert_eq!(app.pose(&source), pose);
        assert!(!app.session.is_dirty());
        assert!(app.history.peek(Undo).is_none());
        app.replay(Redo).unwrap();
        assert_eq!(app.session.doc.sources[0].stream_size.width, 720);
    }

    #[test]
    fn clicking_sync_copies_dimensions_and_pose_in_button_direction() {
        use eframe::egui;
        use ToolMode::*;
        for (here, other) in [(StreamMain, BrowserMain), (BrowserMain, StreamMain)] {
            let (mut app, _temp) = fixture();
            app.set_tool(StreamMain);
            app.resize_from_preview(1, [640, 360]);
            let source = app.session.doc.sources[0].clone();
            let pose = ViewPose {
                center_uv: [0.2, 0.9],
                zoom_over_fit: 2.,
            };
            app.set_tool(other);
            app.navigate(&source, pose);
            app.set_tool(here);
            assert_eq!(app.pose(&source), ViewPose::default());
            let expected_size = if here == BrowserMain {
                source.stream_size
            } else {
                source.browser_size()
            };
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut frame = |events| {
                let source = app.session.doc.sources[0].clone();
                ctx.run(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .show(ctx, |ui| app.output_toolbar(ui, &source));
                    },
                )
                .platform_output
                .accesskit_update
                .unwrap()
            };
            // A second click in the linked state must leave the dimensions linked.
            for state in ["Independent sizes.", "Sizes linked."] {
                let tree = frame(vec![]);
                let name = if here == BrowserMain {
                    "Sync to stream"
                } else {
                    "Sync to browser"
                };
                let sync = tree
                    .nodes
                    .iter()
                    .find_map(|(_, n)| (n.label() == Some(name)).then_some(n))
                    .unwrap();
                assert!(sync.description().unwrap().starts_with(state));
                let rect = sync.bounds().unwrap();
                let pos = egui::pos2(
                    ((rect.x0 + rect.x1) / 2.) as f32,
                    ((rect.y0 + rect.y1) / 2.) as f32,
                );
                let button = |pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                frame(vec![egui::Event::PointerMoved(pos), button(true)]);
                frame(vec![button(false)]);
            }
            let synced = &app.session.doc.sources[0];
            assert!(synced.sizes_linked);
            assert_eq!(
                (synced.browser_size(), synced.stream_size),
                (expected_size, expected_size)
            );
            assert_eq!(app.pose(synced), pose);
            app.replay(Undo).unwrap();
            assert!(!app.session.doc.sources[0].sizes_linked);
            let newer = ViewPose {
                zoom_over_fit: 3.,
                ..pose
            };
            app.navigate(&source, newer);
            app.replay(Redo).unwrap();
            app.set_tool(other);
            assert_eq!(app.pose(&source), newer);
        }
    }

    #[test]
    fn stream_gesture_never_offers_a_browser_viewport() {
        use transform::Gesture::*;
        let (mut app, _temp) = fixture();
        app.toggle(1);
        EVENTS.with_borrow_mut(Vec::clear);
        app.set_tool(ToolMode::StreamMain);
        app.gesture(1, Begin, false);
        app.gesture(1, Update([640, 360]), false);
        app.gesture(1, Commit([640, 360]), false);
        EVENTS.with_borrow(|e| assert!(e.iter().all(|event| !matches!(event, Event::Offer(..)))));
        let s = &app.session.doc.sources[0];
        assert_eq!(
            (s.canvas.width, s.stream_size.width, s.sizes_linked),
            (1920, 640, false)
        );
    }
}
