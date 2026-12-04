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
        let l = self.config.language;
        ui.horizontal_wrapped(|ui| {
            for (tool, label) in [
                (ToolMode::BrowserMain, l.t("Browser output", "浏览器输出")),
                (ToolMode::StreamMain, l.t("Stream output", "流输出")),
            ] {
                if ui
                    .selectable_label(self.tool.view() == tool.view(), label)
                    .clicked()
                {
                    self.set_tool(tool);
                }
            }
            ui.separator();
            if ui
                .selectable_label(self.tool != ToolMode::BrowserPointer, l.t("Main", "主工具"))
                .on_hover_text(l.t(
                    "Drag to pan · Scroll to zoom · Drag a corner to resize
Hold Shift to keep proportions · Esc cancels a resize",
                    "拖动平移 · 滚轮缩放 · 拖动角点调整尺寸
按住 Shift 锁定宽高比 · Esc 取消调整",
                ))
                .clicked()
            {
                self.set_tool(match self.tool.view() {
                    OutputView::Browser => ToolMode::BrowserMain,
                    OutputView::Stream => ToolMode::StreamMain,
                });
            }
            if self.tool.view() == OutputView::Browser {
                let live = self.runtime.active.get(&s.id).is_some_and(|a| {
                    !a.paused && a.stats.failed == 0 && a.stats.browser_frames > 0
                }) && !self.config.energy_saving;
                if ui
                    .add_enabled(
                        live,
                        egui::Button::new(l.t("Pointer", "指针"))
                            .small()
                            .selected(self.tool == ToolMode::BrowserPointer),
                    )
                    .on_hover_text(l.t("Interact with the live web page", "与当前网页交互"))
                    .clicked()
                {
                    self.set_tool(ToolMode::BrowserPointer);
                }
            }
            if ui.small_button(l.t("Fit view", "适配视图")).clicked() {
                self.cancel_resize();
                self.navigate(s, ViewPose::default());
            }
            ui.small(format!("{:.0}%", 100. * self.pose(s).zoom_over_fit));
            let label = match self.tool.view() {
                OutputView::Browser => l.t("Sync to stream", "与流输出同步"),
                OutputView::Stream => l.t("Sync to browser", "与浏览器输出同步"),
            };
            if ui.small_button(label).clicked() {
                self.sync_here(s);
            }
        });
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
    fn sync_copies_pose_in_button_direction() {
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
            app.sync_here(&source);
            assert!(app.session.doc.sources[0].sizes_linked);
            assert_eq!(app.pose(&source), pose);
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
