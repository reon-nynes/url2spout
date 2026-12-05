use eframe::egui::{self, Pos2, Vec2};
use serde_json::{json, Value};
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum BrowserInput {
    Focus(bool),
    Move {
        pos: Pos2,
        buttons: u8,
        mods: u8,
    },
    Button {
        pos: Pos2,
        button: u8,
        clicks: u8,
        down: bool,
        buttons: u8,
        mods: u8,
    },
    Wheel {
        pos: Pos2,
        delta: Vec2,
        mods: u8,
    },
    Key {
        key: egui::Key,
        physical: egui::Key,
        down: bool,
        repeat: bool,
        mods: u8,
        text: Option<String>,
    },
    Modifier {
        bit: u8,
        down: bool,
        mods: u8,
    },
    Text(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub(crate) enum InputKind {
    Focus,
    Mouse,
    Key,
    Text,
    Blur,
}

fn button_name(button: u8) -> &'static str {
    match button {
        1 => "left",
        2 => "right",
        4 => "middle",
        8 => "back",
        16 => "forward",
        _ => "none",
    }
}

// DOM key, DOM physical code and Windows virtual-key code. Printable key values
// come from the OS text event when available, so non-US layouts keep their text.
fn names(key: egui::Key, shift: bool) -> (String, String, u32) {
    use egui::Key::*;
    let name = key.name();
    if name.len() == 1 {
        let v = name.as_bytes()[0];
        return if v.is_ascii_digit() {
            (name.into(), format!("Digit{name}"), v.into())
        } else {
            (
                if shift {
                    name.into()
                } else {
                    name.to_lowercase()
                },
                format!("Key{name}"),
                v.into(),
            )
        };
    }
    let (value, code, vk) = match key {
        ArrowDown => ("ArrowDown", "ArrowDown", 40),
        ArrowLeft => ("ArrowLeft", "ArrowLeft", 37),
        ArrowRight => ("ArrowRight", "ArrowRight", 39),
        ArrowUp => ("ArrowUp", "ArrowUp", 38),
        Backspace => (name, name, 8),
        Tab => (name, name, 9),
        Enter => (name, name, 13),
        Escape => (name, name, 27),
        Space => (" ", "Space", 32),
        PageUp => (name, name, 33),
        PageDown => (name, name, 34),
        End => (name, name, 35),
        Home => (name, name, 36),
        Insert => (name, name, 45),
        Delete => (name, name, 46),
        Colon => (":", "Semicolon", 186),
        Semicolon => (";", "Semicolon", 186),
        Comma => (",", "Comma", 188),
        Backslash => ("\\", "Backslash", 220),
        Pipe => ("|", "Backslash", 220),
        Slash => ("/", "Slash", 191),
        Questionmark => ("?", "Slash", 191),
        OpenBracket => ("[", "BracketLeft", 219),
        OpenCurlyBracket => ("{", "BracketLeft", 219),
        CloseBracket => ("]", "BracketRight", 221),
        CloseCurlyBracket => ("}", "BracketRight", 221),
        Exclamationmark => ("!", "Digit1", 49),
        Backtick => ("`", "Backquote", 192),
        Minus => ("-", "Minus", 189),
        Period => (".", "Period", 190),
        Plus => ("+", "Equal", 187),
        Equals => ("=", "Equal", 187),
        Quote => ("'", "Quote", 222),
        _ => (
            name,
            name,
            name.strip_prefix('F')
                .and_then(|n| n.parse::<u32>().ok())
                .filter(|n| *n <= 24)
                .map_or(0, |n| 111 + n),
        ),
    };
    (value.into(), code.into(), vk)
}
/// Windows may deliver key-up to another application after focus loss.
/// Reconcile only keys that were held by this page, once focus returns.
pub(crate) fn still_down(key: egui::Key) -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(vkey: i32) -> i16;
    }
    still_down_with(key, |vk| unsafe { GetAsyncKeyState(vk as i32) < 0 })
}
pub(crate) fn still_down_with(key: egui::Key, mut down: impl FnMut(u32) -> bool) -> bool {
    let (_, _, vk) = names(key, false);
    if vk != 0 && down(vk) {
        return true;
    }
    // egui-winit folds the number row and keypad into the same egui keys.
    // Check only the aliases of this held key. Keypad Enter shares VK_RETURN.
    match key {
        egui::Key::Num0
        | egui::Key::Num1
        | egui::Key::Num2
        | egui::Key::Num3
        | egui::Key::Num4
        | egui::Key::Num5
        | egui::Key::Num6
        | egui::Key::Num7
        | egui::Key::Num8
        | egui::Key::Num9 => down(0x60 + vk - u32::from(b'0')),
        egui::Key::Plus => down(0x6b),                // VK_ADD
        egui::Key::Minus => down(0x6d),               // VK_SUBTRACT
        egui::Key::Slash => down(0x6f),               // VK_DIVIDE
        egui::Key::Period => down(0x6e),              // VK_DECIMAL
        egui::Key::Comma => down(0x6c) || down(0x6e), // separator or decimal comma
        _ => false,
    }
}
impl BrowserInput {
    pub(crate) fn protocol(self) -> (InputKind, Value) {
        match self {
            Self::Focus(enabled) => (
                if enabled {
                    InputKind::Focus
                } else {
                    InputKind::Blur
                },
                json!({ "enabled":enabled }),
            ),
            Self::Text(text) => (InputKind::Text, json!({"text":text})),
            Self::Move { pos, buttons, mods } => (
                InputKind::Mouse,
                json!({"type":"mouseMoved","x":pos.x,"y":pos.y,"buttons":buttons,"button":button_name(buttons.isolate_lowest_one()),"modifiers":mods}),
            ),
            Self::Button {
                pos,
                button,
                clicks,
                down,
                buttons,
                mods,
            } => (
                InputKind::Mouse,
                json!({"type":if down{"mousePressed"}else{"mouseReleased"},"x":pos.x,"y":pos.y,"button":button_name(button),"buttons":buttons,"clickCount":clicks,"modifiers":mods}),
            ),
            Self::Wheel { pos, delta, mods } => (
                InputKind::Mouse,
                json!({"type":"mouseWheel","x":pos.x,"y":pos.y,"deltaX":delta.x,"deltaY":delta.y,"modifiers":mods}),
            ),
            Self::Modifier { bit, down, mods } => {
                let (key, code, vk) = match bit {
                    1 => ("Alt", "AltLeft", 18),
                    2 => ("Control", "ControlLeft", 17),
                    4 => ("Meta", "MetaLeft", 91),
                    _ => ("Shift", "ShiftLeft", 16),
                };
                (
                    InputKind::Key,
                    json!({"type":if down{"rawKeyDown"}else{"keyUp"},"key":key,"code":code,"windowsVirtualKeyCode":vk,"modifiers":mods,"location":1}),
                )
            }
            Self::Key {
                key,
                physical,
                down,
                repeat,
                mods,
                text,
            } => {
                let (mut name, _, vk) = names(key, mods & 8 != 0);
                let (_, code, _) = names(physical, false);
                if let Some(value) = &text {
                    name.clone_from(value);
                }
                let text = text.or_else(|| (down && key == egui::Key::Enter).then(|| "\r".into()));
                let mut params = json!({"type":if !down {"keyUp"}else if text.is_some(){"keyDown"}else{"rawKeyDown"},"key":name,"code":code,"windowsVirtualKeyCode":vk,"modifiers":mods,"autoRepeat":repeat});
                if let Some(text) = text {
                    params["text"] = text.into();
                }
                if down && mods & 7 == 2 {
                    let command = match (key, mods & 8 != 0) {
                        (egui::Key::Z, false) => Some("undo"),
                        (egui::Key::Y, false) | (egui::Key::Z, true) => Some("redo"),
                        (egui::Key::A, false) => Some("selectAll"),
                        (egui::Key::C, false) => Some("copy"),
                        (egui::Key::X, false) => Some("cut"),
                        _ => None,
                    };
                    if let Some(command) = command {
                        params["commands"] = json!([command]);
                    }
                }
                (InputKind::Key, params)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn focus_regain_checks_only_the_released_keys_virtual_codes() {
        for (key, allowed) in [
            (egui::Key::Num1, &[0x31, 0x61][..]),
            (egui::Key::Minus, &[0xbd, 0x6d]),
            (egui::Key::Comma, &[0xbc, 0x6c, 0x6e]),
            (egui::Key::Z, &[0x5a]),
        ] {
            let mut seen = Vec::new();
            assert!(!still_down_with(key, |vk| {
                seen.push(vk);
                false
            }));
            assert_eq!(seen, allowed);
        }
    }
}
