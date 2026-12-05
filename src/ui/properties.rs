use super::*;

#[derive(Clone, Copy)]
pub(super) enum Field {
    Label,
    Address,
    Sender,
    Dimensions(OutputView, Option<usize>),
    Fps,
    Scale,
}

pub(super) fn confirmed(r: &egui::Response) -> bool {
    r.lost_focus() && r.ctx.input(|i| i.key_pressed(egui::Key::Enter))
}

impl App {
    /// Commit only the confirmed property. The other inspector fields can
    /// contain unfinished text, including invalid URLs and multiline CSS.
    pub(super) fn apply_field(&mut self, id: u64, field: Field) {
        if !matches!(field, Field::Scale) {
            self.finish_scale();
            self.cancel_resize();
        }
        let Some(draft) = self.drafts.get(&id) else {
            return;
        };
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
        match field {
            Field::Label => next.label.clone_from(&draft.label),
            Field::Address => next.address.clone_from(&draft.address),
            Field::Sender => next.name.clone_from(&draft.name),
            Field::Fps => next.canvas.fps = draft.canvas.fps,
            Field::Scale => next.canvas.scale = draft.canvas.scale,
            Field::Dimensions(view, axis) => {
                let (old, draft) = if view == OutputView::Browser {
                    (next.browser_size(), draft.browser_size())
                } else {
                    (next.stream_size, draft.stream_size)
                };
                let size = match axis {
                    Some(0) => Size {
                        width: draft.width,
                        ..old
                    },
                    Some(_) => Size {
                        height: draft.height,
                        ..old
                    },
                    None => draft, // aspect lock couples the two fields
                };
                if let Err(error) = next.edit_size(SizeEdit::Resize(view, size)) {
                    self.notice = error;
                    return;
                }
            }
        }
        if let Err(error) = self.commit_source(next, true) {
            self.cancel_resize();
            self.notice = error;
        }
    }

    pub(super) fn offer_scale(&mut self, id: u64, scale: f32, minimized: bool) {
        if self.scale_edit != Some(id) {
            self.cancel_resize();
            self.scale_edit = Some(id);
            if self.can_preview(id, minimized) {
                self.resize_owner = Some(id);
                (self.runtime.api.begin_resize)(id);
            }
        }
        if self.resize_owner == Some(id) {
            if let Some(s) = self.session.doc.sources.iter().find(|s| s.id == id) {
                (self.runtime.api.offer_viewport)(id, s.canvas.width, s.canvas.height, scale);
            }
        }
    }
    pub(super) fn finish_scale(&mut self) {
        if let Some(id) = self.scale_edit {
            self.apply_field(id, Field::Scale);
            self.scale_edit = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::test_backend::{Event, EVENTS};

    #[test]
    fn enter_leaves_other_drafts_and_failed_edits_intact() {
        let (mut app, _dir) = history_tests::fixture();
        let original = app.session.doc.sources[0].clone();
        let draft = app.drafts.get_mut(&1).unwrap();
        draft.address = "https://reject.example/".into();
        draft.label = "New label".into();
        draft.css = "body {\n".into();
        app.runtime.start(&original, true).unwrap();
        app.apply_field(1, Field::Label);
        assert_eq!(app.session.doc.sources[0].label, "New label");
        assert_eq!(app.session.doc.sources[0].address, original.address);
        app.apply_field(1, Field::Address);
        assert_eq!(app.session.doc.sources[0].address, original.address);
        assert!(!app.notice.is_empty());
        assert_eq!(app.drafts[&1].css, "body {\n");
        assert_eq!(app.drafts[&1].address, "https://reject.example/");
        app.drafts.get_mut(&1).unwrap().canvas.fps = 40;
        app.apply_field(1, Field::Fps);
        assert_eq!(app.session.doc.sources[0].canvas.fps, 40);
        assert_eq!(app.session.doc.sources[0].css, original.css);
    }

    #[test]
    fn unlocked_dimension_confirms_one_axis_and_locked_dimension_confirms_both() {
        let (mut app, _dir) = history_tests::fixture();
        let d = &mut app.drafts.get_mut(&1).unwrap().canvas;
        d.width = 800;
        d.height = 450;
        app.apply_field(1, Field::Dimensions(OutputView::Browser, Some(1)));
        assert_eq!(
            app.session.doc.sources[0].browser_size(),
            Size {
                width: 1920,
                height: 450
            }
        );
        assert_eq!(app.drafts[&1].canvas.width, 800);
        app.apply_field(1, Field::Dimensions(OutputView::Browser, None));
        assert_eq!(
            app.session.doc.sources[0].stream_size,
            Size {
                width: 800,
                height: 450
            }
        );
        assert!(app.session.doc.sources[0].sizes_linked);
    }

    #[test]
    fn live_scale_offers_do_not_publish_other_properties_or_record_each_sample() {
        let (mut app, _dir) = history_tests::fixture();
        let original = app.session.doc.sources[0].clone();
        app.runtime.start(&original, true).unwrap();
        app.drafts.get_mut(&1).unwrap().canvas.width = 670;
        for value in [1.5, 2.0] {
            app.drafts.get_mut(&1).unwrap().canvas.scale = value;
            app.offer_scale(1, value, false);
            assert!(app.session.doc.sources[0] == original);
            assert!(app.history.peek(Direction::Undo).is_none());
        }
        app.finish_scale();
        assert_eq!(app.session.doc.sources[0].canvas.scale, 2.0);
        assert_eq!(
            app.session.doc.sources[0].canvas.width,
            original.canvas.width
        );
        assert_eq!(app.drafts[&1].canvas.width, 670);
        EVENTS.with_borrow(|events| {
            assert_eq!(
                events,
                &[
                    Event::Open(1),
                    Event::Begin(1),
                    Event::Offer(1, 1920, 1080, 1.5),
                    Event::Offer(1, 1920, 1080, 2.0),
                    Event::End(1, (&original).into(), 2.0, 1)
                ]
            )
        });
        app.replay(Direction::Undo).unwrap();
        assert!(app.session.doc.sources[0] == original);
        assert!(app.history.peek(Direction::Undo).is_none());
        for action in [false, true] {
            app.select(Some(1));
            app.drafts.get_mut(&1).unwrap().canvas.scale = 3.;
            app.offer_scale(1, 3., false);
            if action {
                app.select(Some(2));
            } else {
                app.cancel_resize();
            }
            assert_eq!(app.drafts[&1].canvas.scale, 1.);
            assert!(app.scale_edit.is_none() && app.resize_owner.is_none());
            assert!(app.session.doc.sources[0] == original);
            assert!(app.history.peek(Direction::Undo).is_none());
        }
    }
}
