//! Панель над полоской: подробности показателя, на который навели мышь.
//!
//! Окно живёт в своём потоке и не забирает фокус. Открывается с небольшой задержкой, чтобы не мелькать,
//! когда курсор просто проходит мимо, и остаётся, пока курсор на полоске или на самой панели.

use crate::{
    app::App,
    paint::*,
    strip::{self, Chart},
    strip_paint::{icon, plot},
    theme::{Palette, Rgb},
    view::{fmt_dur, Mode, View},
    win::{self, Layer},
    Cmd,
};
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicIsize, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Instant,
};
use tiny_skia::Pixmap;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    UI::{Controls::WM_MOUSELEAVE, WindowsAndMessaging::*},
};

const CLASS: &str = "EcoFlowDeskPanelRs";
const WM_ASK: u32 = WM_APP + 1;
const TICK: usize = 1;
const FRAME: usize = 2;
const POLL: usize = 3;
/// Задержки в секундах: первое появление, переход на соседнюю ячейку, закрытие.
const OPEN: f32 = 0.35;
const SWITCH: f32 = 0.12;
const LEAVE: f32 = 0.3;
const RISE: f32 = 0.14; // секунд на появление

/// Размеры в логических px: ширина, поле под тень, поля внутри, зазор до панели задач.
const W: f32 = 320.;
const M: f32 = 16.;
const PAD: f32 = 16.;
const GAP: f32 = 10.;
const HEAD: f32 = 152.;
const LIST: f32 = 40.;
const ROW: f32 = 38.;
const FOOT: f32 = 45.;

