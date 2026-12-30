//! Полоска показателей поверх панели задач: модель и окно. Рисует её strip_paint.rs.
//!
//! Окно живёт в своём потоке. Пустые места между ячейками сквозные и для глаза, и для мыши. Место
//! запоминается как монитор и отступ правого края от правого края его панели задач в логических
//! пикселях, поэтому полоска встаёт туда же после перезагрузки, смены разрешения и масштаба.

use crate::{
    app::App,
    cloud::{Conn, Snapshot},
    config::{self, Look},
    history::{Point, STEP},
    paint::num,
    panel::{self, Mouse},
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
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub const CLASS: &str = "EcoFlowDeskStripRs";
/// Вторая копия программы просит первую показать окно.
pub const WM_SHOW_MAIN: u32 = WM_APP + 1;
const WM_REFRESH: u32 = WM_APP + 2;
/// Установщик просит выйти (installer.iss), чтобы заменить или удалить exe.
const WM_EXIT: u32 = WM_APP + 3;
pub const MAX_ROWS: usize = 3;
/// Сколько последних точек истории видно на графике плитки: 30 минут.
pub const CHART_POINTS: usize = 60;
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
    /// график для вида Tiles
    pub chart: Chart,
}

/// Отрезки графика: x и y в долях плитки, y растёт вверх. Между отрезками данных не было.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Chart {
    pub parts: Vec<Vec<(f32, f32)>>,
    /// где ноль: от него закрашивается площадь
    pub zero: f32,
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
    pub look: Look,
    /// панель задач Windows светлая
    pub light: bool,
    pub cols: Vec<Col>,
}

