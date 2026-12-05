use crate::{output_geometry::Size, workspace_state::ViewPose};
use eframe::egui::{self, PointerButton, Pos2, Rect, Ui, Vec2};

const CORNERS: [Vec2; 4] = [
    Vec2::new(-1., -1.),
    Vec2::new(1., -1.),
    Vec2::new(-1., 1.),
    Vec2::new(1., 1.),
];

struct Drag {
    center: Pos2,
    origin: Pos2,
    corner: Vec2,
    start: Vec2,
    zoom: f32,
    size: [u32; 2],
}

impl Drag {
    fn update(&mut self, pointer: Pos2, proportional: bool) {
        // Moving one corner expands both halves around the fixed preview center.
        let delta = (pointer - self.origin) * self.corner * (2. / self.zoom);
        let size = if proportional {
            let factor = 1. + delta.dot(self.start) / self.start.length_sq();
            self.start * factor.clamp(1. / self.start.min_elem(), 8192. / self.start.max_elem())
        } else {
            (self.start + delta).clamp(Vec2::splat(1.), Vec2::splat(8192.))
        };
        self.size = [size.x.round() as u32, size.y.round() as u32];
    }
}

fn corner_pos(rect: Rect, corner: Vec2) -> Pos2 {
    rect.center() + rect.size() * corner * 0.5
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Gesture {
    Begin,
    Update([u32; 2]),
    Commit([u32; 2]),
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Corner(usize);

fn fitted(area: Rect, pixels: Size) -> Vec2 {
    let dims = Vec2::new(pixels.width as f32, pixels.height as f32);
    dims * (0.8 * (area.width() / dims.x).min(area.height() / dims.y))
}

pub fn page_rect(area: Rect, pixels: Size, pose: ViewPose) -> Rect {
    let size = fitted(area, pixels) * pose.zoom_over_fit.clamp(1. / 16., 16.);
    let center = Vec2::from(pose.center_uv).clamp(Vec2::splat(-8192.), Vec2::splat(8192.));
    Rect::from_min_size(area.center() - center * size, size)
}

pub fn zoom_at(area: Rect, pixels: Size, pose: &mut ViewPose, p: Pos2, factor: f32) {
    let before = page_rect(area, pixels, *pose);
    let uv = (p - before.min) / before.size();
    pose.zoom_over_fit = (pose.zoom_over_fit * factor).clamp(1. / 16., 16.);
    let after = fitted(area, pixels) * pose.zoom_over_fit;
    pose.center_uv = (uv + (area.center() - p) / after).into();
}

/// The center of a handle must be visible. For tiny outputs choose the
/// closest corner instead of allowing overlapping hitboxes to steal it.
pub fn visible_handle_at(rect: Rect, clip: Rect, p: Pos2) -> Option<Corner> {
    if !clip.contains(p) {
        return None;
    }
    CORNERS
        .iter()
        .enumerate()
        .filter_map(|(i, &c)| {
            let pos = corner_pos(rect, c);
            let delta = p - pos;
            (clip.contains(pos) && delta.abs().max_elem() <= 13.)
                .then_some((Corner(i), delta.length_sq()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(corner, _)| corner)
}

#[derive(Default)]
pub struct Transform {
    drag: Option<Drag>,
    pan_last: Option<Pos2>,
}

impl Transform {
    pub fn pending_size(&self) -> Option<[u32; 2]> {
        self.drag.as_ref().map(|d| d.size)
    }

    pub fn cancel(&mut self) -> Option<Gesture> {
        self.pan_last = None;
        self.drag.take().map(|_| Gesture::Cancel)
    }

    pub fn interact(
        &mut self,
        ui: &Ui,
        source_id: u64,
        area: Rect,
        pixels: Size,
        pose: &mut ViewPose,
    ) -> (Rect, Vec<Gesture>) {
        let clip = area.intersect(ui.clip_rect());
        let rect = page_rect(area, pixels, *pose);
        let response = ui.interact(
            clip,
            ui.id().with(("output-transform", source_id)),
            egui::Sense::drag(),
        );
        let (cancel, pointer, shift, down) = ui.input(|i| {
            (
                !i.focused || i.key_pressed(egui::Key::Escape),
                i.pointer.interact_pos(),
                i.modifiers.shift,
                i.pointer.primary_down(),
            )
        });
        let mut events = Vec::new();
        let released = response.drag_stopped_by(PointerButton::Primary);
        if cancel || (!down && !released) {
            events.extend(self.cancel());
        }
        if !cancel && response.drag_started_by(PointerButton::Primary) {
            if let Some(origin) = ui.input(|i| i.pointer.press_origin()) {
                if let Some(Corner(i)) = visible_handle_at(rect, clip, origin) {
                    self.drag = Some(Drag {
                        center: rect.center(),
                        origin,
                        corner: CORNERS[i],
                        start: Vec2::new(pixels.width as f32, pixels.height as f32),
                        zoom: rect.width() / pixels.width as f32,
                        size: [pixels.width, pixels.height],
                    });
                    events.push(Gesture::Begin);
                } else if clip.contains(origin) && rect.contains(origin) {
                    self.pan_last = Some(origin);
                }
            }
        }
        if let Some(p) = pointer {
            if let Some(d) = &mut self.drag {
                let previous = d.size;
                d.update(p, shift);
                if previous != d.size {
                    events.push(Gesture::Update(d.size));
                }
            } else if let Some(last) = &mut self.pan_last {
                pose.center_uv = (Vec2::from(pose.center_uv) - (p - *last) / rect.size()).into();
                *last = p;
            } else if !cancel && !down && response.hovered() && rect.contains(p) {
                let wheel = ui.input(|i| i.raw_scroll_delta.y);
                if wheel != 0. {
                    zoom_at(area, pixels, pose, p, (wheel / 240.).exp2());
                }
            }
        }
        let preview_rect = self.drag.as_ref().map_or_else(
            || page_rect(area, pixels, *pose),
            |d| {
                Rect::from_center_size(
                    d.center,
                    Vec2::new(d.size[0] as f32, d.size[1] as f32) * d.zoom,
                )
            },
        );
        if let Some(p) = pointer.filter(|_| response.hovered() || response.dragged()) {
            if let Some(c) =
                self.drag.as_ref().map(|d| d.corner).or_else(|| {
                    visible_handle_at(preview_rect, clip, p).map(|Corner(i)| CORNERS[i])
                })
            {
                ui.ctx().set_cursor_icon(if c.x == c.y {
                    egui::CursorIcon::ResizeNwSe
                } else {
                    egui::CursorIcon::ResizeNeSw
                });
            } else if self.pan_last.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            } else if preview_rect.contains(p) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
        }
        if released {
            self.pan_last = None;
            if let Some(d) = self.drag.take() {
                if d.size == [d.start.x as u32, d.start.y as u32] {
                    events.push(Gesture::Cancel);
                } else {
                    events.push(Gesture::Commit(d.size));
                }
            }
        }
        (preview_rect, events)
    }
}

pub fn paint(ui: &Ui, area: Rect, rect: Rect, paint_handles: bool) {
    let painter = ui.painter_at(area);
    let accent = crate::appearance::accent(ui.visuals().dark_mode);
    painter.rect_stroke(rect, 2., (1., accent), egui::StrokeKind::Inside);
    if !paint_handles {
        return;
    }
    for corner in CORNERS {
        if !painter.clip_rect().contains(corner_pos(rect, corner)) {
            continue;
        }
        let handle = Rect::from_center_size(corner_pos(rect, corner), Vec2::splat(9.));
        painter.rect_filled(handle, 2., ui.visuals().panel_fill);
        painter.rect_stroke(handle, 2., (1.5, accent), egui::StrokeKind::Inside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, RawInput};

    struct DragHarness {
        ctx: egui::Context,
        area: Rect,
        transform: Transform,
        pose: ViewPose,
    }

    impl DragHarness {
        fn new() -> Self {
            Self {
                ctx: egui::Context::default(),
                area: Rect::from_min_size(egui::pos2(25., 25.), Vec2::new(500., 350.)),
                transform: Transform::default(),
                pose: ViewPose::default(),
            }
        }

        fn frame(&mut self, events: Vec<Event>, shift: bool) -> (Rect, Vec<Gesture>) {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(600.))),
                events,
                modifiers: Modifiers {
                    shift,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut result = None;
            let _ = self.ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    result = Some(self.transform.interact(
                        ui,
                        7,
                        self.area,
                        Size {
                            width: 800,
                            height: 400,
                        },
                        &mut self.pose,
                    ));
                });
            });
            result.unwrap()
        }
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn zoom_keeps_point_under_cursor() {
        let mut h = DragHarness::new();
        let initial = h.frame(vec![], false).0;
        let p = initial.center() + Vec2::new(45., -23.);
        let uv = (p - initial.min) / initial.size();
        let (after, events) = h.frame(
            vec![
                Event::PointerMoved(p),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: Vec2::new(0., 3.),
                    modifiers: Modifiers::NONE,
                },
            ],
            false,
        );
        assert!(after.width() > initial.width());
        assert!(((p - after.min) / after.size() - uv).length() < 0.00001);
        assert!(events.is_empty());
    }

    #[test]
    fn pan_does_not_move_output() {
        let mut h = DragHarness::new();
        let initial = h.frame(vec![], false).0;
        let p = initial.center();
        let end = p + Vec2::new(24., 13.);
        assert!(h
            .frame(vec![Event::PointerMoved(p), button(p, true)], false)
            .1
            .is_empty());
        let (rect, events) = h.frame(vec![Event::PointerMoved(end)], false);
        assert_eq!(rect, initial.translate(end - p));
        assert!(events.is_empty());
        assert!(h.frame(vec![button(end, false)], false).1.is_empty());
    }

    #[test]
    fn clipped_corner_cannot_start_resize() {
        let mut h = DragHarness::new();
        let original = h.frame(vec![], false).0;
        let p = original.center();
        h.frame(vec![Event::PointerMoved(p), button(p, true)], false);
        let end = p + Vec2::new(55., 0.);
        h.frame(vec![Event::PointerMoved(end)], false);
        let moved = h.frame(vec![button(end, false)], false).0;
        assert!(moved.right() > h.area.right());
        let at_clip = egui::pos2(h.area.right() - 2., moved.bottom());
        let (_, events) = h.frame(
            vec![Event::PointerMoved(at_clip), button(at_clip, true)],
            false,
        );
        assert!(events.is_empty());
        assert!(h.transform.pending_size().is_none());
    }

    #[test]
    fn each_corner_resizes_about_center_and_commits_only_on_release() {
        for corner in CORNERS {
            let mut g = DragHarness::new();
            let (rect, _) = g.frame(vec![], false);
            let pos = corner_pos(rect, corner);
            g.frame(vec![Event::PointerMoved(pos), button(pos, true)], false);
            let end = pos + Vec2::new(-40., 15.) * corner;
            let (rect, events) = g.frame(vec![Event::PointerMoved(end)], false);
            assert_eq!(events, [Gesture::Update([640, 460])]);
            assert_eq!(rect.center(), g.area.center());
            assert_eq!(g.transform.pending_size().unwrap(), [640, 460]);
            let (locked, _) = g.frame(vec![], true);
            assert_eq!(locked.width(), locked.height() * 2.);
            let (_, events) = g.frame(vec![button(end, false)], false);
            assert_eq!(events.last(), Some(&Gesture::Commit([640, 460])));
            assert!(g.frame(vec![], false).1.is_empty());
        }
    }

    #[test]
    fn shift_release_commits_original_ratio_and_escape_discards_drag() {
        let mut g = DragHarness::new();
        let pos = g.frame(vec![], false).0.right_bottom();
        g.frame(vec![Event::PointerMoved(pos), button(pos, true)], false);
        let end = pos - Vec2::new(60., 5.);
        g.frame(vec![Event::PointerMoved(end)], true);
        let (_, events) = g.frame(vec![button(end, false)], true);
        let [Gesture::Commit([w, h])] = events.as_slice() else {
            panic!("expected a single commit, got {events:?}");
        };
        let (w, h) = (*w, *h);
        assert!(w < 800 && w.abs_diff(2 * h) <= 1);
        g.frame(vec![], false);
        g.frame(vec![Event::PointerMoved(pos), button(pos, true)], false);
        g.frame(vec![Event::PointerMoved(end)], false);
        g.frame(
            vec![Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            false,
        );
        assert!(g.transform.pending_size().is_none());
        assert!(g.frame(vec![button(end, false)], false).1.is_empty());
    }

    #[test]
    fn live_gesture_emits_begin_updates_and_one_commit() {
        let mut g = DragHarness::new();
        let pos = g.frame(vec![], false).0.right_bottom();
        assert_eq!(
            g.frame(vec![Event::PointerMoved(pos), button(pos, true)], false)
                .1,
            [Gesture::Begin]
        );
        let end = pos + Vec2::new(-40., 15.);
        assert_eq!(
            g.frame(vec![Event::PointerMoved(end)], false).1,
            [Gesture::Update([640, 460])]
        );
        assert!(g.frame(vec![], false).1.is_empty());
        assert_eq!(
            g.frame(vec![button(end, false)], false).1,
            [Gesture::Commit([640, 460])]
        );
        assert!(g.frame(vec![], false).1.is_empty());
    }

    #[test]
    fn live_gesture_return_to_start_cancels() {
        let mut g = DragHarness::new();
        let pos = g.frame(vec![], false).0.right_bottom();
        g.frame(vec![Event::PointerMoved(pos), button(pos, true)], false);
        g.frame(vec![Event::PointerMoved(pos - Vec2::splat(20.))], false);
        assert_eq!(
            g.frame(vec![Event::PointerMoved(pos)], false).1,
            [Gesture::Update([800, 400])]
        );
        assert_eq!(
            g.frame(vec![button(pos, false)], false).1,
            [Gesture::Cancel]
        );
        assert!(g.frame(vec![], false).1.is_empty());
    }

    #[test]
    fn live_gesture_escape_and_external_cancel_end_once() {
        let mut g = DragHarness::new();
        let original = g.frame(vec![], false).0;
        let pos = original.right_bottom();
        let end = pos - Vec2::splat(20.);
        g.frame(vec![Event::PointerMoved(pos), button(pos, true)], false);
        g.frame(vec![Event::PointerMoved(end)], false);
        let (rect, events) = g.frame(
            vec![Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            false,
        );
        assert_eq!(events, [Gesture::Cancel]);
        assert_eq!(rect, original);
        assert!(g.frame(vec![button(end, false)], false).1.is_empty());

        g.frame(vec![Event::PointerMoved(pos), button(pos, true)], false);
        g.frame(vec![Event::PointerMoved(end)], false);
        assert_eq!(g.transform.cancel(), Some(Gesture::Cancel));
        assert_eq!(g.transform.cancel(), None);
        assert!(g.frame(vec![button(end, false)], false).1.is_empty());
    }

    #[test]
    fn bounds_respect_aspect_ratio_at_both_limits() {
        let mut drag = Drag {
            center: Pos2::ZERO,
            start: Vec2::new(800., 400.),
            origin: Pos2::ZERO,
            corner: Vec2::splat(1.),
            zoom: 1.,
            size: [800, 400],
        };
        for (end, expected) in [(20000., [8192, 4096]), (-20000., [2, 1])] {
            drag.update(egui::pos2(end, end), true);
            assert_eq!(drag.size, expected);
        }
        drag.update(egui::pos2(20000., -20000.), false);
        assert_eq!(drag.size, [8192, 1]);
    }
}