// ---------------------------------------------------------------- содержимое
/// Строка списка: значок, название, значение и доля полоски.
#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    icon: &'static str,
    name: &'static str,
    value: String,
    share: f32,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Content {
    id: &'static str,
    title: &'static str,
    station: String,
    color: Rgb,
    /// цвет числа, если заряд низкий
    alert: Option<Rgb>,
    value: String,
    unit: &'static str,
    note: &'static str,
    chart: Chart,
    facts: Vec<(&'static str, String)>,
    list: &'static str,
    rows: Vec<Row>,
}

fn with(v: Option<f64>, d: usize, unit: &str) -> String {
    v.map_or("—".into(), |v| format!("{} {unit}", num(v, d)))
}

/// Строки по убыванию; самая большая занимает всю ширину, как в диспетчере задач.
fn by_power(list: Vec<(&'static str, &'static str, Option<f64>)>) -> Vec<Row> {
    let mut list: Vec<_> = list.into_iter().filter_map(|(i, n, w)| Some((i, n, w?.max(0.)))).collect();
    list.sort_by(|a, b| b.2.total_cmp(&a.2));
    let top = list.first().map_or(1., |x| x.2).max(1.);
    list.into_iter().map(|(icon, name, w)| Row { icon, name, value: with(Some(w), 0, "Вт"), share: (w / top) as f32 }).collect()
}

fn sources(v: &View) -> Vec<Row> {
    let battery = v.battery.w.filter(|w| *w < -2.).map(|w| -w);
    by_power(vec![("vin", "Сеть", v.ac_in.w), ("sun", "Солнце", v.solar.w), ("soc", "Батарея", battery)])
}

fn consumers(v: &View) -> Vec<Row> {
    let charge = v.battery.w.filter(|w| *w > 2.);
    by_power(vec![
        ("vout", "Розетки", v.ac_out.w),
        ("usb", "USB-A", Some(v.usb_a)),
        ("usb", "USB-C", Some(v.usb_c)),
        ("car", "12 В", v.car.w),
        ("soc", "Зарядка батареи", charge),
    ])
}

fn heat(v: &View) -> Vec<Row> {
    let list = [("Батарея", v.temps.bat), ("Силовые ключи", v.battery.mos_temp), ("Инвертор", v.temps.inv), ("Солнечный вход", v.temps.mppt)];
    list.into_iter()
        .filter_map(|(name, t)| t.map(|t| Row { icon: "temp", name, value: with(Some(t), 0, "°C"), share: (t / 80.).clamp(0., 1.) as f32 }))
        .collect()
}

/// Содержимое панели показателя id; chart — его график за полчаса.
pub fn content(id: &str, station: String, online: bool, v: &View, chart: Chart, pal: &Palette) -> Option<Content> {
    let (id, label, color) = strip::column(id, pal)?;
    let cell = strip::cell(id, Some(v), pal);
    let left = v.minutes.map_or("—".into(), |m| fmt_dur(m * 60.));
    let left = (if v.mode == Mode::Charging { "До полной" } else { "Хватит на" }, left);
    let energy = ("Энергия", with(v.energy_wh, 0, "Вт·ч"));
    let volts = |x| ("Напряжение", with(x, 0, "В"));
    let amps = |x| ("Ток", with(x, 1, "А"));
    let hertz = |x| ("Частота", with(x, 0, "Гц"));
    let watts = |x| ("Мощность", with(x, 0, "Вт"));
    let (grid, out) = (&v.ac_in, &v.ac_out);
    let hz = v.grid_hz().map(|x| x.0);
    let mode = match v.mode {
        Mode::Charging => "Заряжается",
        Mode::Discharging => "Разряжается",
        Mode::Full => "Заряжена",
        Mode::Idle => "Ожидание",
    };
    let (title, note, facts) = match id {
        "soc" => (label, mode, vec![energy, left, ("Здоровье", with(v.battery.soh, 0, "%"))]),
        "eta" => (left.0, mode, vec![("Заряд", with(v.soc, 0, "%")), energy, ("Расход", with(Some(v.w_out), 0, "Вт"))]),
        "in" => (label, "Общая мощность", vec![("Сеть", with(v.grid_v(), 0, "В")), amps(grid.a), hertz(hz)]),
        "out" => (label, "Общая мощность", vec![volts(out.v), amps(out.a), left]),
        "vin" => (label, "Напряжение", vec![hertz(hz), amps(grid.a), watts(grid.w)]),
        "hz" => (label, if v.grid_hz().is_some_and(|x| !x.1) { "На выходе" } else { "В сети" }, vec![volts(v.grid_v()), amps(grid.a), watts(grid.w)]),
        "sun" => (label, "Мощность", vec![volts(v.solar.v), amps(v.solar.a), ("Весь вход", with(Some(v.w_in), 0, "Вт"))]),
        "vout" => ("Розетки", "Напряжение", vec![hertz(out.hz), amps(out.a), watts(out.w)]),
        "temp" => (
            "Температура",
            "Батарея",
            vec![
                ("Мин. ячейка", with(v.battery.cell_min_t, 0, "°C")),
                ("Макс. ячейка", with(v.battery.cell_max_t, 0, "°C")),
                ("Циклы", v.battery.cycles.map_or("—".into(), |c| num(c, 0))),
            ],
        ),
        _ => ("Ток батареи", mode, vec![("Напряжение", with(v.battery.v, 1, "В")), watts(v.battery.w), ("Заряд", with(v.soc, 0, "%"))]),
    };
    let (list, rows) = match id {
        "in" | "sun" | "vin" | "hz" => ("Откуда энергия", sources(v)),
        "temp" => ("Нагрев", heat(v)),
        _ => ("Куда уходит энергия", consumers(v)),
    };
    Some(Content {
        id,
        title,
        station,
        color,
        alert: cell.color.filter(|k| *k != pal.done),
        value: cell.text(None),
        unit: cell.unit,
        note: if online { note } else { "Нет связи" },
        chart,
        facts,
        list,
        rows,
    })
}

// ---------------------------------------------------------------- рисование
#[derive(Clone, Copy, PartialEq, Debug)]
enum Button {
    Window,
    Settings,
}

fn height(c: &Content) -> f32 {
    HEAD + if c.rows.is_empty() { 0. } else { LIST + ROW * c.rows.len() as f32 } + FOOT
}

/// Кнопка под точкой, координаты от угла самой панели в логических px.
fn button_at(c: &Content, x: f32, y: f32) -> Option<Button> {
    let h = height(c);
    if !(0. ..W).contains(&x) || !(h - FOOT..h).contains(&y) {
        return None;
    }
    Some(if x < W / 2. { Button::Window } else { Button::Settings })
}

fn render(c: &Content, light: bool, pal: &Palette, hover: Option<Button>, s: f32) -> Pixmap {
    let (bg, ink) = if light { (Rgb(249, 249, 251), Rgb(26, 26, 26)) } else { (Rgb(40, 42, 48), Rgb::WHITE) };
    let muted = bg.mix(ink, 0.55);
    let tint = |k: Rgb| match (light, pal.dark) {
        (true, _) => k.mix(Rgb::BLACK, 0.25),
        (false, true) => k.mix(Rgb::WHITE, 0.1),
        (false, false) => k.mix(Rgb::WHITE, 0.35),
    };
    let color = tint(c.color);
    let (bold, regular) = (Font::bold(), Font::regular());
    let (w, h, pad, r) = (W * s, (height(c) * s).round(), PAD * s, 8. * s);
    let mut p = pixmap(w as i32, h as i32);
    p.fill(rgba(bg, 1.));
    let line = |p: &mut Pixmap, y: f32| fill(p, 0., (y * s).round(), w, s.round().max(1.), &solid(ink, 0.08));

    icon(&mut p, c.id, pad, 16. * s, 16. * s, color);
    bold.draw(&mut p, c.title, 14. * s, pad + 24. * s, 24. * s, 0., ink, 1.);
    let room = w - 2. * pad - 36. * s - bold.width(c.title, 14. * s);
    regular.draw(&mut p, &regular.ellipsis(&c.station, 12. * s, room), 12. * s, w - pad, 24. * s, 1., muted, 1.);

    // длинный текст вместо числа («12 ч 05 м») уменьшается, чтобы не задеть график
    let (chart_x, chart_w) = (w - pad - 150. * s, 150. * s);
    let unit_w = if c.unit.is_empty() { 0. } else { regular.width(c.unit, 14. * s) + 5. * s };
    let free = chart_x - pad - 10. * s - unit_w;
    let big = 28. * s * (free / bold.width(&c.value, 28. * s)).min(1.);
    let value_ink = c.alert.map_or(ink, tint);
    bold.draw(&mut p, &c.value, big, pad, 58. * s, 0., value_ink, 1.);
    regular.draw(&mut p, c.unit, 14. * s, pad + bold.width(&c.value, big) + 5. * s, 62. * s, 0., muted, 1.);
    regular.draw(&mut p, c.note, 12. * s, pad, 83. * s, 0., muted, 1.);
    fill(&mut p, chart_x, 46. * s, chart_w, 45. * s, &solid(ink, 0.04));
    plot(&mut p, &c.chart, (chart_x, 46. * s, chart_w, 45. * s), s, c.alert.map_or(color, tint), 0.27);

    if c.chart.parts.is_empty() {
        regular.draw(&mut p, "Данные копятся", 11.5 * s, chart_x + chart_w / 2., 68. * s, 0.5, muted, 1.);
    }

    for (i, (name, value)) in c.facts.iter().enumerate() {
        let x = pad + i as f32 * (w - 2. * pad) / 3.;
        regular.draw(&mut p, name, 11.5 * s, x, 112. * s, 0., muted, 1.);
        bold.draw(&mut p, value, 12.5 * s, x, 131. * s, 0., ink, 1.);
    }
    line(&mut p, HEAD);
    if !c.rows.is_empty() {
        regular.draw(&mut p, c.list, 12. * s, pad, (HEAD + 20.) * s, 0., muted, 1.);
    }
    for (i, r) in c.rows.iter().enumerate() {
        let y = HEAD + LIST + ROW * i as f32 + 8.;
        let (x, a) = (pad + 24. * s, if r.share > 0. { 1. } else { 0.5 });
        icon(&mut p, r.icon, pad, (y - 8.) * s, 16. * s, bg.mix(color, 0.4 + 0.6 * a));
        regular.draw(&mut p, r.name, 13. * s, x, y * s, 0., ink, a);
        bold.draw(&mut p, &r.value, 12.5 * s, w - pad, y * s, 1., ink, a);
        let (ly, lw, lh) = ((y + 13.) * s, w - pad - x, 3. * s);
        fill_round(&mut p, x, ly, lw, lh, lh, &solid(ink, 0.08));
        fill_round(&mut p, x, ly, lw * r.share, lh, lh, &solid(color, 1.));
    }
    let top = height(c) - FOOT;
    line(&mut p, top);
    for (b, name, kind, x) in [(Button::Window, "Открыть окно", "window", 0.), (Button::Settings, "Настройки", "gear", w / 2.)] {
        if hover == Some(b) {
            fill_round(&mut p, x + 4. * s, (top + 5.) * s, w / 2. - 8. * s, (FOOT - 9.) * s, 4. * s, &solid(ink, 0.08));
        }
        icon(&mut p, kind, x + pad, (top + 15.) * s, 16. * s, muted);
        regular.draw(&mut p, name, 13. * s, x + pad + 23. * s, (top + 23.) * s, 0., ink, 0.85);
    }
    clip_round(&mut p, r);
    stroke_round(&mut p, 0., 0., w, h, r, s.round().max(1.), &solid(ink, 0.12));

    let m = (M * s).round();
    let mut out = pixmap((w + 2. * m) as i32, (h + 2. * m) as i32);
    fill_round(&mut out, m, m + 3. * s, w, h, r, &solid(Rgb::BLACK, if light { 0.22 } else { 0.4 }));
    blur(&mut out, (4. * s) as usize);
    draw(&mut out, &p, m as i32, m as i32, 1.);
    out
}

// ---------------------------------------------------------------- окно
/// Что показать и где: anchor — плитка на экране, scale — масштаб её монитора.
#[derive(Clone)]
pub struct Ask {
    pub sn: String,
    pub id: &'static str,
    pub anchor: RECT,
    pub scale: f32,
}

/// Что сделала мышь на полоске.
pub enum Mouse {
    Over(Ask),
    Left,
    /// щёлкнули или потащили полоску — панель мешает
    Busy,
}

static ASK: Mutex<Option<Mouse>> = Mutex::new(None);
static WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Можно звать из любого потока.
pub fn mouse(m: Mouse) {
    *ASK.lock().unwrap() = Some(m);
    let h = WINDOW.load(Ordering::Relaxed);
    if h != 0 {
        unsafe { PostMessageW(h as HWND, WM_ASK, 0, 0) };
    }
}

/// Что сделать с панелью, когда истечёт задержка.
#[derive(Clone)]
enum Plan {
    Show(Ask),
    Hide,
}

struct Panel {
    app: Arc<App>,
    hwnd: HWND,
    layer: Layer,
    open: Option<Ask>,
    content: Option<Content>,
    img: Option<Pixmap>,
    hover: Option<Button>,
    plan: Option<(Plan, Instant)>,
    /// когда появилась
    since: Instant,
}

thread_local!(static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) });

