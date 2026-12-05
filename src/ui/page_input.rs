use eframe::egui::{self, Pos2, Rect, Vec2};

#[derive(Clone, Copy)]
pub(super) struct InputTarget {
    pub id: u64,
    pub page: Rect,
    pub pixels_per_point: f32,
    pub clip: Rect,
    pub css: Vec2,
}

use crate::browser_input::BrowserInput;
// egui-winit emits semantic Cut/Copy/Paste on key-down (including repeats)
// but an ordinary Key on key-up. The semantic event has no physical code.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HeldKey {
    Normal { key: egui::Key, physical: egui::Key },
    Clipboard(&'static [egui::Key]),
}
impl HeldKey {
    fn matches(self, key: egui::Key, physical: egui::Key) -> bool {
        match self {
            Self::Normal { physical: held, .. } => held == physical,
            Self::Clipboard(triggers) => triggers.contains(&key),
        }
    }
    fn still_down(self, down: &impl Fn(egui::Key) -> bool) -> bool {
        match self {
            Self::Normal { key, .. } => down(key),
            Self::Clipboard(triggers) => triggers.iter().copied().any(down),
        }
    }
    fn clipboard(
        event: &egui::Event,
        down: &impl Fn(egui::Key) -> bool,
    ) -> Option<impl Iterator<Item = Self> + Clone> {
        use egui::Key::*;
        let candidates: &'static [_; 3] = match event {
            egui::Event::Cut => &[X, Delete, Cut],
            egui::Event::Copy => &[C, Insert, Copy],
            egui::Event::Paste(_) => &[V, Insert, Paste],
            _ => return None,
        };
        // Multiple aliases may be down at once. Track each independently so
        // releasing an unrelated held letter cannot release a held Insert.
        let held = candidates.map(down);
        let known = candidates
            .iter()
            .zip(held)
            .filter_map(|(key, down)| down.then_some(Self::Clipboard(std::slice::from_ref(key))));
        // A quick tap may already be up by the time this batch runs. Keep one
        // pending command until its ordered key-up identifies the trigger.
        let unknown = (!held.contains(&true)).then_some(Self::Clipboard(candidates));
        Some(known.chain(unknown))
    }
    fn owns_command(self, command: Self) -> bool {
        let Self::Clipboard(candidates) = command else {
            return false;
        };
        match self {
            Self::Normal { key, .. } => candidates.contains(&key),
            Self::Clipboard(held) => held.iter().any(|k| candidates.contains(k)),
        }
    }
}
#[derive(Default)]
pub(super) struct PageInput {
    owner: Option<u64>,
    focused: bool,
    hover: bool,
    pointer: Option<Pos2>,
    css_pos: Pos2,
    buttons: u8,
    last_click: Option<(u8, Pos2, std::time::Instant, u8)>,
    keys: Vec<HeldKey>,
    mods: u8,
    // Keys still held after their page stopped owning keyboard input.
    released: Vec<HeldKey>,
    window_blurred: bool,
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
    fn click_count(
        &mut self,
        button: u8,
        pos: Pos2,
        down: bool,
        pixels_per_point: f32,
        dpi: u32,
    ) -> u8 {
        #[link(name = "user32")]
        extern "system" {
            fn GetDoubleClickTime() -> u32;
            fn GetSystemMetricsForDpi(index: i32, dpi: u32) -> i32;
        }
        if !down {
            return self.last_click.filter(|c| c.0 == button).map_or(1, |c| c.3);
        }
        let now = std::time::Instant::now();
        let count = self
            .last_click
            .and_then(|(last, p, time, count)| {
                let delta = (pos - p).abs() * (2. * pixels_per_point);
                let within = unsafe {
                    now.duration_since(time).as_millis() <= u128::from(GetDoubleClickTime())
                        && delta.x <= GetSystemMetricsForDpi(36, dpi) as f32
                        && delta.y <= GetSystemMetricsForDpi(37, dpi) as f32
                };
                (button == last && within && count < 3).then_some(count + 1)
            })
            .unwrap_or(1);
        self.last_click = Some((button, pos, now, count));
        count
    }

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
            for held in self.keys.drain(..).rev() {
                self.released.push(held);
                // Clipboard commands already delivered their complete browser action.
                let HeldKey::Normal { key, physical } = held else {
                    continue;
                };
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
                            clicks: self.last_click.filter(|c| c.0 == button).map_or(1, |c| c.3),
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
        self.last_click = None;
        self.focused = false;
        self.pointer = None;
    }

