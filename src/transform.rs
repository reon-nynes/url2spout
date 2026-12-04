use eframe::egui::{self, PointerButton, Pos2, Rect, Ui, Vec2};

const CORNERS: [Vec2; 4] = [
    Vec2::new(-1., -1.),
    Vec2::new(1., -1.),
    Vec2::new(-1., 1.),
    Vec2::new(1., 1.),
];

struct Drag {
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

#[derive(Default)]
pub struct Transform {
    drag: Option<Drag>,
    zoom: Option<f32>,
}

impl Transform {
    pub fn pending_size(&self) -> Option<[u32; 2]> {
        self.drag.as_ref().map(|d| d.size)
    }

    pub fn cancel(&mut self) -> Option<Gesture> {
        self.drag.take().map(|_| Gesture::Cancel)
    }

    pub fn interact(
        &mut self,
        ui: &Ui,
        source_id: u64,
        area: Rect,
        pixels: [u32; 2],
    ) -> (Rect, Vec<Gesture>) {
        let start = Vec2::new(pixels[0] as f32, pixels[1] as f32);
        // Leave room to grab a handle and enlarge the fitted page in either direction.
        let full_fit = (area.width() / start.x).min(area.height() / start.y);
        let fit = self.zoom.unwrap_or(full_fit * 0.80).clamp(
            (48. / start.max_elem()).min(full_fit * 0.80),
            full_fit * 0.94,
        );
        if self.zoom.is_some() {
            self.zoom = Some(fit);
        }
        let preview_rect = |drag: &Option<Drag>| {
            let size = drag.as_ref().map_or(start * fit, |d| {
                Vec2::new(d.size[0] as f32, d.size[1] as f32) * d.zoom
            });
            Rect::from_center_size(area.center(), size)
        };
        let rect = preview_rect(&self.drag);
        let (cancel, pointer, shift, down) = ui.input(|i| {
            (
                !i.focused || i.key_pressed(egui::Key::Escape),
                i.pointer.interact_pos(),
                i.modifiers.shift,
                i.pointer.primary_down(),
            )
        });
        let mut events = Vec::new();
        let mut released = false;
        for (index, corner) in CORNERS.iter().copied().enumerate() {
            let pos = corner_pos(rect, corner);
            // Keep all four targets reachable even for a one-pixel-wide canvas.
            let quadrant = Rect::from_two_pos(area.center(), corner_pos(area, corner));
            let hit = Rect::from_center_size(pos, Vec2::splat(26.)).intersect(quadrant);
            let response = ui.interact(
                hit,
                ui.id().with(("resize-corner", source_id, index)),
                egui::Sense::drag(),
            );
            let cursor = if corner.x == corner.y {
                egui::CursorIcon::ResizeNwSe
            } else {
                egui::CursorIcon::ResizeNeSw
            };
            if response.hovered() || response.dragged() {
                ui.ctx().set_cursor_icon(cursor);
            }
            if !cancel && response.drag_started_by(PointerButton::Primary) {
                if let Some(origin) = ui.input(|i| i.pointer.press_origin()) {
                    self.drag = Some(Drag {
                        origin,
                        corner,
                        start,
                        zoom: fit,
                        size: pixels,
                    });
                    events.push(Gesture::Begin);
                }
            }
            released |= response.drag_stopped_by(PointerButton::Primary);
        }
        if cancel || (!down && !released) {
            events.extend(self.cancel());
        }
        if let (Some(d), Some(p)) = (self.drag.as_mut(), pointer) {
            let previous = d.size;
            d.update(p, shift);
            if d.size != previous {
                events.push(Gesture::Update(d.size));
            }
        }
        let rect = preview_rect(&self.drag);
        if released {
            if let Some(d) = self.drag.take() {
                if d.size == [d.start.x as u32, d.start.y as u32] {
                    events.push(Gesture::Cancel);
                } else {
                    self.zoom = Some(fit);
                    events.push(Gesture::Commit(d.size));
                }
            }
        }
        (rect, events)
    }
}

pub fn paint(ui: &Ui, area: Rect, rect: Rect) {
    let painter = ui.painter_at(area);
    let accent = crate::appearance::accent(ui.visuals().dark_mode);
    painter.rect_stroke(rect, 2., (1., accent), egui::StrokeKind::Inside);
    for corner in CORNERS {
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
    }

    impl DragHarness {
        fn new() -> Self {
            Self {
                ctx: egui::Context::default(),
                area: Rect::from_min_size(egui::pos2(25., 25.), Vec2::new(500., 350.)),
                transform: Transform::default(),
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
                    result = Some(self.transform.interact(ui, 7, self.area, [800, 400]));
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