pub fn start(app: Arc<App>) {
    thread::spawn(move || {
        let hwnd = win::create_layered(CLASS, "EcoFlow Desk Panel", IDC_ARROW, proc);
        PANEL.with(|p| {
            *p.borrow_mut() = Some(Panel {
                app,
                hwnd,
                layer: Layer::new(),
                open: None,
                content: None,
                img: None,
                hover: None,
                plan: None,
                since: Instant::now(),
            })
        });
        WINDOW.store(hwnd as isize, Ordering::Relaxed);
        win::message_loop();
    });
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as LRESULT;
    }
    let done = PANEL.with(|p| match p.try_borrow_mut() {
        Ok(mut p) => p.as_mut().is_some_and(|p| p.on(msg, wp, lp)),
        Err(_) => false,
    });
    if done { 0 } else { DefWindowProcW(h, msg, wp, lp) }
}

impl Panel {
    fn on(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
        match msg {
            WM_ASK => self.ask(),
            WM_TIMER if wp == FRAME => {
                if self.since.elapsed().as_secs_f32() >= RISE {
                    unsafe { KillTimer(self.hwnd, FRAME) };
                }
                self.push();
            }
            WM_TIMER if wp == POLL => self.poll(),
            WM_TIMER => self.tick(),
            WM_MOUSEMOVE => {
                win::track_leave(self.hwnd);
                self.set_hover(self.button(lp));
            }
            WM_MOUSELEAVE => self.set_hover(None),
            WM_LBUTTONUP => {
                if let (Some(b), Some(a)) = (self.button(lp), self.open.clone()) {
                    self.hide();
                    match b {
                        Button::Window => self.app.open_station(&a.sn),
                        Button::Settings => self.app.send(Cmd::Show { settings: true }),
                    }
                }
            }
            _ => return false,
        }
        true
    }

