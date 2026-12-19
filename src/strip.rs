//! Полоска показателей поверх панели задач: модель и окно. Рисует её strip_paint.rs.
//!
//! Окно живёт в своём потоке. Пустые места между ячейками сквозные и для глаза, и для мыши. Место
//! запоминается как монитор и отступ правого края от правого края его панели задач в логических
//! пикселях, поэтому полоска встаёт туда же после перезагрузки, смены разрешения и масштаба.

use crate::{
    app::App,
    cloud::{Conn, Snapshot},
    config,
    paint::num,
    strip_paint::Painter,
    theme::{Palette, Rgb},
    view::{self, Mode, View},
    win::{self, Layer, Taskbar},
    Cmd,
};
use std::{
    cell::RefCell,
    ptr::null_mut,
    sync::{
        atomic::{AtomicIsize, Ordering},
        Arc,
    },
    thread,
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub const CLASS: &str = "EcoFlowDeskStripRs";
/// Вторая копия программы просит первую показать окно.
pub const WM_SHOW_MAIN: u32 = WM_APP + 1;
const WM_REFRESH: u32 = WM_APP + 2;
pub const MAX_ROWS: usize = 3;
const FRAME_MS: u32 = 40; // 25 кадров в секунду, пока есть что двигать
const FADE: f32 = 0.45;
const TICK: usize = 1;
const FRAME: usize = 2;

// ---------------------------------------------------------------- модель
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Fx {
    #[default]
    None,
    /// заливка на долю значения в процентах
    Fill,
    /// бегущий свет, ватты задают скорость
    Flow(f64),
    /// синусоида, число периодов
    Wave(u8),
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Cell {
    /// число меняется плавно; None — показать txt
    pub v: Option<f64>,
    pub txt: String,
    pub d: usize,
    pub unit: &'static str,
    pub dim: bool,
    pub color: Option<Rgb>,
    pub fx: Fx,
    /// направление блика: 1 — зарядка, −1 — разрядка
    pub dir: i8,
    pub grid: Option<bool>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Col {
    pub id: &'static str,
    pub label: &'static str,
    pub color: Option<Rgb>,
    pub rows: Vec<Cell>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Station {
    pub sn: String,
    pub name: String,
    pub online: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct StripModel {
    pub stations: Vec<Station>,
    pub named: bool,
    pub labels: bool,
    pub anim: bool,
    pub cols: Vec<Col>,
}

fn column(id: &str, p: &Palette) -> Option<(&'static str, &'static str, Rgb)> {
    Some(match id {
        "soc" => ("soc", "Заряд", p.done),
        "in" => ("in", "Вход", p.done),
        "out" => ("out", "Выход", p.accent),
        "vin" => ("vin", "Сеть", p.recv),
        "hz" => ("hz", "Частота", p.recv),
        "sun" => ("sun", "Солнце", p.warn),
        "eta" => ("eta", "Время", p.accent),
        "temp" => ("temp", "Темп.", p.p75),
        "vout" => ("vout", "AC вых.", p.accent),
        "amp" => ("amp", "Ток", p.recv),
        _ => return None,
    })
}

fn word(t: impl Into<String>, dim: bool) -> Cell {
    Cell { txt: t.into(), dim, ..Default::default() }
}

fn cell(id: &str, v: Option<&View>, p: &Palette) -> Cell {
    let none = word("—", true);
    let Some(v) = v else { return none };
    let number = |x: Option<f64>, unit, d| x.map_or(none.clone(), |x| Cell { v: Some(x), unit, d, ..Default::default() });
    let power = |w: f64| Cell { fx: if w > 2. { Fx::Flow(w) } else { Fx::None }, ..number(Some(w), "Вт", 0) };
    match id {
        "soc" => Cell {
            fx: Fx::Fill,
            color: Some(soc_color(v.soc, p)),
            dir: match v.mode {
                Mode::Charging => 1,
                Mode::Discharging => -1,
                _ => 0,
            },
            ..number(v.soc, "%", 0)
        },
        "in" => power(v.w_in),
        "out" => power(v.w_out),
        "sun" => power(v.solar.w.unwrap_or(0.)),
        "vin" => match v.grid_v() {
            Some(u) => Cell { fx: Fx::Wave(2), grid: Some(true), ..number(Some(u), "В", 0) },
            None => Cell { grid: Some(false), ..word("нет", true) },
        },
        "hz" => match v.grid_hz() {
            Some((hz, own)) => Cell { fx: Fx::Wave(4), ..number(Some(hz), if own { "Гц" } else { "Гц вых." }, 0) },
            None => none,
        },
        "eta" => match (v.mode, v.minutes) {
            (Mode::Full, _) => word("полная", false),
            (_, Some(m)) if m >= 60. => word(format!("{}ч {:02}м", (m / 60.) as i64, (m % 60.) as i64), false),
            (_, Some(m)) => word(format!("{m:.0} мин"), false),
            _ => none,
        },
        "temp" => number(v.battery.temp, "°C", 0),
        "vout" => match v.ac_out.v.filter(|x| *x > 20.) {
            Some(u) => Cell { fx: Fx::Wave(2), ..number(Some(u), "В", 0) },
            None => word("выкл.", true),
        },
        "amp" => number(v.battery.a, "А", 1),
        _ => none,
    }
}

pub fn soc_color(soc: Option<f64>, p: &Palette) -> Rgb {
    match soc {
        Some(s) if s < 15. => p.late,
        Some(s) if s < 35. => p.warn,
        _ => p.done,
    }
}

/// Без хвоста серийного номера, который EcoFlow добавляет к названию: «DELTA 2-1723» -> «DELTA 2».
fn short_name(name: &str) -> String {
    let cut = name.rsplit_once('-').filter(|(a, b)| !a.is_empty() && b.chars().count() == 4 && b.chars().all(char::is_alphanumeric));
    let s = cut.map_or(name, |c| c.0);
    if s.chars().count() <= 22 { s.into() } else { s.chars().take(21).collect::<String>() + "…" }
}

pub fn model(snaps: &[Snapshot], main: Option<&str>, cfg: &config::Strip, pal: &Palette) -> StripModel {
    let named = snaps.len() > 1 || snaps.first().map(|s| s.sn.as_str()) != main; // только основная — имя не нужно
    let names: Vec<String> = snaps.iter().map(|s| short_name(&s.name)).collect();
    let mut stations = vec![];
    let mut views = vec![];
    for (s, n) in snaps.iter().zip(&names) {
        // две одинаковые модели различаем по номеру
        let twin = names.iter().filter(|x| *x == n).count() > 1;
        let tail: String = s.sn.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
        stations.push(Station { sn: s.sn.clone(), name: if twin { format!("{n} {tail}") } else { n.clone() }, online: s.status == Conn::Online });
        // не в сети — прочерки вместо старых значений
        views.push(if named && s.status == Conn::Offline { None } else { view::build(&s.data, &s.sn, &s.name) });
    }
    if stations.is_empty() {
        stations.push(Station { sn: String::new(), name: String::new(), online: false });
        views.push(None);
    }
    let mut cols: Vec<Col> = cfg
        .items
        .iter()
        .filter_map(|id| column(id, pal))
        .map(|(id, label, color)| Col { id, label, color: Some(color), rows: views.iter().map(|v| cell(id, v.as_ref(), pal)).collect() })
        .collect();
    let text = if cols.is_empty() {
        Some("Выберите показатели в настройках")
    } else if !named && views[0].is_none() {
        Some(if snaps.is_empty() { "EcoFlow: не настроено" } else { "EcoFlow: подключение…" })
    } else {
        None
    };
    if let Some(t) = text {
        cols = vec![Col { id: "", label: "", color: None, rows: stations.iter().map(|_| word(t, true)).collect() }];
    }
    StripModel { stations, named, labels: cfg.labels, anim: cfg.anim, cols }
}

impl Cell {
    pub fn text(&self, value: Option<f64>) -> String {
        match value.or(self.v) {
            Some(v) => num(v, self.d),
            None => self.txt.clone(),
        }
    }
}

// ---------------------------------------------------------------- окно
static HWND_STRIP: AtomicIsize = AtomicIsize::new(0);

/// Обновить сразу, не дожидаясь очередной секунды. Можно звать из любого потока.
pub fn refresh() {
    let h = HWND_STRIP.load(Ordering::Relaxed);
    if h != 0 {
        unsafe { PostMessageW(h as HWND, WM_REFRESH, 0, 0) };
    }
}

struct Strip {
    app: Arc<App>,
    hwnd: HWND,
    paint: Painter,
    layer: Layer,
    size: (i32, i32),
    pos: Option<(i32, i32)>,
    bar: Option<Taskbar>,
    animating: bool,
    shown: bool,
    shown_at: Instant,
    hover: bool,
    press: Option<POINT>,
    /// смещение курсора от левого края полоски во время перетаскивания
    drag: Option<i32>,
}

thread_local!(static STRIP: RefCell<Option<Strip>> = const { RefCell::new(None) });

pub fn start(app: Arc<App>) {
    thread::spawn(move || {
        let hwnd = win::create_layered(CLASS, "EcoFlow Taskbar Strip", IDC_ARROW, proc);
        STRIP.with(|s| {
            *s.borrow_mut() = Some(Strip {
                app,
                hwnd,
                paint: Painter::new(),
                layer: Layer::new(),
                size: (0, 0),
                pos: None,
                bar: None,
                animating: false,
                shown: false,
                shown_at: Instant::now(),
                hover: false,
                press: None,
                drag: None,
            })
        });
        HWND_STRIP.store(hwnd as isize, Ordering::Relaxed);
        unsafe { SetTimer(hwnd, TICK, 1000, None) };
        refresh();
        win::message_loop();
    });
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as LRESULT;
    }
    // вложенные сообщения во время собственных вызовов Windows застают состояние занятым — им хватит обработки по умолчанию
    let done = STRIP.with(|s| match s.try_borrow_mut() {
        Ok(mut s) => s.as_mut().is_some_and(|s| s.on(msg, wp, lp)),
        Err(_) => false,
    });
    if done { 0 } else { DefWindowProcW(h, msg, wp, lp) }
}

impl Strip {
    fn on(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
        match msg {
            WM_TIMER if wp == FRAME => self.frame(),
            WM_TIMER | WM_REFRESH => self.tick(),
            WM_SHOW_MAIN => self.app.send(Cmd::Show { settings: false }),
            WM_LBUTTONDOWN => {
                self.press = Some(win::cursor());
                unsafe { SetCapture(self.hwnd) };
            }
            WM_MOUSEMOVE => self.mouse_move(),
            WM_MOUSELEAVE => {
                self.hover = false;
                self.tick();
            }
            WM_LBUTTONUP => {
                unsafe { ReleaseCapture() };
                let press = self.press.take();
                if self.drag.take().is_some() {
                    self.remember();
                } else if press.is_some() {
                    self.app.open_row(self.row_at(lp));
                }
            }
            WM_RBUTTONUP => self.app.open_row(self.row_at(lp)),
            _ => return false,
        }
        true
    }

    fn tick(&mut self) {
        // при загрузке Windows ждём панель задач
        let want = self.app.cfg().strip.enabled && !win::taskbars().is_empty() && !win::fullscreen_over(self.hwnd);
        if !want {
            if self.shown {
                unsafe { ShowWindow(self.hwnd, SW_HIDE) };
                self.shown = false;
                self.animate(false);
            }
            return;
        }
        let m = self.app.strip_model();
        let height = self.height();
        self.paint.update(m, self.app.palette(), win::scale_of(self.hwnd), height, self.hover);
        if !self.shown {
            self.shown_at = Instant::now();
        }
        self.show(false);
        self.animate(self.paint.animated());
        // панель задач тоже «поверх всех» — возвращаемся наверх
        unsafe { SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }

    fn frame(&mut self) {
        if self.shown && self.animating {
            self.show(true);
        }
    }

    /// Высота ячеек в логических пикселях — чтобы помещались в панель задач.
    fn height(&mut self) -> f32 {
        if self.bar.is_none() {
            self.bar = self.bar_for(self.app.cfg().strip.monitor.as_deref());
        }
        let room = self.bar.as_ref().map_or(42., |b| f64::from(b.rect.bottom - b.rect.top) / b.scale - 6.);
        room.clamp(28., 42.) as f32
    }

    fn animate(&mut self, on: bool) {
        if on != self.animating {
            self.animating = on;
            unsafe {
                if on {
                    SetTimer(self.hwnd, FRAME, FRAME_MS, None);
                } else {
                    KillTimer(self.hwnd, FRAME);
                }
            }
        }
    }

    fn show(&mut self, keep_pos: bool) {
        let img = self.paint.frame();
        let (w, h) = (img.width() as i32, img.height() as i32);
        let fade = if self.paint.anim() { (self.shown_at.elapsed().as_secs_f32() / FADE).min(1.) } else { 1. };
        let last = self.size.0;
        self.size = (w, h);
        self.pos = match self.pos {
            Some((x, y)) if self.drag.is_some() => Some((x + last - w, y)),
            Some(p) if keep_pos => Some(p),
            p => self.place(w, h).or(p).or(Some((100, 100))),
        };
        self.layer.push(self.hwnd, &img, self.pos.unwrap(), 1. - (1. - fade) * (1. - fade));
        if !self.shown {
            unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
            self.shown = true;
        }
    }

    /// Панель задач сохранённого монитора; если его больше нет — главная.
    fn bar_for(&self, monitor: Option<&str>) -> Option<Taskbar> {
        let mut bars = win::taskbars();
        let i = bars.iter().position(|b| Some(b.device.as_str()) == monitor).or(bars.iter().position(|b| b.primary)).unwrap_or(0);
        (i < bars.len()).then(|| bars.swap_remove(i))
    }

    fn place(&mut self, w: i32, h: i32) -> Option<(i32, i32)> {
        let c = self.app.cfg().strip;
        let b = self.bar_for(c.monitor.as_deref())?;
        let x = match c.offset {
            Some(off) => b.rect.right - (off * b.scale).round() as i32 - w,
            None => b.notify_left().unwrap_or(b.rect.right - if b.primary { 300 } else { 0 }) - w - 8,
        };
        let p = center(&b, x, w, h);
        self.bar = Some(b);
        Some(p)
    }

    /// Строка ячейки под курсором = номер станции.
    fn row_at(&self, lp: LPARAM) -> usize {
        let y = i32::from((lp >> 16) as i16).max(0) as usize;
        (y * self.paint.rows() / self.size.1.max(1) as usize).min(self.paint.rows() - 1)
    }

    fn mouse_move(&mut self) {
        if !self.hover {
            self.hover = true;
            win::track_leave(self.hwnd);
            self.tick();
        }
        let (Some(from), Some(pos)) = (self.press, self.pos) else { return };
        let p = win::cursor();
        if self.drag.is_none() && (p.x - from.x).abs() + (p.y - from.y).abs() > 4 && !self.app.cfg().strip.locked {
            self.drag = Some(from.x - pos.0);
        }
        let Some(dx) = self.drag else { return };
        // полоска едет за курсором и перескакивает на панель задач того монитора, где курсор
        if let Some(b) = win::taskbar_at(p) {
            self.bar = Some(b);
        }
        if let Some(b) = &self.bar {
            let at = center(b, p.x - dx, self.size.0, self.size.1);
            self.pos = Some(at);
            unsafe { SetWindowPos(self.hwnd, null_mut(), at.0, at.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
        }
    }

    fn remember(&mut self) {
        if let (Some(b), Some(p)) = (&self.bar, self.pos) {
            let off = (f64::from(b.rect.right - p.0 - self.size.0) / b.scale * 10.).round() / 10.;
            let dev = b.device.clone();
            self.app.edit(|c| (c.strip.offset, c.strip.monitor) = (Some(off), Some(dev)));
        }
    }
}

/// По вертикали — всегда по центру панели, по горизонтали — не дальше её краёв.
fn center(b: &Taskbar, x: i32, w: i32, h: i32) -> (i32, i32) {
    let r = &b.rect;
    if r.bottom - r.top > r.right - r.left {
        return (r.left + ((r.right - r.left - w) / 2).max(0), r.bottom - h - 120); // вертикальная панель
    }
    (x.min(r.right - w).max(r.left), r.top + ((r.bottom - r.top - h) / 2).max(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::Demo;

    #[test]
    fn names() {
        assert_eq!([short_name("DELTA 2-1723"), short_name("Дача-летняя"), short_name("")], ["DELTA 2", "Дача-летняя", ""]);
        assert_eq!(short_name("Очень длинное название станции").chars().count(), 22);
    }

    #[test]
    fn model_rows() {
        let (d, pal, mut cfg) = (Demo::new().snapshots(), Palette::of("dark"), config::Strip::default());
        cfg.items = ["soc", "vin", "eta", "нет такого"].map(String::from).into();
        let m = model(&d, Some(&d[0].sn), &cfg, &pal);
        assert!(m.named);
        assert_eq!(m.cols.iter().map(|c| c.id).collect::<Vec<_>>(), ["soc", "vin", "eta"]);
        assert_eq!((m.cols[1].rows[0].grid, m.cols[1].rows[1].grid), (Some(true), Some(false)));
        assert!(!model(&d[..1], Some(&d[0].sn), &cfg, &pal).named);
        assert_eq!(model(&[], None, &cfg, &pal).cols[0].rows[0].txt, "EcoFlow: не настроено");
    }
}