pub fn column(id: &str, p: &Palette) -> Option<(&'static str, &'static str, Rgb)> {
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

pub fn cell(id: &str, v: Option<&View>, p: &Palette) -> Cell {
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
pub fn short_name(name: &str) -> String {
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
    StripModel { stations, named, labels: cfg.labels, anim: cfg.anim, look: cfg.look, light: false, cols }
}

/// Дописывает к ячейкам графики за последние полчаса; points отдаёт последние точки станции.
pub fn add_charts(m: &mut StripModel, now: f64, points: impl Fn(&str) -> Vec<Point>) {
    let pts: Vec<Vec<Point>> = m.stations.iter().map(|s| points(&s.sn)).collect();
    for col in &mut m.cols {
        let raw: Vec<_> = col.rows.iter().zip(&pts).map(|(c, p)| series(col.id, c, p, now)).collect();
        // станции рисуются на одном графике, поэтому и шкала у них общая
        let top = raw.iter().flatten().map(|p| p.1.abs()).fold(0., f64::max);
        for (c, r) in col.rows.iter_mut().zip(raw) {
            c.chart = chart(col.id, r, top, now);
        }
    }
}

/// График одного показателя одной станции.
pub fn history_chart(id: &str, v: &View, pts: &[Point], now: f64, p: &Palette) -> Chart {
    let raw = series(id, &cell(id, Some(v), p), pts, now);
    let top = raw.iter().map(|p| p.1.abs()).fold(0., f64::max);
    chart(id, raw, top, now)
}

const SPAN: f64 = CHART_POINTS as f64 * STEP;
/// Перерыв дольше — значит, программа не работала или станция молчала.
const GAP: f64 = 4. * STEP;

/// Значения показателя за последние полчаса: (время, число).
fn series(id: &str, c: &Cell, pts: &[Point], now: f64) -> Vec<(f64, f64)> {
    let get = |p: &Point| match id {
        "soc" => p.soc,
        "in" => p.w_in,
        "out" => p.w_out,
        "vin" => p.vin,
        "hz" => p.hz,
        "sun" => p.sun,
        "eta" => p.eta,
        "temp" => p.tb,
        "vout" => p.vout,
        "amp" => p.amp,
        _ => None,
    };
    let mut raw: Vec<(f64, f64)> = pts.iter().filter_map(|p| Some((p.t as f64, get(p)?))).filter(|p| p.0 > now - SPAN && p.0 <= now).collect();
    // до следующей точки истории линию ведёт текущее значение
    let last = raw.last().filter(|p| now - p.0 < GAP).map(|p| p.1);
    if let Some(v) = c.v.or((c.grid == Some(false)).then_some(0.)).or(last) {
        raw.push((now, v));
    }
    raw
}

/// top — наибольшее значение среди всех станций.
fn chart(id: &str, raw: Vec<(f64, f64)>, top: f64, now: f64) -> Chart {
    let (lo, hi) = match id {
        "soc" => (0., 100.),
        "vin" | "vout" => (190., 260.),
        "hz" => (45., 55.),
        "temp" => (0., 60.),
        "amp" => (-top.max(2.) * 1.1, top.max(2.) * 1.1),
        "eta" => (0., top.max(60.) * 1.1),
        _ => (0., top.max(50.) * 1.1), // пара ватт не должна выглядеть горой
    };
    let y = |v: f64| ((v - lo) / (hi - lo)).clamp(0., 1.) as f32;
    let mut parts: Vec<Vec<(f32, f32)>> = vec![];
    let mut before = f64::NEG_INFINITY;
    for (t, v) in raw {
        if t - before > GAP {
            parts.push(vec![]);
        }
        before = t;
        parts.last_mut().unwrap().push((((t - now) / SPAN + 1.) as f32, y(v)));
    }
    parts.retain(|p| p.len() > 1);
    Chart { parts, zero: y(0.) }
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
    probe: Layer,
    size: (i32, i32),
    pos: Option<(i32, i32)>,
    bar: Option<Taskbar>,
    animating: bool,
    shown: bool,
    shown_at: Instant,
    hover: bool,
    press: Option<POINT>,
    /// ячейка под курсором: показатель и станция
    over: Option<(&'static str, String)>,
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
                probe: Layer::new(),
                size: (0, 0),
                pos: None,
                bar: None,
                animating: false,
                shown: false,
                shown_at: Instant::now(),
                hover: false,
                press: None,
                over: None,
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
            WM_EXIT => self.app.send(Cmd::Quit),
            WM_LBUTTONDOWN => {
                self.press = Some(win::cursor());
                unsafe { SetCapture(self.hwnd) };
            }
            WM_MOUSEMOVE => self.mouse_move(lp),
            WM_MOUSELEAVE => {
                self.hover = false;
                self.over = None;
                panel::mouse(Mouse::Left);
                self.tick();
            }
            WM_LBUTTONUP => {
                unsafe { ReleaseCapture() };
                let press = self.press.take();
                if self.drag.take().is_some() {
                    self.remember();
                } else if press.is_some() {
                    self.click(lp);
                }
            }
            WM_RBUTTONUP => self.click(lp),
            _ => return false,
        }
        true
    }

    /// Щелчок открывает окно; пока курсор не сменит ячейку, панель не возвращается.
    fn click(&self, lp: LPARAM) {
        panel::mouse(Mouse::Busy);
        self.app.open_row(self.row_at(lp));
    }

    /// Сообщает панели, над какой ячейкой курсор.
    fn point(&mut self, lp: LPARAM) {
        let row = self.row_at(lp);
        let cell = self.paint.tile_at(f32::from(lp as i16)).zip(self.paint.station(row)).zip(self.pos);
        let Some((((id, x, w), sn), (left, top))) = cell else { return };
        if self.over.as_ref().is_some_and(|o| o.0 == id && o.1 == sn) {
            return;
        }
        self.over = Some((id, sn.clone()));
        let anchor = RECT { left: left + x as i32, top, right: left + (x + w) as i32, bottom: top + self.size.1 };
        panel::mouse(Mouse::Over(panel::Ask { sn, id, anchor, scale: win::scale_of(self.hwnd) }));
    }

    fn tick(&mut self) {
        // при загрузке Windows ждём панель задач
        let want = self.app.cfg().strip.enabled && !win::taskbars().is_empty() && !win::fullscreen_over(self.hwnd);
        if !want {
            if self.shown {
                unsafe { ShowWindow(self.hwnd, SW_HIDE) };
                self.shown = false;
                panel::mouse(Mouse::Busy);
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
        if self.sample_bar() {
            self.show(true);
        }
        self.animate(self.paint.animated());
        // панель задач тоже «поверх всех» — возвращаемся наверх
        unsafe { SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }

    /// Плитки закрывают то, что под ними, цветом самой панели задач. Его видно у верхнего края панели,
    /// где нет ни значков, ни полоски. Возвращает, изменился ли он.
    fn sample_bar(&mut self) -> bool {
        let row = match (&self.bar, self.pos) {
            (Some(b), Some((x, _))) if self.drag.is_none() && self.paint.tiled() && b.rect.right - b.rect.left > b.rect.bottom - b.rect.top => {
                self.probe.grab_row(x, b.rect.top + (2. * b.scale).round() as i32, self.size.0)
            }
            _ => vec![],
        };
        self.paint.set_under(&row)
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
        self.paint.row_at(f32::from((lp >> 16) as i16) / self.size.1.max(1) as f32)
    }

    fn mouse_move(&mut self, lp: LPARAM) {
        if !self.hover {
            self.hover = true;
            win::track_leave(self.hwnd);
            self.tick();
        }
        if self.press.is_none() {
            self.point(lp);
        }
        let (Some(from), Some(pos)) = (self.press, self.pos) else { return };
        let p = win::cursor();
        if self.drag.is_none() && (p.x - from.x).abs() + (p.y - from.y).abs() > 4 && !self.app.cfg().strip.locked {
            self.drag = Some(from.x - pos.0);
            panel::mouse(Mouse::Busy);
            self.paint.set_under(&[]); // в движении подложка от старого места была бы видна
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

    #[test]
    fn charts_keep_gaps_and_bounds() {
        let at = |t: i64, w: f64, a: f64| Point { t, w_in: Some(w), amp: Some(a), ..Default::default() };
        let pts = [at(100, 9e9, 0.), at(8_300, 500., -4.), at(8_330, 1000., 4.), at(9_900, 0., 0.), at(9_930, 250., -8.), at(9_960, 250., 8.)];
        let chart = |id, v, now| chart(id, series(id, &Cell { v, ..Default::default() }, &pts, now), 1000., now);
        let c = chart("in", Some(400.), 9_970.);
        assert_eq!(c.parts.iter().map(Vec::len).collect::<Vec<_>>(), [2, 4]); // старая точка отброшена, перерыв разрывает линию
        assert!(c.parts.iter().flatten().all(|p| (0. ..=1.).contains(&p.0) && (0. ..=1.).contains(&p.1)));
        assert_eq!((c.zero, c.parts[1][3].0), (0., 1.));
        assert_eq!(chart("amp", None, 9_970.).zero, 0.5);
        // станция давно молчит — линия не дотягивается до текущего времени
        assert!(chart("in", None, 10_600.).parts[0].last().unwrap().0 < 0.7);
        assert!(chart("eta", None, 9_970.).parts.is_empty());
    }
}