    fn ask(&mut self) {
        let Some(m) = ASK.lock().unwrap().take() else { return };
        let plan = match m {
            Mouse::Busy => return self.hide(),
            Mouse::Left => Plan::Hide,
            Mouse::Over(a) => Plan::Show(a),
        };
        self.plan = Some((plan, Instant::now()));
        unsafe { SetTimer(self.hwnd, POLL, 30, None) };
    }

    fn poll(&mut self) {
        let Some((plan, at)) = self.plan.clone() else { return self.stop_poll() };
        let passed = at.elapsed().as_secs_f32();
        match plan {
            Plan::Show(a) => {
                if self.open.as_ref().is_some_and(|o| (o.id, &o.sn) == (a.id, &a.sn)) {
                    self.stop_poll();
                } else if passed >= if self.open.is_some() { SWITCH } else { OPEN } {
                    self.stop_poll();
                    self.show(a);
                }
            }
            Plan::Hide if self.open.is_none() => self.stop_poll(),
            // с полоски можно перейти на панель и нажать её кнопки
            Plan::Hide if self.under(win::cursor()) => self.plan = Some((Plan::Hide, Instant::now())),
            Plan::Hide if passed >= LEAVE => self.hide(),
            Plan::Hide => {}
        }
    }
    fn stop_poll(&mut self) {
        self.plan = None;
        unsafe { KillTimer(self.hwnd, POLL) };
    }

