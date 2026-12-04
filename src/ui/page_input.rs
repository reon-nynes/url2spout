use eframe::egui::{self, Pos2, Rect, Vec2};

#[derive(Clone, Copy)]
pub(super) struct InputTarget {
    pub id: u64,
    pub page: Rect,
    pub clip: Rect,
    pub css: Vec2,
}

use crate::browser_input::BrowserInput;
#[derive(Default)]
pub(super) struct PageInput {
    owner: Option<u64>,
    focused: bool,
    hover: bool,
    pointer: Option<Pos2>,
    css_pos: Pos2,
    buttons: u8,
    keys: Vec<(egui::Key, egui::Key)>,
    mods: u8,
}
fn modifiers(m: egui::Modifiers) -> u8 {
    u8::from(m.alt)
        | (u8::from(m.ctrl) << 1)
        | (u8::from(m.mac_cmd) << 2)
        | (u8::from(m.shift) << 3)
}
fn button_bit(b: egui::PointerButton) -> u8 {
    use egui::PointerButton::*;
    match b {
        Primary => 1,
        Secondary => 2,
        Middle => 4,
        Extra1 => 8,
        Extra2 => 16,
    }
}
impl PageInput {
    pub(super) fn focused(&self) -> bool {
        self.focused
    }
    fn send_mods(&mut self, id: u64, mods: u8, send: &mut impl FnMut(u64, BrowserInput)) {
        for bit in [1, 2, 4, 8] {
            if (self.mods ^ mods) & bit != 0 {
                self.mods ^= bit;
                send(
                    id,
                    BrowserInput::Modifier {
                        bit,
                        down: mods & bit != 0,
                        mods: self.mods,
                    },
                );
            }
        }
    }
    fn leave(&mut self, id: u64, send: &mut impl FnMut(u64, BrowserInput)) {
        if self.hover {
            send(
                id,
                BrowserInput::Move {
                    pos: egui::pos2(-1., -1.),
                    buttons: self.buttons,
                    mods: self.mods,
                },
            );
            self.hover = false;
        }
    }
    pub(super) fn release(&mut self, mut send: impl FnMut(u64, BrowserInput)) {
        if let Some(id) = self.owner.take() {
            for (key, physical) in self.keys.drain(..).rev() {
                send(
                    id,
                    BrowserInput::Key {
                        key,
                        physical,
                        down: false,
                        repeat: false,
                        mods: self.mods,
                        text: None,
                    },
                );
            }
            for button in [1, 2, 4, 8, 16] {
                if self.buttons & button != 0 {
                    self.buttons &= !button;
                    send(
                        id,
                        BrowserInput::Button {
                            pos: self.css_pos,
                            button,
                            down: false,
                            buttons: self.buttons,
                            mods: self.mods,
                        },
                    );
                }
            }
            self.send_mods(id, 0, &mut send);
            self.leave(id, &mut send);
            if self.focused {
                send(id, BrowserInput::Focus(false));
            }
        }
        self.focused = false;
        self.pointer = None;
    }

