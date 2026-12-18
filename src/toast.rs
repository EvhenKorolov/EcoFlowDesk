//! Оповещения стопкой в углу экрана.
//!
//! Новое ложится поверх прежних, под курсором стопка раскрывается веером. Карточку можно смахнуть
//! вправо, закрыть крестиком или щёлкнуть по ней — откроется окно программы. Пока курсор на стопке,
//! время не идёт.

use crate::{
    app::App,
    paint::*,
    strip_paint::icon,
    theme::{Palette, Rgb},
    win::{self, Layer},
    Cmd,
};
use std::{
    cell::RefCell,
    ptr::null_mut,
    sync::{
        atomic::{AtomicIsize, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Instant,
};
use tiny_skia::Pixmap;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    Media::Audio::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    GridOn,
    GridOff,
    Low,
    Full,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub kind: Kind,
    pub title: String,
    pub body: String,
    pub chips: Vec<(String, String)>,
}

const WM_NEW: u32 = WM_APP + 1;
const LIFE: f32 = 9.; // секунд на экране
const KEEP: usize = 4; // карточек в стопке
/// Карточка и поле под тень вокруг неё, логические px.
const W: f32 = 412.;
const H: f32 = 118.;
const M: f32 = 16.;
const GAP: f32 = 10.;

static QUEUE: Mutex<Vec<Toast>> = Mutex::new(vec![]);
static WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Показать оповещение. Можно звать из любого потока.
pub fn show(t: Toast, sound: bool) {
    if sound {
        let name = win::wide(match t.kind {
            Kind::GridOn | Kind::Full => "SystemNotification",
            Kind::GridOff | Kind::Low => "SystemExclamation",
        });
        unsafe { PlaySoundW(name.as_ptr(), null_mut(), SND_ALIAS | SND_ASYNC | SND_NODEFAULT) };
    }
    QUEUE.lock().unwrap().push(t);
    let h = WINDOW.load(Ordering::Relaxed);
    if h != 0 {
        unsafe { PostMessageW(h as HWND, WM_NEW, 0, 0) };
    }
}

pub fn start(app: Arc<App>) {
    thread::spawn(move || {
        let hwnd = win::create_layered("EcoFlowDeskToastRs", "EcoFlow Desk Notification", IDC_HAND, proc);
        STACK.with(|s| *s.borrow_mut() = Some(Stack::new(app, hwnd)));
        WINDOW.store(hwnd as isize, Ordering::Relaxed);
        unsafe { PostMessageW(hwnd, WM_NEW, 0, 0) };
        win::message_loop();
    });
}

// ---------------------------------------------------------------- карточка
/// Всё неподвижное рисуется один раз, волны и полоса времени — поверх каждый кадр.
struct Card {
    img: Pixmap,
    color: Rgb,
    track: Rgb,
    /// положение: вправо, вверх от нижней карточки, масштаб, видимость
    x: f32,
    y: f32,
    k: f32,
    a: f32,
    age: f32,
    life: f32,
    out: bool,
}

impl Card {
    fn new(t: &Toast, pal: &Palette, s: f32) -> Self {
        let dark = pal.dark;
        let color = match t.kind {
            Kind::GridOn | Kind::Full => pal.done,
            Kind::GridOff => pal.late,
            Kind::Low => pal.warn,
        };
        // каждая карточка слегка окрашена своим цветом
        let bg = if dark { Rgb(30, 33, 44).mix(color, 0.10) } else { Rgb(252, 252, 254).mix(color, 0.07) };
        let ink = if dark { Rgb::WHITE } else { Rgb::BLACK };
        let muted = bg.mix(pal.text, 0.66);
        let (w, h, m) = (W * s, H * s, M * s);
        let (tw, th) = ((w + 2. * m) as i32, (h + 2. * m) as i32);
        let mut p = pixmap(tw, th);
        fill_round(&mut p, m, m + 4. * s, w, h, 16. * s, &solid(Rgb::BLACK, if dark { 0.42 } else { 0.2 }));
        blur(&mut p, (5. * s) as usize);
        let mut c = pixmap(w as i32, h as i32);
        fill(&mut c, 0., 0., w, h, &gradient((0., 0.), (0., h), &[(0., bg.mix(ink, if dark { 0.05 } else { 0. }), 1.), (1., bg, 1.)]));
        blob(&mut c, (40. * s, 42. * s), 120. * s, color, if dark { 0.34 } else { 0.22 });
        clip_round(&mut c, 16. * s);
        stroke_round(&mut c, 0., 0., w, h, 16. * s, s, &solid(bg.mix(ink, 0.14), 1.));
        let (cx, cy) = (40. * s, 42. * s);
        circle(&mut c, cx, cy, 21. * s, &gradient((0., cy - 21. * s), (0., cy + 21. * s), &[(0., color.mix(Rgb::WHITE, 0.18), 1.), (1., color, 1.)]));
        let name = match t.kind {
            Kind::Low => "low",
            Kind::Full => "full",
            _ => "vin",
        };
        icon(&mut c, name, cx - 12. * s, cy - 12. * s, 24. * s, Rgb::WHITE);
        if t.kind == Kind::GridOff {
            let line = [(cx - 9.5 * s, cy - 9.5 * s), (cx + 9.5 * s, cy + 9.5 * s)];
            polyline(&mut c, line, 5. * s, &solid(color, 1.)); // перечёркнутая молния
            polyline(&mut c, line, 1.9 * s, &solid(Rgb::WHITE, 1.));
        }
        let (bold, regular, x) = (Font::bold(), Font::regular(), 76. * s);
        bold.draw(&mut c, &t.title, 15. * s, x, 27. * s, 0., pal.text, 1.);
        let body = regular.ellipsis(&t.body, 12.5 * s, w - x - 18. * s);
        regular.draw(&mut c, &body, 12.5 * s, x, 49. * s, 0., muted, 1.);
        let mut q = x;
        for (l, v) in &t.chips {
            let lw = regular.width(l, 11. * s);
            let cw = lw + bold.width(v, 12.5 * s) + 19. * s;
            if q + cw > w - 12. * s {
                break;
            }
            fill_round(&mut c, q, 69. * s, cw, 25. * s, 8. * s, &solid(bg.mix(ink, 0.08), 1.));
            regular.draw(&mut c, l, 11. * s, q + 7.5 * s, 81.5 * s, 0., muted, 1.);
            bold.draw(&mut c, v, 12.5 * s, q + 12. * s + lw, 81.5 * s, 0., pal.text, 1.);
            q += cw + 6. * s;
        }
        let (bx, by, r) = (w - 20. * s, 20. * s, 4. * s);
        for d in [1., -1.] {
            polyline(&mut c, [(bx - r, by - r * d), (bx + r, by + r * d)], 1.5 * s, &solid(muted, 1.));
        }
        draw(&mut p, &c, m as i32, m as i32, 1.);
        Self { img: p, color, track: bg.mix(pal.text, 0.14), x: 0., y: -46., k: 1., a: 0., age: 0., life: 0., out: false }
    }
}

// ---------------------------------------------------------------- стопка
struct Stack {
    app: Arc<App>,
    hwnd: HWND,
    layer: Layer,
    s: f32,
    /// первая — самая новая, она внизу
    cards: Vec<Card>,
    last: Instant,
    open: bool,
    press: Option<(usize, POINT)>,
    drag: f32,
    origin: (i32, i32),
    visible: bool,
}

thread_local!(static STACK: RefCell<Option<Stack>> = const { RefCell::new(None) });

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as LRESULT;
    }
    let done = STACK.with(|s| match s.try_borrow_mut() {
        Ok(mut s) => s.as_mut().is_some_and(|s| s.on(msg)),
        Err(_) => false,
    });
    if done { 0 } else { DefWindowProcW(h, msg, wp, lp) }
}