    /// Returns true when this frame's Esc or corner press transfers the tool to Main.
    pub(super) fn route(
        &mut self,
        raw: &mut egui::RawInput,
        target: Option<InputTarget>,
        send: impl FnMut(u64, BrowserInput),
    ) -> bool {
        self.route_with_keys(raw, target, send, crate::browser_input::still_down)
    }

    fn route_with_keys(
        &mut self,
        raw: &mut egui::RawInput,
        mut target: Option<InputTarget>,
        mut send: impl FnMut(u64, BrowserInput),
        still_down: impl Fn(egui::Key) -> bool,
    ) -> bool {
        use egui::Event::*;
        // RawInput.focused is the final state of the frame. Prefer ordered
        // transitions whenever the integration supplies them.
        let explicit_focus = raw.events.iter().any(|e| matches!(e, WindowFocused(_)));
        let losing_focus =
            !raw.focused || raw.events.iter().any(|e| matches!(e, WindowFocused(false)));
        let mut stale_focus = self.focused && self.owner != target.map(|t| t.id) && losing_focus;
        if self.owner.is_some() && self.owner != target.map(|t| t.id) {
            self.release(&mut send);
        }
        if !explicit_focus && self.window_blurred == raw.focused {
            if raw.focused {
                self.released.retain(|held| held.still_down(&still_down));
            } else {
                self.release(&mut send);
            }
            self.window_blurred = !raw.focused;
        }

        // A synthetic key-up may precede or follow WindowFocused(false).
        // Defer that distinction to the OS snapshot on the next focus gain.
        let mut before_blur = Vec::new();
        let mut exit = false;
        let mut events = std::mem::take(&mut raw.events).into_iter().peekable();
        while let Some(event) = events.next() {
            if let WindowFocused(focused) = event {
                if !focused {
                    self.release(&mut send);
                    for k in before_blur.drain(..) {
                        if !self.released.contains(&k) {
                            self.released.push(k);
                        }
                    }
                } else if self.window_blurred {
                    self.released.retain(|held| held.still_down(&still_down));
                }
                stale_focus = false;
                self.window_blurred = !focused;
                raw.events.push(event);
                continue;
            }
            // winit does not preserve its repeat flag in RawInput. Match
            // physical keys even when focus/tool/source changed earlier this frame.
            if let Key {
                key,
                physical_key,
                pressed,
                ..
            } = &event
            {
                let physical = physical_key.unwrap_or(*key);
                if let Some(i) = self
                    .released
                    .iter()
                    .position(|held| held.matches(*key, physical))
                {
                    if !pressed {
                        if !self.window_blurred {
                            let k = self.released.swap_remove(i);
                            if losing_focus {
                                before_blur.push(k);
                            }
                        }
                    } else if matches!(events.peek(), Some(Text(_))) {
                        events.next();
                    }
                    continue;
                }
            }
            if (self.window_blurred || stale_focus)
                && matches!(
                    event,
                    Key { pressed: true, .. } | Text(_) | Paste(_) | Copy | Cut | Ime(_)
                )
            {
                continue;
            }
            if self.window_blurred {
                // Preserve outer widget releases and the focus event itself.
                if !matches!(event, PointerButton { pressed: true, .. }) {
                    raw.events.push(event);
                }
                continue;
            }
            if self.focused || !self.released.is_empty() {
                if let Some(commands) = HeldKey::clipboard(&event, &still_down) {
                    let blocked = commands
                        .clone()
                        .any(|c| self.released.iter().any(|held| held.owns_command(c)));
                    for command in commands {
                        if !self
                            .keys
                            .iter()
                            .chain(&self.released)
                            .any(|held| held.owns_command(command))
                        {
                            if blocked {
                                // An ambiguous repeat was suppressed. Keep every
                                // newly observed trigger suppressed until its up.
                                self.released.push(command);
                            } else if self.focused {
                                self.keys.push(command);
                            }
                        }
                    }
                    if blocked {
                        continue;
                    }
                }
            }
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
                                clicks: self.click_count(
                                    bit,
                                    *pos,
                                    *pressed,
                                    t.pixels_per_point,
                                    (96. * raw.viewport().native_pixels_per_point.unwrap_or(1.))
                                        .round() as u32,
                                ),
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
                    let k = HeldKey::Normal {
                        key: *key,
                        physical,
                    };
                    let held = self
                        .keys
                        .iter()
                        .position(|held| held.matches(*key, physical));
                    if !*pressed && held.is_none() {
                        continue;
                    }
                    self.send_mods(id, modifiers(*m), &mut send);
                    if *pressed {
                        if let Some(i) = held {
                            self.keys[i] = k;
                        } else {
                            self.keys.push(k);
                        }
                    }
                    if !*pressed {
                        let previous = self.keys.remove(held.unwrap());
                        if losing_focus {
                            before_blur.push(previous);
                        }
                        if matches!(previous, HeldKey::Clipboard(_)) {
                            continue;
                        }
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
            pixels_per_point: 1.25,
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
    fn repeat_clicks_report_matching_press_and_release_counts() {
        let mut state = PageInput::default();
        let mut counts = Vec::new();
        for (id, p) in [
            (1, pos2(150., 100.)),
            (1, pos2(150., 100.)),
            (1, pos2(175., 100.)),
            (2, pos2(175., 100.)),
        ] {
            for (_, event) in run(
                &mut state,
                Some(target(id)),
                vec![press(p, true), press(p, false)],
            )
            .1
            {
                if let Some(n) = event.protocol().1["clickCount"].as_u64() {
                    counts.push(n);
                }
            }
        }
        assert_eq!(counts, [1, 1, 2, 2, 1, 1, 1, 1]);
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
                clicks: 1,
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
    fn release_key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: Some(key),
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }
    #[test]
    fn page_input_held_keys_cannot_edit_host_or_second_page_until_released() {
        let mut state = PageInput::default();
        let p = pos2(150., 100.);
        run(
            &mut state,
            Some(target(1)),
            vec![press(p, true), press(p, false), key(Key::Z), key(Key::B)],
        );
        state.release(|_, _| {});
        // egui-winit sends repeat=false. A repeat of a printable physical key
        // also has an adjacent Text payload in the very same OS input batch.
        let repeats = vec![key(Key::Z), key(Key::B), Event::Text("b".into())];
        let (raw, sent, _) = run(&mut state, None, repeats.clone());
        assert!(
            raw.is_empty() && sent.is_empty(),
            "Host received quarantined shortcut/text: {raw:?}"
        );
        run(
            &mut state,
            Some(target(2)),
            vec![press(p, true), press(p, false)],
        );
        let (raw, sent, _) = run(&mut state, Some(target(2)), repeats);
        assert!(
            raw.is_empty() && sent.is_empty(),
            "New page received repeats: {sent:?}"
        );
        run(
            &mut state,
            Some(target(2)),
            vec![release_key(Key::Z), release_key(Key::B)],
        );
        let (_, sent, _) = run(
            &mut state,
            Some(target(2)),
            vec![key(Key::Z), key(Key::B), Event::Text("b".into())],
        );
        assert!(sent.iter().any(|(id, e)| *id == 2
            && matches!(e,BrowserInput::Key{key:Key::B,text:Some(s),..} if s=="b")));
    }
    #[test]
    fn page_input_routes_shortcut_before_loss_even_when_final_focus_is_false() {
        let mut state = PageInput::default();
        let p = pos2(150., 100.);
        run(
            &mut state,
            Some(target(1)),
            vec![press(p, true), press(p, false)],
        );
        let mut raw = RawInput {
            focused: false,
            events: vec![
                key(Key::Z),
                Event::WindowFocused(false),
                key(Key::A),
                Event::Text("a".into()),
            ],
            ..Default::default()
        };
        let mut sent = vec![];
        state.route(&mut raw, Some(target(1)), |id, e| sent.push((id, e)));
        assert_eq!(raw.events, vec![Event::WindowFocused(false)]);
        assert!(sent.iter().any(|(id, e)| *id == 1
            && matches!(
                e,
                BrowserInput::Key {
                    key: Key::Z,
                    down: true,
                    ..
                }
            )));
        assert!(!sent.iter().any(|(_, e)| matches!(
            e,
            BrowserInput::Key { key: Key::A, .. } | BrowserInput::Text(_)
        )));
        assert_eq!(sent.last(), Some(&(1, BrowserInput::Focus(false))));
    }
    #[test]
    fn page_input_recovers_held_key_state_after_real_window_blur() {
        for events in [
            vec![Event::WindowFocused(false), release_key(Key::B)],
            vec![release_key(Key::B), Event::WindowFocused(false)],
        ] {
            let mut state = PageInput::default();
            let p = pos2(150., 100.);
            run(
                &mut state,
                Some(target(1)),
                vec![press(p, true), press(p, false), key(Key::B), key(Key::Z)],
            );
            // Integrations may synthesize a key-up when focus leaves. B actually
            // remains held, while Z is subsequently released in another window.
            let mut blur = RawInput {
                focused: false,
                events,
                ..Default::default()
            };
            state.route(&mut blur, Some(target(1)), |_, _| {});
            let mut returned = RawInput {
                events: vec![
                    Event::WindowFocused(true),
                    key(Key::B),
                    Event::Text("b".into()),
                    key(Key::Z),
                ],
                ..Default::default()
            };
            state.route_with_keys(&mut returned, None, |_, _| {}, |k| k == Key::B);
            assert_eq!(
                returned.events,
                vec![Event::WindowFocused(true), key(Key::Z)]
            );
            let (raw, _, _) = run(&mut state, None, vec![release_key(Key::B), key(Key::B)]);
            assert_eq!(raw, vec![key(Key::B)]);
        }
    }
    #[test]
    fn page_input_keypad_aliases_remain_owned_after_focus_returns() {
        use crate::browser_input::still_down_with;
        for (logical, held_vk) in [
            (Key::Num1, 0x31),
            (Key::Num1, 0x61),
            (Key::Num0, 0x60),
            (Key::Num9, 0x69),
            (Key::Plus, 0x6b),
            (Key::Minus, 0x6d),
            (Key::Slash, 0x6f),
            (Key::Period, 0x6e),
            (Key::Comma, 0x6c),
            (Key::Comma, 0x6e),
        ] {
            let pressed = Event::Key {
                key: logical,
                physical_key: Some(logical),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            let mut state = PageInput::default();
            let p = pos2(150., 100.);
            run(
                &mut state,
                Some(target(1)),
                vec![press(p, true), press(p, false), pressed.clone()],
            );
            run(
                &mut state,
                Some(target(1)),
                vec![Event::WindowFocused(false)],
            );
            let mut raw = RawInput {
                events: vec![
                    Event::WindowFocused(true),
                    press(p, true),
                    press(p, false),
                    pressed.clone(),
                    Event::Text(logical.symbol_or_name().into()),
                ],
                ..Default::default()
            };
            let mut sent = Vec::new();
            state.route_with_keys(
                &mut raw,
                Some(target(2)),
                |_, e| sent.push(e),
                |k| still_down_with(k, |vk| vk == held_vk),
            );
            assert!(
                !sent.iter().any(|e| matches!(
                    e,
                    BrowserInput::Key { down: true, .. } | BrowserInput::Text(_)
                )),
                "{logical:?} VK {held_vk:#x}: {sent:?}"
            );
            let (_, sent, _) = run(
                &mut state,
                Some(target(2)),
                vec![release_key(logical), pressed.clone()],
            );
            assert!(sent
                .iter()
                .any(|(_, e)| matches!(e, BrowserInput::Key { down: true, .. })));
        }
    }
    #[test]
    fn final_review_folded_clipboard_repeats_stay_with_the_original_page() {
        for (event, trigger) in [
            (Event::Paste("sample".into()), Key::V),
            (Event::Paste("sample".into()), Key::Insert),
            (Event::Copy, Key::C),
            (Event::Copy, Key::Insert),
            (Event::Cut, Key::X),
            (Event::Cut, Key::Delete),
        ] {
            let mut state = PageInput::default();
            let p = pos2(150., 100.);
            let route = |state: &mut PageInput, dest, events, down| {
                let mut raw = RawInput {
                    events,
                    ..Default::default()
                };
                let mut sent = Vec::new();
                state.route_with_keys(
                    &mut raw,
                    dest,
                    |id, e| sent.push((id, e)),
                    |k| down && k == trigger,
                );
                (raw.events, sent)
            };
            let (_, first) = route(
                &mut state,
                Some(target(1)),
                vec![press(p, true), press(p, false), event.clone()],
                true,
            );
            let sent_command = |sent: &[(u64, BrowserInput)], id| {
                sent.iter().any(|(owner, e)| {
                    *owner == id
                        && matches!(
                            e,
                            BrowserInput::Text(_) | BrowserInput::Key { down: true, .. }
                        )
                })
            };
            assert!(sent_command(&first, 1));
            let (outer, _) = route(&mut state, None, vec![event.clone()], true);
            assert!(outer.is_empty(), "{event:?} leaked to host for {trigger:?}");
            let (_, switched) = route(
                &mut state,
                Some(target(2)),
                vec![press(p, true), press(p, false), event.clone()],
                true,
            );
            assert!(!sent_command(&switched, 2));
            // The real Key up still arrives although egui-winit replaced every down.
            let (_, fresh) = route(
                &mut state,
                Some(target(2)),
                vec![release_key(trigger), event.clone()],
                true,
            );
            assert!(sent_command(&fresh, 2));
            route(
                &mut state,
                None,
                vec![Event::WindowFocused(false), release_key(trigger)],
                true,
            );
            let (outer, _) = route(
                &mut state,
                None,
                vec![Event::WindowFocused(true), event.clone()],
                true,
            );
            assert_eq!(outer, vec![Event::WindowFocused(true)]);
            // A release to a different application must not swallow a new shortcut.
            route(&mut state, None, vec![Event::WindowFocused(false)], true);
            let (outer, _) = route(
                &mut state,
                None,
                vec![Event::WindowFocused(true), event.clone()],
                false,
            );
            assert_eq!(outer, vec![Event::WindowFocused(true), event]);
        }
    }
    #[test]
    fn held_clipboard_aliases_release_independently_across_source_switch() {
        let p = pos2(150., 100.);
        for (event, letter, alternate, mods) in [
            (
                Event::Paste("x".into()),
                Key::V,
                Key::Insert,
                Modifiers::SHIFT,
            ),
            (Event::Copy, Key::C, Key::Insert, Modifiers::CTRL),
            (Event::Cut, Key::X, Key::Delete, Modifiers::SHIFT),
        ] {
            for modifiers in [mods, Modifiers::NONE] {
                for (first, second) in [(letter, alternate), (alternate, letter)] {
                    let mut state = PageInput::default();
                    let mut route = |id, events, keys: &[Key]| {
                        let mut raw = RawInput {
                            events,
                            modifiers,
                            ..Default::default()
                        };
                        let mut sent = Vec::new();
                        state.route_with_keys(
                            &mut raw,
                            Some(target(id)),
                            |_, e| sent.push(e),
                            |k| keys.contains(&k),
                        );
                        sent.into_iter().any(|e| {
                            matches!(
                                e,
                                BrowserInput::Text(_) | BrowserInput::Key { down: true, .. }
                            )
                        })
                    };
                    // A letter was already down when the shortcut key joined it.
                    let mut ordinary = key(letter);
                    if let Event::Key { modifiers, .. } = &mut ordinary {
                        *modifiers = Modifiers::NONE;
                    }
                    route(
                        1,
                        vec![press(p, true), press(p, false), ordinary],
                        &[letter],
                    );
                    assert!(route(1, vec![event.clone()], &[letter, alternate]));
                    route(1, vec![release_key(first)], &[second]);
                    assert!(
                        !route(
                            2,
                            vec![press(p, true), press(p, false), event.clone()],
                            &[second]
                        ),
                        "{event:?} leaked with {second:?} still down after {first:?} went up"
                    );
                    route(2, vec![release_key(second)], &[]);
                    assert!(
                        route(2, vec![event.clone()], &[alternate]),
                        "fresh shortcut lost"
                    );
                }
            }
        }
    }

    #[test]
    fn page_input_main_and_unavailable_target_leave_app_input_untouched() {
        let events = vec![press(pos2(10., 10.), true), key(Key::Z)];
        let (raw, sent, exit) = run(&mut PageInput::default(), None, events.clone());
        assert_eq!(raw, events);
        assert!(sent.is_empty() && !exit);
    }
}