    /// Точка на панели или в зазоре между ней и полоской.
    fn under(&self, p: POINT) -> bool {
        self.open.as_ref().is_some_and(|a| reach(&win::rect(self.hwnd), &a.anchor, a.scale, p))
    }

    fn show(&mut self, a: Ask) {
        let Some(c) = self.app.panel(&a.sn, a.id) else { return self.hide() };
        let first = self.open.is_none();
        (self.open, self.content, self.hover) = (Some(a), Some(c), None);
        if first {
            self.since = Instant::now();
        }
        self.draw();
        if first {
            unsafe {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                SetTimer(self.hwnd, TICK, 1000, None);
                if self.app.cfg().strip.anim {
                    SetTimer(self.hwnd, FRAME, 16, None);
                }
            }
        }
    }

    fn tick(&mut self) {
        let Some(a) = &self.open else { return };
        match self.app.panel(&a.sn, a.id) {
            Some(c) => {
                if self.content.as_ref() != Some(&c) {
                    self.content = Some(c);
                    self.draw();
                }
            }
            None => self.hide(),
        }
    }

    fn hide(&mut self) {
        self.stop_poll();
        if self.open.take().is_none() {
            return;
        }
        (self.content, self.img) = (None, None);
        unsafe {
            KillTimer(self.hwnd, TICK);
            KillTimer(self.hwnd, FRAME);
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    fn draw(&mut self) {
        if let (Some(a), Some(c)) = (&self.open, &self.content) {
            self.img = Some(render(c, win::taskbar_light(), &self.app.palette(), self.hover, a.scale));
            self.push();
        }
    }

    fn push(&mut self) {
        let (Some(a), Some(img)) = (&self.open, &self.img) else { return };
        let t = if self.app.cfg().strip.anim { (self.since.elapsed().as_secs_f32() / RISE).min(1.) } else { 1. };
        let t = 1. - (1. - t) * (1. - t);
        let size = (img.width() as i32, img.height() as i32);
        let (x, y) = place(&a.anchor, &win::work_area_at(&a.anchor), size, a.scale);
        self.layer.push(self.hwnd, img, (x, y + ((1. - t) * 10. * a.scale) as i32), t);
    }

    fn button(&self, lp: LPARAM) -> Option<Button> {
        let s = self.open.as_ref()?.scale;
        let at = |v: i16| f32::from(v) / s - M;
        button_at(self.content.as_ref()?, at(lp as i16), at((lp >> 16) as i16))
    }

    fn set_hover(&mut self, b: Option<Button>) {
        if self.hover != b {
            self.hover = b;
            self.draw();
        }
    }
}

/// Видимая часть окна w вместе с полосой до ячейки a: по ней курсор идёт с полоски на панель.
fn reach(w: &RECT, a: &RECT, s: f32, p: POINT) -> bool {
    let m = (M * s).round() as i32;
    let (top, bottom) = ((w.top + m).min(a.bottom), (w.bottom - m).max(a.top));
    (w.left + m..w.right - m).contains(&p.x) && (top..bottom).contains(&p.y)
}

/// Угол картинки (вместе с полем под тень): над плиткой по её середине, но не за краем экрана.
/// Если панель задач наверху — под плиткой.
fn place(a: &RECT, wa: &RECT, (w, h): (i32, i32), s: f32) -> (i32, i32) {
    let (m, gap) = ((M * s).round() as i32, (GAP * s).round() as i32);
    let x = ((a.left + a.right - w) / 2).min(wa.right - w + m - gap).max(wa.left - m + gap);
    let above = a.top.min(wa.bottom) - gap - h + m;
    let y = if above + m >= wa.top { above } else { a.bottom.max(wa.top) + gap - m };
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cloud::Conn, demo, view};

    fn panel(id: &str, station: usize, theme: &str) -> Content {
        let s = &demo::Demo::new().snapshots()[station];
        let v = view::build(&s.data, &s.sn, &s.name).unwrap();
        let (pal, now) = (Palette::of(theme), crate::now());
        let chart = strip::history_chart(id, &v, &demo::history(&s.sn, now, 15.8), now, &pal);
        content(id, s.name.clone(), s.status == Conn::Online, &v, chart, &pal).unwrap()
    }

    /// С ECOFLOW_SHOTS=папка сохраняет картинки для просмотра.
    #[test]
    fn every_metric_has_a_panel() {
        for (i, id) in ["soc", "in", "out", "vin", "hz", "sun", "eta", "temp", "vout", "amp"].into_iter().enumerate() {
            let (light, theme) = if i % 5 == 4 { (true, "light") } else { (false, "ios") };
            let c = panel(id, i % 2, theme);
            assert!(c.facts.len() == 3 && !c.rows.is_empty(), "{id}");
            assert!(!c.chart.parts.is_empty() || id == "eta", "{id}"); // полная станция времени не считает
            assert!(c.rows.iter().all(|r| (0. ..=1.).contains(&r.share)));
            let img = render(&c, light, &Palette::of(theme), (i == 0).then_some(Button::Window), 1.5);
            if let Ok(dir) = std::env::var("ECOFLOW_SHOTS") {
                img.save_png(format!("{dir}/panel{i}.png")).unwrap();
            }
        }
    }

    #[test]
    fn energy_lists() {
        let c = panel("out", 0, "ios");
        assert_eq!((c.rows[0].name, c.rows[0].share, c.rows.len()), ("Зарядка батареи", 1., 5));
        let c = panel("in", 1, "ios"); // вторая станция без сети работает от батареи и солнца
        assert_eq!(c.rows.iter().map(|r| r.name).collect::<Vec<_>>(), ["Батарея", "Солнце", "Сеть"]);
        assert_eq!(c.rows[2].share, 0.);
    }

    #[test]
    fn buttons() {
        let c = panel("soc", 0, "ios");
        let y = height(&c) - 20.;
        assert_eq!([(20., y), (300., y), (20., 60.), (-1., y), (20., y + 30.)].map(|p| button_at(&c, p.0, p.1)), [Some(Button::Window), Some(Button::Settings), None, None, None]);
    }

    #[test]
    fn way_from_strip_to_panel() {
        let (w, a) = (RECT { left: 100, top: 500, right: 452, bottom: 1039 }, RECT { left: 200, top: 1033, right: 300, bottom: 1079 });
        let at = |x, y| reach(&w, &a, 1., POINT { x, y });
        assert_eq!([at(250, 700), at(250, 1028), at(250, 1040), at(110, 700), at(250, 505)], [true, true, false, false, false]);
    }

    #[test]
    fn stays_on_screen() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        let wa = r(0, 0, 1920, 1032);
        let (size, tile) = ((352, 432), |x| r(x, 1033, x + 100, 1079));
        assert_eq!(place(&tile(900), &wa, size, 1.), (774, 606)); // низ панели на 10 px выше панели задач
        assert_eq!(place(&tile(0), &wa, size, 1.).0, -6);
        assert_eq!(place(&tile(1900), &wa, size, 1.).0, 1574);
        assert_eq!(place(&r(900, 1, 1000, 47), &r(0, 48, 1920, 1080), size, 1.).1, 42); // панель задач наверху
    }
}