impl Stack {
    fn new(app: Arc<App>, hwnd: HWND) -> Self {
        Self {
            app,
            hwnd,
            layer: Layer::new(),
            s: 1.,
            cards: vec![],
            last: Instant::now(),
            open: false,
            press: None,
            drag: 0.,
            origin: (0, 0),
            visible: false,
        }
    }

    fn on(&mut self, msg: u32) -> bool {
        match msg {
            WM_NEW => self.take(),
            WM_TIMER => self.tick(),
            WM_LBUTTONDOWN => {
                let p = win::cursor();
                self.press = self.hit(p).map(|i| (i, p));
                self.drag = 0.;
                unsafe { SetCapture(self.hwnd) };
            }
            WM_MOUSEMOVE => {
                if let Some((_, from)) = self.press {
                    self.drag = (win::cursor().x - from.x) as f32 / self.s;
                }
            }
            WM_LBUTTONUP => {
                unsafe { ReleaseCapture() };
                let p = win::cursor();
                if let Some((i, _)) = self.press.take() {
                    self.release(i, p);
                } else if self.over_clear(p) {
                    self.cards.iter_mut().for_each(|c| c.out = true);
                }
                self.drag = 0.;
            }
            _ => return false,
        }
        true
    }

    fn release(&mut self, i: usize, p: POINT) {
        let drag = self.drag;
        let (x, y) = self.local(p);
        let Some(c) = self.cards.get_mut(i) else { return };
        if drag.abs() > 5. {
            c.x += drag;
            c.out = drag > 70.; // смахнули
            return;
        }
        let top = -c.y - H;
        c.out = true;
        if !(x > W - 34. && y < top + 34.) {
            self.app.send(Cmd::Show { settings: false });
        }
    }