    /// Returns true when this frame's Esc or corner press transfers the tool to Main.
    pub(super) fn route(
        &mut self,
        raw: &mut egui::RawInput,
        mut target: Option<InputTarget>,
        mut send: impl FnMut(u64, BrowserInput),
    ) -> bool {
        use egui::Event::*;
        if !raw.focused || raw.events.iter().any(|e| matches!(e, WindowFocused(false))) {
            target = None;
        }
        if self.owner.is_some() && self.owner != target.map(|t| t.id) {
            self.release(&mut send);
        }
        let mut exit = false;
        let mut events = std::mem::take(&mut raw.events).into_iter().peekable();
        while let Some(event) = events.next() {
            let Some(t) = target else {
                raw.events.push(event);
                continue;
            };
            let inside = |p| t.clip.contains(p) && t.page.contains(p);
            let handle = |p| crate::transform::visible_handle_at(t.page, t.clip, p).is_some();
            let css = |p: Pos2| Pos2::ZERO + (p - t.page.min) / t.page.size() * t.css;
            let id = t.id;
            match &event {
                PointerMoved(p) => {
                    self.pointer = Some(*p);
                    if self.buttons != 0 || (inside(*p) && !handle(*p)) {
                        self.owner = Some(id);
                        self.hover = true;
                        self.css_pos = css(*p);
                        send(
                            id,
                            BrowserInput::Move {
                                pos: self.css_pos,
                                buttons: self.buttons,
                                mods: modifiers(raw.modifiers),
                            },
                        );
                        // egui still needs the physical cursor location to hit the next
                        // toolbar/handle. Its Main pan/zoom gesture is disabled in Pointer.
                    } else {
                        self.leave(id, &mut send);
                    }
                }
                PointerGone => {
                    self.pointer = None;
                    if self.buttons == 0 {
                        self.leave(id, &mut send);
                    }
                }
                PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: m,
                } => {
                    self.pointer = Some(*pos);
                    let bit = button_bit(*button);
                    if *pressed && (handle(*pos) || !inside(*pos)) {
                        self.release(&mut send);
                        exit = handle(*pos) && bit == 1;
                        // Hand this entire application gesture to the outer UI. A second
                        // press in this batch must not use the pre-click layout/source.
                        target = None;
                    } else if (*pressed && inside(*pos)) || (!pressed && self.buttons & bit != 0) {
                        self.owner = Some(id);
                        if *pressed && !self.focused {
                            send(id, BrowserInput::Focus(true));
                            self.focused = true;
                        }
                        self.send_mods(id, modifiers(*m), &mut send);
                        if *pressed {
                            self.buttons |= bit;
                        } else {
                            self.buttons &= !bit;
                        }
                        self.css_pos = css(*pos);
                        self.hover = true;
                        send(
                            id,
                            BrowserInput::Button {
                                pos: self.css_pos,
                                button: bit,
                                down: *pressed,
                                buttons: self.buttons,
                                mods: self.mods,
                            },
                        );
                        if self.buttons == 0 && !inside(*pos) {
                            self.leave(id, &mut send);
                        }
                        continue;
                    }
                }
                MouseWheel {
                    unit,
                    delta,
                    modifiers: m,
                } if self.pointer.is_some_and(|p| inside(p) && !handle(p)) => {
                    let factor = match unit {
                        egui::MouseWheelUnit::Point => Vec2::splat(1.),
                        egui::MouseWheelUnit::Line => Vec2::splat(40.),
                        egui::MouseWheelUnit::Page => t.css,
                    };
                    send(
                        id,
                        BrowserInput::Wheel {
                            pos: css(self.pointer.unwrap()),
                            delta: -*delta * factor,
                            mods: modifiers(*m),
                        },
                    );
                    continue;
                }
                Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                } => {
                    self.release(&mut send);
                    exit = true;
                    target = None;
                    continue;
                }
                Key {
                    key,
                    physical_key,
                    pressed,
                    repeat,
                    modifiers: m,
                } if self.focused => {
                    let physical = physical_key.unwrap_or(*key);
                    let k = (*key, physical);
                    let held = self.keys.iter().position(|&(_, p)| p == physical);
                    if !*pressed && held.is_none() {
                        continue;
                    }
                    self.send_mods(id, modifiers(*m), &mut send);
                    if *pressed && held.is_none() {
                        self.keys.push(k);
                    }
                    if !*pressed {
                        self.keys.remove(held.unwrap());
                    }
                    let text = if *pressed && matches!(events.peek(), Some(Text(_))) {
                        match events.next() {
                            Some(Text(s)) => Some(s),
                            _ => unreachable!(),
                        }
                    } else {
                        None
                    };
                    send(
                        id,
                        BrowserInput::Key {
                            key: *key,
                            physical,
                            down: *pressed,
                            repeat: *repeat || (*pressed && held.is_some()),
                            mods: self.mods,
                            text,
                        },
                    );
                    continue;
                }
                Text(s) | Paste(s) | Ime(egui::ImeEvent::Commit(s)) if self.focused => {
                    send(id, BrowserInput::Text(s.clone()));
                    continue;
                }
                Copy | Cut if self.focused => {
                    let key = if matches!(event, Copy) {
                        egui::Key::C
                    } else {
                        egui::Key::X
                    };
                    for down in [true, false] {
                        send(
                            id,
                            BrowserInput::Key {
                                key,
                                physical: key,
                                down,
                                repeat: false,
                                mods: 2,
                                text: None,
                            },
                        );
                    }
                    continue;
                }
                Ime(_) if self.focused => continue,
                _ => {}
            }
            raw.events.push(event);
        }
        if self.focused {
            self.send_mods(self.owner.unwrap(), modifiers(raw.modifiers), &mut send);
        }
        exit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2, Event, Key, Modifiers, PointerButton, RawInput};
    fn target(id: u64) -> InputTarget {
        // 1200x600 output at page scale 1.5, fit width 300 points, 200% zoom.
        // Client physical (187.5, 125) at Windows scale 1.25 is (150,100) points.
        InputTarget {
            id,
            page: Rect::from_min_size(pos2(-150., 25.), vec2(600., 300.)),
            clip: Rect::from_min_max(pos2(0., 50.), pos2(380., 325.)),
            css: vec2(800., 400.),
        }
    }
    fn press(p: Pos2, down: bool) -> Event {
        Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed: down,
            modifiers: Modifiers::NONE,
        }
    }
    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        }
    }
    fn run(
        state: &mut PageInput,
        dest: Option<InputTarget>,
        events: Vec<Event>,
    ) -> (Vec<Event>, Vec<(u64, BrowserInput)>, bool) {
        let mut raw = RawInput {
            events,
            ..Default::default()
        };
        let mut sent = vec![];
        let exit = state.route(&mut raw, dest, |id, e| sent.push((id, e)));
        (raw.events, sent, exit)
    }
    #[test]
    fn page_input_maps_full_rectangle_and_keeps_app_history_out_of_page_editing() {
        let mut state = PageInput::default();
        let p = pos2(150., 100.);
        let (raw, sent, _) = run(
            &mut state,
            Some(target(1)),
            vec![
                press(p, true),
                key(Key::Z),
                Event::Paste("世界".into()),
                press(pos2(-160., 99.), false),
            ],
        );
        assert!(raw.is_empty());
        assert!(sent.contains(&(
            1,
            BrowserInput::Button {
                pos: pos2(400., 100.),
                button: 1,
                down: true,
                buttons: 1,
                mods: 0
            }
        )));
        assert!(sent.iter().any(|(_, e)| matches!(
            e,
            BrowserInput::Key {
                key: Key::Z,
                down: true,
                mods: 2,
                ..
            }
        )));
        assert_eq!(
            sent.iter()
                .filter(|(_, e)| matches!(e, BrowserInput::Text(_)))
                .count(),
            1
        );
        assert!(sent.iter().any(|(id, e)| *id == 1
            && matches!(e,BrowserInput::Button { down:false,pos,.. } if pos.x<0.)));
    }
    #[test]
    fn page_input_releases_only_original_owner_on_switch_and_ignores_orphan_up() {
        let mut state = PageInput::default();
        let p = pos2(150., 100.);
        run(
            &mut state,
            Some(target(1)),
            vec![press(p, true), key(Key::A)],
        );
        let (_, sent, _) = run(&mut state, Some(target(2)), vec![press(p, false)]);
        assert!(sent.iter().all(|(id, _)| *id == 1));
        assert!(sent
            .iter()
            .any(|(_, e)| matches!(e, BrowserInput::Button { down: false, .. })));
        assert!(sent
            .iter()
            .any(|(_, e)| matches!(e, BrowserInput::Key { down: false, .. })));
        assert_eq!(sent.last(), Some(&(1, BrowserInput::Focus(false))));
    }
    #[test]
    fn page_input_visible_handle_passes_same_press_to_main() {
        let mut dest = target(1);
        dest.clip = dest.page;
        let e = press(dest.page.right_bottom(), true);
        let (raw, sent, exit) = run(&mut PageInput::default(), Some(dest), vec![e.clone()]);
        assert!(exit && raw.contains(&e) && sent.is_empty());
    }
    #[test]
    fn page_input_switch_drops_the_old_hover_position() {
        let mut state = PageInput::default();
        run(
            &mut state,
            Some(target(1)),
            vec![Event::PointerMoved(pos2(150., 100.))],
        );
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0., 1.),
            modifiers: Modifiers::NONE,
        };
        let (_, sent, _) = run(&mut state, Some(target(2)), vec![wheel]);
        assert!(
            !sent.iter().any(|(id, _)| *id == 2),
            "New page must acquire its own hover"
        );
    }
    #[test]
    fn page_input_focus_loss_releases_hold_and_skips_presses_in_stale_batch() {
        let mut state = PageInput::default();
        let p = pos2(150., 100.);
        run(
            &mut state,
            Some(target(1)),
            vec![press(p, true), key(Key::A)],
        );
        let (_, sent, _) = run(
            &mut state,
            Some(target(1)),
            vec![Event::WindowFocused(false), press(p, true)],
        );
        assert!(sent
            .iter()
            .any(|(_, e)| matches!(e, BrowserInput::Button { down: false, .. })));
        assert!(!sent
            .iter()
            .any(|(_, e)| matches!(e, BrowserInput::Button { down: true, .. })));
        assert_eq!(sent.last(), Some(&(1, BrowserInput::Focus(false))));
    }
    #[test]
    fn page_input_shortcut_focus_follows_the_outside_press_in_the_same_batch() {
        let mut state = PageInput::default();
        let p = pos2(150., 100.);
        run(
            &mut state,
            Some(target(1)),
            vec![press(p, true), press(p, false)],
        );
        let z = key(Key::Z);
        let outside = press(pos2(480., 600.), true);
        let (raw, sent, _) = run(
            &mut state,
            Some(target(1)),
            vec![outside.clone(), z.clone(), press(p, true)],
        );
        assert_eq!(raw, vec![outside, z, press(p, true)]);
        assert!(!sent.iter().any(|(_, e)| matches!(
            e,
            BrowserInput::Key { down: true, .. } | BrowserInput::Button { down: true, .. }
        )));
    }
    #[test]
    fn page_input_revalidates_a_previous_layout_before_accepting_a_press() {
        use crate::native::test_backend::{Event as Native, EVENTS};
        use crate::ui::{history_tests::fixture, ToolMode};
        use eframe::App as _;
        for condition in [
            "source",
            "main",
            "modal",
            "pause",
            "hidden",
            "no frame",
            "failure",
            "window size",
        ] {
            let (mut app, _temp) = fixture();
            app.toggle(1);
            app.runtime.active.get_mut(&1).unwrap().stats.browser_frames = 1;
            app.set_tool(ToolMode::BrowserPointer);
            app.input_target = Some(target(1));
            let mut raw = RawInput::default();
            match condition {
                "source" => app.selected = Some(2),
                "main" => app.tool = ToolMode::BrowserMain,
                "modal" => app.settings = true,
                "pause" => app.runtime.active.get_mut(&1).unwrap().paused = true,
                "hidden" => app.config.energy_saving = true,
                "no frame" => app.runtime.active.get_mut(&1).unwrap().stats.browser_frames = 0,
                "failure" => app.runtime.active.get_mut(&1).unwrap().stats.failed = 1,
                _ => raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
            }
            raw.events.push(press(pos2(150., 100.), true));
            app.raw_input_hook(&egui::Context::default(), &mut raw);
            assert_eq!(raw.events.len(), 1, "{condition}");
            EVENTS.with_borrow(|e| {
                assert!(
                    !e.iter().any(|x| matches!(x, Native::Input(..))),
                    "{condition}"
                )
            });
        }
    }
    #[test]
    fn page_input_stop_submits_releases_before_closing_the_native_source() {
        use crate::ui::{history_tests::fixture, ToolMode};
        use crate::{
            browser_input::InputKind::*,
            native::test_backend::{Event as Native, EVENTS},
        };
        use eframe::App as _;
        let (mut app, _temp) = fixture();
        app.toggle(1);
        app.runtime.active.get_mut(&1).unwrap().stats.browser_frames = 1;
        app.set_tool(ToolMode::BrowserPointer);
        app.input_target = Some(target(1));
        let mut raw = RawInput {
            events: vec![press(pos2(150., 100.), true), key(egui::Key::A)],
            ..Default::default()
        };
        app.raw_input_hook(&egui::Context::default(), &mut raw);
        assert!(raw.events.is_empty());
        EVENTS.with_borrow_mut(Vec::clear);
        app.toggle(1);
        EVENTS.with_borrow(|e| {
            assert_eq!(
                e,
                &[
                    Native::Input(1, Key),
                    Native::Input(1, Mouse),
                    Native::Input(1, Mouse),
                    Native::Input(1, Blur),
                    Native::Close(1)
                ]
            )
        });
    }
    #[test]
    fn page_input_main_and_unavailable_target_leave_app_input_untouched() {
        let events = vec![press(pos2(10., 10.), true), key(Key::Z)];
        let (raw, sent, exit) = run(&mut PageInput::default(), None, events.clone());
        assert_eq!(raw, events);
        assert!(sent.is_empty() && !exit);
    }
}
