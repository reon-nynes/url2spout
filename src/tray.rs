use eframe::egui::{Context, ViewportCommand};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};
pub struct Tray {
    _icon: TrayIcon,
    show: MenuItem,
    exit: MenuItem,
    pub quit: Arc<AtomicBool>,
    pub restored: Arc<AtomicBool>,
}
impl Tray {
    pub fn set_language(&self, lang: crate::language::Language) {
        self.show
            .set_text(lang.t("Open url2spout", "打开 url2spout"));
        self.exit
            .set_text(lang.t("Quit url2spout", "彻底退出 url2spout"));
    }
    pub fn new(
        ctx: &Context,
        hwnd: isize,
        lang: crate::language::Language,
    ) -> Result<Self, String> {
        if hwnd == 0 {
            return Err("The native window is unavailable for tray restore.".into());
        }
        #[link(name = "user32")]
        extern "system" {
            fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
            fn IsIconic(hwnd: isize) -> i32;
            fn SetForegroundWindow(hwnd: isize) -> i32;
        }
        let menu = Menu::new();
        let show = MenuItem::new(lang.t("Open url2spout", "打开 url2spout"), true, None);
        let exit = MenuItem::new(lang.t("Quit url2spout", "彻底退出 url2spout"), true, None);
        menu.append_items(&[&show, &exit])
            .map_err(|e| e.to_string())?;
        let mut pixels = vec![0; 32 * 32 * 4];
        for y in 3..29 {
            for x in 3..29 {
                let p = (y * 32 + x) * 4;
                let accent = (7..25).contains(&x) && (9..13).contains(&y)
                    || (13..18).contains(&x) && (13..23).contains(&y);
                pixels[p..p + 4].copy_from_slice(if accent {
                    &[94, 225, 194, 255]
                } else {
                    &[29, 40, 48, 255]
                });
            }
        }
        let icon = Icon::from_rgba(pixels, 32, 32).map_err(|e| e.to_string())?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("url2spout")
            .with_icon(icon)
            .build()
            .map_err(|e| e.to_string())?;
        let quit = Arc::new(AtomicBool::new(false));
        let restored = Arc::new(AtomicBool::new(false));
        let q = quit.clone();
        let r = restored.clone();
        let ctx = ctx.clone();
        let show_id = show.id().clone();
        let exit_id = exit.id().clone();
        let activate = move |exit: bool| {
            if exit {
                q.store(true, Ordering::Release);
            } else {
                r.store(true, Ordering::Release);
            }
            // Hidden windows can stop painting. Wake the HWND so egui gets a
            // frame for the requested action. Keep its maximized state intact.
            unsafe {
                let show = if IsIconic(hwnd) != 0 { 9 } else { 5 };
                ShowWindow(hwnd, show);
                if !exit {
                    SetForegroundWindow(hwnd);
                }
            }
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(if exit {
                ViewportCommand::Close
            } else {
                ViewportCommand::Focus
            });
            ctx.request_repaint();
        };
        let open = activate.clone();
        let tray_id = tray.id().clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if matches!(event, TrayIconEvent::Click {
                id, button: MouseButton::Left, button_state: MouseButtonState::Up, ..
            } if id == tray_id)
            {
                open(false);
            }
        }));
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            if event.id == show_id || event.id == exit_id {
                activate(event.id == exit_id);
            }
        }));
        Ok(Self {
            _icon: tray,
            show,
            exit,
            quit,
            restored,
        })
    }
}