    fn take(&mut self) {
        let new: Vec<Toast> = std::mem::take(&mut *QUEUE.lock().unwrap());
        if new.is_empty() {
            return;
        }
        if self.cards.is_empty() {
            self.s = win::scale_of(self.hwnd);
            self.last = Instant::now();
        }
        let pal = self.app.palette();
        new.iter().for_each(|t| self.cards.insert(0, Card::new(t, &pal, self.s)));
        self.cards.iter_mut().skip(KEEP).for_each(|c| c.out = true);
        unsafe { SetTimer(self.hwnd, 1, 16, None) };
        self.tick();
    }

    fn tick(&mut self) {
        let dt = self.last.elapsed().as_secs_f32().min(0.1);
        self.last = Instant::now();
        let inside = self.press.is_some() || self.visible && self.inside(win::cursor());
        self.open = inside;
        self.advance(dt);
        if self.cards.is_empty() {
            unsafe {
                KillTimer(self.hwnd, 1);
                ShowWindow(self.hwnd, SW_HIDE);
            }
            (self.visible, self.press) = (false, None);
            return;
        }
        let img = render(&self.cards, self.s, self.open, self.press.map(|p| (p.0, self.drag)));
        let wa = win::work_area(self.hwnd);
        let edge = (2. * self.s) as i32;
        self.origin = (wa.right - img.width() as i32 + edge, wa.bottom - img.height() as i32 + edge);
        self.layer.push(self.hwnd, &img, self.origin, 1.);
        if !self.visible {
            self.visible = true;
            unsafe {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }

    fn advance(&mut self, dt: f32) {
        let press = self.press.map(|p| p.0);
        step(&mut self.cards, self.open, dt);
        let gone = |c: &Card| c.out && c.a < 0.02;
        if press.is_none() {
            self.cards.retain(|c| !gone(c));
        }
    }

    /// Точка экрана в логических пикселях: x от левого края карточек, y вверх отрицательный от их низа.
    fn local(&self, p: POINT) -> (f32, f32) {
        let h = canvas(self.cards.len()).1;
        ((p.x - self.origin.0) as f32 / self.s - M, (p.y - self.origin.1) as f32 / self.s - (h - M))
    }
    fn hit(&self, p: POINT) -> Option<usize> {
        let (x, y) = self.local(p);
        self.cards.iter().position(|c| !c.out && (0. ..W).contains(&x) && y > -c.y - H && y < -c.y)
    }
    /// Вся область стопки вместе с промежутками: иначе веер закрывался бы, пока курсор едет между карточками.
    fn inside(&self, p: POINT) -> bool {
        let (x, y) = self.local(p);
        let top = self.cards.iter().filter(|c| !c.out).map(|c| c.y + H).fold(0., f32::max);
        let extra = if self.open && self.many() { 40. } else { 0. };
        (0. ..W).contains(&x) && y < 0. && y > -top - extra
    }
    fn many(&self) -> bool {
        self.cards.iter().filter(|c| !c.out).count() > 1
    }
    fn over_clear(&self, p: POINT) -> bool {
        let (x, y) = self.local(p);
        let top = self.cards.iter().map(|c| c.y + H).fold(0., f32::max);
        self.open && self.many() && x > W - 120. && y < -top && y > -top - 40.
    }
}

/// Размер картинки для n карточек: раскрытый веер и кнопка над ним.
fn canvas(n: usize) -> (f32, f32) {
    (W + 2. * M, n as f32 * (H + GAP) - GAP + 2. * M + 40.)
}

/// Карточки плавно едут к своим местам: стопкой или веером.
fn step(cards: &mut [Card], open: bool, dt: f32) {
    let (near, mut depth) = (1. - (-dt * 13.).exp(), 0);
    for c in cards {
        c.age += dt;
        if !open && !c.out {
            c.life += dt;
            c.out = c.life > LIFE;
        }
        let d = depth as f32;
        let (x, y, k, a) = match () {
            _ if c.out => (W * 0.45, c.y, c.k, 0.),
            _ if open => (0., d * (H + GAP), 1., 1.),
            _ => (0., d * 11., 1. - d * 0.05, if depth < 3 { 1. } else { 0. }),
        };
        c.x += (x - c.x) * near;
        c.y += (y - c.y) * near;
        c.k += (k - c.k) * near;
        c.a += (a - c.a) * near;
        depth += usize::from(!c.out);
    }
}

fn render(cards: &[Card], s: f32, open: bool, drag: Option<(usize, f32)>) -> Pixmap {
    let (w, h) = canvas(cards.len());
    let mut p = pixmap((w * s) as i32, (h * s) as i32);
    let floor = h - M; // низ нижней карточки
    let mut front = true;
    let fronts: Vec<bool> = cards.iter().map(|c| !c.out && std::mem::take(&mut front)).collect();
    for (i, c) in cards.iter().enumerate().rev() {
        let dx = drag.filter(|d| d.0 == i).map_or(0., |d| if d.1 > 0. { d.1 } else { d.1 * 0.2 });
        let a = c.a * (1. - (dx / W).clamp(0., 0.7));
        // стопка уменьшается к верхнему краю, чтобы задние карточки выглядывали сверху
        let (x, y) = (c.x + dx + W * (1. - c.k) / 2., floor - c.y - H);
        draw_scaled(&mut p, &c.img, (x - M * c.k) * s + M * s, (y - M * c.k) * s, c.k, a);
        if !open && !fronts[i] {
            continue;
        }
        let at = |u: f32, v: f32| ((M + x + u * c.k) * s, (y + v * c.k) * s);
        let (cx, cy) = at(40., 42.);
        for q in [0., 0.5] {
            let t = (c.age * 0.6 + q).fract();
            ring(&mut p, cx, cy, (21. + t * 18.) * s * c.k, 1.8 * s, &solid(c.color, 0.55 * (1. - t).powf(1.6) * a));
        }
        let (lx, ly) = at(16., H - 10.);
        let (lw, lh) = ((W - 32.) * s * c.k, 2.5 * s);
        fill_round(&mut p, lx, ly, lw, lh, lh, &solid(c.track, a));
        fill_round(&mut p, lx, ly, lw * (1. - c.life / LIFE).max(0.), lh, lh, &solid(c.color, a));
    }
    let live: Vec<&Card> = cards.iter().filter(|c| !c.out).collect();
    if open && live.len() > 1 {
        // кнопка проявляется, когда веер раскрылся
        let top = live.iter().map(|c| c.y + H).fold(0., f32::max);
        let a = (live[1].y / (H + GAP)).clamp(0., 1.);
        let (f, text) = (Font::bold(), "Закрыть все");
        let bw = f.width(text, 12. * s) + 24. * s;
        let (x, y) = ((M + W) * s - bw, (floor - top - 34.) * s);
        fill_round(&mut p, x, y, bw, 27. * s, 13.5 * s, &solid(Rgb(34, 37, 48), 0.96 * a));
        f.draw(&mut p, text, 12. * s, x + bw / 2., y + 13. * s, 0.5, Rgb(232, 235, 243), a);
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toast(kind: Kind) -> Toast {
        let (title, body, chips) = match kind {
            Kind::GridOn => ("Свет появился", "Не было 2 ч 15 мин", [("Заряд", "41 %"), ("Сеть", "228 В"), ("Зарядка", "420 Вт")]),
            Kind::Low => ("Батарея садится", "Осталось 19 %", [("Заряд", "19 %"), ("Хватит на", "48 мин"), ("Нагрузка", "132 Вт")]),
            _ => (
                "Свет отключили",
                "Станция перешла на батарею · сеть была 6 ч 40 мин",
                [("Заряд", "64 %"), ("Хватит на", "5 ч 12 мин"), ("Нагрузка", "132 Вт")],
            ),
        };
        Toast { kind, title: title.into(), body: body.into(), chips: chips.map(|(a, b)| (a.into(), b.into())).into() }
    }

    /// С ECOFLOW_SHOTS=папка сохраняет картинки для просмотра.
    #[test]
    fn stack_and_fan() {
        for theme in ["dark", "light"] {
            let pal = Palette::of(theme);
            let mut cards: Vec<Card> = [Kind::GridOff, Kind::Low, Kind::GridOn]
                .map(|k| Card::new(&toast(k), &pal, 1.5))
                .into();
            for open in [false, true] {
                (0..60).for_each(|_| step(&mut cards, open, 0.016));
                let img = render(&cards, 1.5, open, None);
                if let Ok(dir) = std::env::var("ECOFLOW_SHOTS") {
                    img.save_png(format!("{dir}/toast_{theme}_{open}.png")).unwrap();
                }
            }
            assert!((cards[2].y - 2. * (H + GAP)).abs() < 1.);
            (0..700).for_each(|_| step(&mut cards, false, 0.016));
            assert!(cards.iter().all(|c| c.out && c.a < 0.02));
        }
    }
}
