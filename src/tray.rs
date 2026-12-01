use eframe::egui::{Context, ViewportCommand};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    Icon, TrayIcon, TrayIconBuilder,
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
            .set_text(lang.t("Quit url2spout", "退出 url2spout"));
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
            fn ShowWindowAsync(hwnd: isize, cmd: i32) -> i32;
        }
        let menu = Menu::new();
        let show = MenuItem::new(lang.t("Open url2spout", "打开 url2spout"), true, None);
        let exit = MenuItem::new(lang.t("Quit url2spout", "退出 url2spout"), true, None);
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
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            if event.id == show_id || event.id == exit_id {
                r.store(true, Ordering::Release);
                // A hidden winit window can stop producing paints. Wake the HWND
                // so the queued viewport commands can be processed.
                unsafe {
                    ShowWindowAsync(hwnd, 9);
                }
                ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                if event.id == exit_id {
                    q.store(true, Ordering::Release);
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                } else {
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                ctx.request_repaint();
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
