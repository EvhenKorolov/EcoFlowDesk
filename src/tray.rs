//! Значок в области уведомлений: кольцо заряда с числом процентов и меню.

use crate::{
    app::App,
    paint::*,
    strip::{self, soc_color},
    strip_paint::icon,
    theme::{Palette, Rgb},
    Cmd,
};
use std::sync::Arc;
use tray_icon::{
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

const SIZE: i32 = 32;

pub struct Tray {
    icon: TrayIcon,
    strip: CheckMenuItem,
    lock: CheckMenuItem,
    top: CheckMenuItem,
    /// что нарисовано сейчас: заряд, на связи, цвет
    drawn: Option<(Option<i32>, bool, Rgb)>,
    text: String,
}

impl Tray {
    pub fn new(app: &Arc<App>) -> Option<Self> {
        let strip = CheckMenuItem::with_id("strip", "Показатели на панели задач", true, false, None);
        let lock = CheckMenuItem::with_id("lock", "Закрепить полоску на месте", true, false, None);
        let top = CheckMenuItem::with_id("top", "Поверх всех окон", true, false, None);
        let menu = Menu::new();
        let line = PredefinedMenuItem::separator();
        menu.append_items(&[
            &MenuItem::with_id("open", "Открыть EcoFlow Desk", true, None),
            &strip,
            &lock,
            &top,
            &MenuItem::with_id("settings", "Настройки…", true, None),
            &line,
            &MenuItem::with_id("quit", "Выход", true, None),
        ])
        .ok()?;

        let a = app.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
            match e.id.0.as_str() {
                "open" => a.send(Cmd::Show { settings: false }),
                "settings" => a.send(Cmd::Show { settings: true }),
                "quit" => a.send(Cmd::Quit),
                "strip" => a.edit(|c| c.strip.enabled ^= true),
                "lock" => a.edit(|c| c.strip.locked ^= true),
                "top" => {
                    a.edit(|c| c.on_top ^= true);
                    a.send(Cmd::OnTop);
                }
                _ => {}
            }
            strip::refresh();
            a.send(Cmd::Tray);
        })));
        let a = app.clone();
        TrayIconEvent::set_event_handler(Some(move |e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                a.send(Cmd::Show { settings: false });
            }
        }));
        let icon = TrayIconBuilder::new().with_menu(Box::new(menu)).with_menu_on_left_click(false).build();
        let icon = icon.map_err(|e| log::error!("значок в трее: {e}")).ok()?;
        let mut t = Self { icon, strip, lock, top, drawn: None, text: String::new() };
        t.update(app);
        Some(t)
    }

    pub fn update(&mut self, app: &App) {
        let (soc, online, text) = app.tray();
        let pal = app.palette();
        let key = (soc.map(|s| s.round() as i32), online, soc_color(soc, &pal));
        if self.drawn != Some(key) {
            let img = image(key.0, online, key.2, &pal);
            let rgba = img.pixels().iter().flat_map(|p| {
                let c = p.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            });
            if let Ok(i) = Icon::from_rgba(rgba.collect(), SIZE as u32, SIZE as u32) {
                let _ = self.icon.set_icon(Some(i));
                self.drawn = Some(key);
            }
        }
        if self.text != text {
            let _ = self.icon.set_tooltip(Some(text.chars().take(127).collect::<String>()));
            self.text = text;
        }
        let c = app.cfg();
        for (item, on) in [(&self.strip, c.strip.enabled), (&self.lock, c.strip.locked), (&self.top, c.on_top)] {
            if item.is_checked() != on {
                item.set_checked(on);
            }
        }
    }
}

fn image(soc: Option<i32>, online: bool, color: Rgb, pal: &Palette) -> tiny_skia::Pixmap {
    let (mut p, c) = (pixmap(SIZE, SIZE), SIZE as f32 / 2.);
    circle(&mut p, c, c, 15.5, &solid(Rgb(13, 18, 32), 0.94));
    ring(&mut p, c, c, 13.4, 3.4, &solid(Rgb::WHITE, 0.16));
    let Some(soc) = soc else {
        icon(&mut p, "vin", 7., 7., 18., pal.accent.mix(Rgb::WHITE, 0.2));
        return p;
    };
    let color = if online { color } else { Rgb(138, 144, 160) };
    arc(&mut p, c, c, 13.4, soc as f32 / 100., 3.4, &solid(color, 1.));
    Font::bold().draw(&mut p, &soc.to_string(), if soc < 100 { 15.5 } else { 11.5 }, c, c, 0.5, Rgb::WHITE, 1.);
    p
}
