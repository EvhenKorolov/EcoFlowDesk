//! Отрисовка полоски, вид «Карточки» (вид «Плитки с графиками» — в tiles.rs): одна ячейка — один показатель. Если станций несколько, ячейка делится на строки.
//!
//! Фон и текст рисуются только при изменениях, каждый кадр двигаются лишь лёгкие блики поверх них.

mod tiles;

pub use tiles::plot;

use crate::{
    config::Look,
    paint::*,
    strip::{Cell, Fx, StripModel, MAX_ROWS},
    theme::{Palette, Rgb},
};
use std::{
    collections::HashMap,
    f32::consts::{PI, TAU},
    time::Instant,
};
use tiny_skia::{Mask, Pixmap};

const TWEEN: f32 = 0.7; // секунд на плавную смену числа
const FLASH: f32 = 3.; // секунд мигает ячейка сети при отключении и включении света

/// Запас цифр, чтобы ячейка не меняла ширину при каждом изменении.
fn min_digits(id: &str) -> usize {
    match id {
        "in" | "out" | "sun" | "vin" => 3,
        "soc" | "hz" => 2,
        _ => 1,
    }
}

/// Место ячейки; col — номер показателя, None — ячейка с именами станций.
#[derive(Clone, PartialEq)]
struct Slot {
    x: f32,
    w: f32,
    col: Option<usize>,
    icon: f32,
    lead: f32,
    left: f32,
    num: f32,
}

struct Tween {
    from: f64,
    to: f64,
    t: f32,
}

pub struct Painter {
    model: Option<StripModel>,
    pal: Palette,
    s: f32,
    h: f32,
    margin: f32,
    size: (f32, f32),
    hover: bool,
    slots: Vec<Slot>,
    bg: Option<Pixmap>,
    text: Option<Pixmap>,
    /// цвет панели задач под каждым столбцом плиток; пусто — просвечивает то, что под ними
    under: Vec<Rgb>,
    strings: Vec<(String, bool, &'static str)>,
    masks: HashMap<u32, Mask>,
    tweens: HashMap<(&'static str, String), Tween>,
    flash: HashMap<String, (f32, Rgb)>,
    /// накопленная фаза движения, чтобы смена скорости не давала скачка
    phase: HashMap<(&'static str, usize), f32>,
    start: Instant,
    last: f32,
}

impl Painter {
    pub fn new() -> Self {
        Self {
            model: None,
            pal: Palette::of("dark"),
            s: 1.,
            h: 42.,
            margin: 2.,
            size: (1., 1.),
            hover: false,
            slots: vec![],
            bg: None,
            text: None,
            under: vec![],
            strings: vec![],
            masks: HashMap::new(),
            tweens: HashMap::new(),
            flash: HashMap::new(),
            phase: HashMap::new(),
            start: Instant::now(),
            last: 0.,
        }
    }
    fn now(&self) -> f32 {
        self.start.elapsed().as_secs_f32()
    }
    pub fn rows(&self) -> usize {
        self.model.as_ref().map_or(1, |m| m.stations.len().clamp(1, MAX_ROWS))
    }
    /// Серийный номер станции в строке row.
    pub fn station(&self, row: usize) -> Option<String> {
        self.model.as_ref()?.stations.get(row).map(|s| s.sn.clone()).filter(|s| !s.is_empty())
    }
    /// Ячейка на расстоянии x от левого края: показатель, её начало и ширина. Ячейка с именами — это заряд.
    pub fn tile_at(&self, x: f32) -> Option<(&'static str, f32, f32)> {
        let m = self.model.as_ref()?;
        // промежуток относится к ячейке слева от него
        let c = self.slots.iter().rev().find(|c| c.x <= x).or(self.slots.first())?;
        let id = c.col.map_or("soc", |i| m.cols[i].id);
        (!id.is_empty()).then_some((id, c.x, c.w))
    }
    /// Номер строки на высоте y (доля высоты полоски).
    pub fn row_at(&self, y: f32) -> usize {
        let n = self.rows();
        let part = if self.tiled() { self.tiles_text(n) } else { 1. };
        ((y.max(0.) / part * n as f32) as usize).min(n - 1)
    }
    pub fn tiled(&self) -> bool {
        self.model.as_ref().is_some_and(|m| m.look == Look::Tiles)
    }
    pub fn anim(&self) -> bool {
        self.model.as_ref().is_some_and(|m| m.anim)
    }
    /// Есть ли чему двигаться. Если нет, хватит одного кадра в секунду.
    pub fn animated(&self) -> bool {
        let t = self.now();
        self.anim()
            && (self.model.iter().any(|m| m.look == Look::Cards && m.stations.iter().any(|s| s.online))
                || self.tweens.values().any(|w| t - w.t < TWEEN)
                || self.flash.values().any(|f| t - f.0 < FLASH))
    }

    /// Новые показатели и оформление; height — высота ячейки в логических пикселях.
    pub fn update(&mut self, model: StripModel, pal: Palette, scale: f32, height: f32, hover: bool) {
        let t = self.now();
        let mut keep = HashMap::new();
        for col in &model.cols {
            for (st, cell) in model.stations.iter().zip(&col.rows) {
                let key = (col.id, st.sn.clone());
                if let Some(v) = cell.v {
                    let tw = match self.tweens.remove(&key) {
                        Some(w) if model.anim && w.to == v => w,
                        Some(w) if model.anim => Tween { from: value(&w, t), to: v, t },
                        _ => Tween { from: v, to: v, t: t - TWEEN },
                    };
                    keep.insert(key, tw);
                }
                let before = self.cell(col.id, &st.sn).and_then(|c| c.grid);
                if col.id == "vin" && before.zip(cell.grid).is_some_and(|(a, b)| a != b) {
                    self.flash.insert(st.sn.clone(), (t, if cell.grid == Some(true) { pal.done } else { pal.late }));
                }
            }
        }
        self.tweens = keep;
        let same = self.s == scale && self.h == (height * scale).round() && self.hover == hover && self.pal == pal;
        let cols = |m: &StripModel| m.cols.iter().map(|c| (c.id, c.color)).collect::<Vec<_>>();
        let shape = |m: &StripModel| (m.stations.len(), m.labels, m.named, m.look, m.light, cols(m));
        let same = same && self.model.as_ref().is_some_and(|m| shape(m) == shape(&model));
        (self.pal, self.s, self.h, self.margin, self.hover) = (pal, scale, (height * scale).round(), (2. * scale).round(), hover);
        let tiles = model.look == Look::Tiles;
        let slots = if tiles { self.tiles_layout(&model) } else { self.layout(&model) };
        self.model = Some(model);
        if !same || slots != self.slots {
            self.slots = slots;
            let right = self.slots.last().map_or(1., |c| c.x + c.w);
            self.size = (right + self.px(3.), self.h + 2. * self.margin);
            self.masks.clear();
            self.text = None;
            self.bg = (!tiles).then(|| self.draw_bg());
        }
    }

    fn cell(&self, id: &str, sn: &str) -> Option<&Cell> {
        let m = self.model.as_ref()?;
        let i = m.stations.iter().position(|s| s.sn == sn)?;
        m.cols.iter().find(|c| c.id == id)?.rows.get(i)
    }
    fn px(&self, v: f32) -> f32 {
        (v * self.s).round()
    }
    fn label_px(&self, rows: usize) -> f32 {
        if rows == 1 { 10. * self.s } else { 9. * self.s }
    }
    fn val_px(&self, rows: usize, labels: bool) -> f32 {
        self.s
            * match rows {
                1 if labels => 14.5,
                1 => 15.5,
                2 => 13.,
                _ => 10.5,
            }
    }
    fn name_px(&self, rows: usize) -> f32 {
        self.s * [13., 12., 10.][rows.min(3) - 1]
    }
    fn base(&self) -> Rgb {
        if self.pal.dark { Rgb(36, 39, 48) } else { Rgb(251, 251, 253) }
    }
    fn muted(&self) -> Rgb {
        self.base().mix(self.pal.text, 0.62)
    }

    // ---------------------------------------------------------------- раскладка и фон
    fn layout(&self, m: &StripModel) -> Vec<Slot> {
        let (bold, regular) = (Font::bold(), Font::regular());
        let n = m.stations.len().clamp(1, MAX_ROWS);
        let (val, lbl) = (self.val_px(n, m.labels), self.label_px(n));
        let (pad, gap) = (self.px(9.), self.px(5.));
        let mut out: Vec<Slot> = vec![];
        let mut x = self.px(3.);
        let mut put = |s: Slot| {
            let w = s.w;
            out.push(Slot { x, ..s });
            x += w + gap;
        };
        if m.named {
            let w = m.stations.iter().map(|s| bold.width(&s.name, self.name_px(n))).fold(0., f32::max).ceil();
            put(Slot { x: 0., w: pad * 2. + self.px(14.) + w, col: None, icon: 0., lead: 0., left: pad, num: 0. });
        }
        for (i, col) in m.cols.iter().enumerate() {
            let sample = |r: &Cell| {
                let t = r.text(None);
                if r.v.is_none() { t } else { "8".repeat(min_digits(col.id).saturating_sub(t.chars().count())) + &t }
            };
            let num = col.rows.iter().map(|r| bold.width(&sample(r), val)).fold(0., f32::max).ceil();
            if col.id.is_empty() {
                // просто сообщение
                put(Slot { x: 0., w: num + pad * 2., col: Some(i), icon: 0., lead: 0., left: pad, num: pad + num });
                continue;
            }
            let label = if m.labels { regular.width(col.label, lbl).ceil() } else { 0. };
            let icon = self.px(if n > 1 && m.labels { 15. } else { 17. });
            // несколько станций: иконка с подписью слева, значения строками справа
            let lead = if n > 1 { icon.max(label) } else { icon };
            let unit = col.rows.iter().map(|r| regular.width(r.unit, val * 0.78)).fold(0., f32::max).ceil();
            let mut body = num + if unit > 0. { self.px(2.5) + unit } else { 0. };
            if n == 1 {
                body = body.max(label);
            }
            let left = pad + lead + self.px(7.);
            put(Slot { x: 0., w: left + body + pad, col: Some(i), icon, lead, left, num: left + num });
        }
        out
    }

    fn draw_bg(&self) -> Pixmap {
        let m = self.model.as_ref().unwrap();
        let (s, h, n, dark, base) = (self.s, self.h, self.rows(), self.pal.dark, self.base());
        let mut img = pixmap(self.size.0 as i32, self.size.1 as i32);
        let top = base.mix(Rgb::WHITE, if dark { 0.13 + if self.hover { 0.06 } else { 0. } } else { 0. });
        let bottom = base.mix(Rgb::BLACK, if dark { 0.22 } else if self.hover { 0.09 } else { 0.05 });
        let ink = if dark { Rgb::WHITE } else { Rgb::BLACK };
        let vertical = |a: Rgb, b: Rgb| gradient((0., 0.), (0., h), &[(0., a, 1.), (1., b, 1.)]);
        for c in &self.slots {
            let w = c.w;
            let col = c.col.map(|i| &m.cols[i]);
            let color = col.and_then(|c| c.color);
            let mut cell = pixmap(w as i32, h as i32);
            fill(&mut cell, 0., 0., w, h, &vertical(top, bottom));
            if let Some(k) = color {
                blob(&mut cell, (11. * s, h / 2.), 38. * s, k, if dark { 0.24 } else { 0.15 }); // подсветка под иконкой
            }
            for i in 1..n {
                let line = base.mix(self.pal.text, 0.16);
                fill(&mut cell, c.left, (h * i as f32 / n as f32).round(), w - self.px(9.) - c.left, (s * 0.8).round().max(1.), &solid(line, 1.));
            }
            clip_round(&mut cell, 9. * s);
            let rim = vertical(base.mix(ink, if dark { 0.30 } else { 0.12 }), base.mix(ink, 0.10));
            stroke_round(&mut cell, 0., 0., w, h, 9. * s, s, &rim);
            if let (Some(k), Some(col)) = (color, col) {
                let ink = if dark { k.mix(Rgb::WHITE, 0.12) } else { k };
                let (mut x, mut y) = (self.px(9.), ((h - c.icon) / 2.).floor());
                if n > 1 && m.labels {
                    y = ((h - c.icon - 12. * s) / 2.).floor();
                    Font::regular().draw(&mut cell, col.label, self.label_px(n), x + c.lead / 2., y + c.icon + 7. * s, 0.5, self.muted(), 1.);
                    x += ((c.lead - c.icon) / 2.).floor();
                }
                icon(&mut cell, col.id, x, y, c.icon, ink);
            }
            draw(&mut img, &cell, c.x as i32, self.margin as i32, 1.);
        }
        img
    }

    // ---------------------------------------------------------------- текст
    /// Середина строки; последняя чуть выше, чтобы цифры не касались линии у нижнего края.
    fn row_y(&self, i: usize) -> f32 {
        let n = self.rows();
        let lift = if n > 1 && i == n - 1 { self.px(2.) } else { 0. };
        self.margin + self.h * (i as f32 + 0.5) / n as f32 - lift
    }

    fn value(&self, id: &'static str, sn: &str, t: f32) -> Option<f64> {
        self.tweens.get(&(id, sn.to_string())).map(|w| value(w, t))
    }

    fn draw_text(&mut self, t: f32) {
        let m = self.model.as_ref().unwrap();
        let n = self.rows();
        let mut strings = Vec::with_capacity(self.slots.len() * n);
        for c in &self.slots {
            for (i, st) in m.stations.iter().take(n).enumerate() {
                strings.push(match c.col.map(|k| &m.cols[k]) {
                    None => (st.name.clone(), st.online, ""),
                    Some(col) => {
                        let r = &col.rows[i];
                        (r.text(self.value(col.id, &st.sn, t)), !r.dim, r.unit)
                    }
                });
            }
        }
        if self.text.is_some() && strings == self.strings {
            return;
        }
        let mut img = pixmap(self.size.0 as i32, self.size.1 as i32);
        let (bold, regular, full, dim, val) = (Font::bold(), Font::regular(), self.pal.text, self.muted(), self.val_px(n, m.labels));
        let mut it = strings.iter();
        for c in &self.slots {
            let label = c.col.map(|k| m.cols[k].label).filter(|l| n == 1 && m.labels && !l.is_empty());
            for i in 0..n {
                let (txt, on, unit) = it.next().unwrap();
                let (ink, mut cy) = (if *on { full } else { dim }, self.row_y(i));
                if c.col.is_none() {
                    bold.draw(&mut img, txt, self.name_px(n), c.x + self.px(23.), cy, 0., ink, 1.);
                    continue;
                }
                let mut x = c.x + c.num;
                if let Some(l) = label {
                    regular.draw(&mut img, l, self.label_px(n), c.x + c.left, self.margin + self.h * 0.27, 0., dim, 1.);
                    cy = self.margin + self.h * 0.66;
                    x = c.x + c.left + bold.width(txt, val);
                }
                bold.draw(&mut img, txt, val, x, cy, 1., ink, 1.);
                regular.draw(&mut img, unit, val * 0.78, x + self.px(2.5), cy + (0.8 * self.s).round(), 0., dim, 1.);
            }
        }
        (self.text, self.strings) = (Some(img), strings);
    }

    // ---------------------------------------------------------------- эффекты
    pub fn frame(&mut self) -> Pixmap {
        self.frame_at(self.now())
    }

    fn frame_at(&mut self, t: f32) -> Pixmap {
        if self.model.is_none() {
            return pixmap(1, 1);
        }
        let dt = (t - self.last).clamp(0., 0.2);
        self.last = t;
        if self.tiled() {
            return self.tiles_frame(t);
        }
        self.draw_text(t);
        let mut img = self.bg.clone().unwrap();
        for k in 0..self.slots.len() {
            let c = self.slots[k].clone();
            let mut fx = None;
            for i in 0..self.rows() {
                if c.col.is_none() {
                    self.dot(&mut img, c.x + self.px(14.), self.row_y(i), i, t);
                } else {
                    self.row_fx(&mut fx, &c, i, t, dt);
                }
            }
            if let Some(mut fx) = fx {
                let (w, h, r) = (c.w as u32, self.h as u32, 9. * self.s);
                let mask = self.masks.entry(w).or_insert_with(|| {
                    let mut p = pixmap(w as i32, h as i32);
                    fill_round(&mut p, 0., 0., w as f32, h as f32, r, &solid(Rgb::WHITE, 1.));
                    Mask::from_pixmap(p.as_ref(), tiny_skia::MaskType::Alpha)
                });
                fx.apply_mask(mask);
                draw(&mut img, &fx, c.x as i32, self.margin as i32, 1.);
            }
        }
        draw(&mut img, self.text.as_ref().unwrap(), 0, 0, 1.);
        img
    }

    fn advance(&mut self, key: (&'static str, usize), speed: f32, dt: f32) -> f32 {
        let p = self.phase.entry(key).or_insert(0.);
        *p = (*p + speed * dt).fract();
        *p
    }

    fn row_fx(&mut self, fx: &mut Option<Pixmap>, c: &Slot, i: usize, t: f32, dt: f32) {
        let m = self.model.as_ref().unwrap();
        let col = &m.cols[c.col.unwrap()];
        let (id, r, sn, anim) = (col.id, col.rows[i].clone(), m.stations[i].sn.clone(), m.anim);
        let Some(color) = r.color.or(col.color) else { return };
        let flash = self.flash.get(&sn).filter(|f| id == "vin" && t - f.0 < FLASH).copied();
        if r.fx == Fx::None && flash.is_none() {
            return;
        }
        let p = fx.get_or_insert_with(|| pixmap(c.w as i32, self.h as i32));
        let (s, h, n) = (self.s, self.h, self.rows());
        let one = n == 1;
        // одна станция: эффект во всю ячейку; несколько: под строкой только тонкая линия, цифры остаются чистыми
        let x0 = if one { 0. } else { c.left - self.px(4.) };
        let y0 = (h * i as f32 / n as f32).round();
        let (w, rh) = (c.w - x0, (h * (i + 1) as f32 / n as f32).round() - y0);
        let th = (if one { 2. } else { 1.6 } * s).round().max(2.);
        let (lx, lw) = if one { (0., w) } else { (c.left, c.w - self.px(9.) - c.left) };
        let ly = match () {
            _ if one => h - th,
            _ if i < n - 1 => (h * (i + 1) as f32 / n as f32).round() - (th / 2.).floor(),
            _ => h - th - s.round().max(1.),
        };
        let bright = color.mix(Rgb::WHITE, 0.45);
        let key = (id, i);
        match r.fx {
            Fx::Fill => {
                // заливка и яркая полоса снизу на долю заряда
                let q = (self.value(id, &sn, t).unwrap_or(0.) / 100.).clamp(0., 1.) as f32;
                let fw = (lw * q).max(1.);
                fill(p, lx, ly, lw, th, &solid(color, 0.25));
                fill(p, lx, ly, fw, th, &solid(color, 0.92));
                if one {
                    fill(p, 0., 0., fw, h - th, &solid(color, 0.17));
                }
                if anim && r.dir != 0 {
                    // блик: вправо при зарядке, влево при разрядке
                    let gw = if one { 54. } else { 34. } * s;
                    let a = self.advance(key, 0.42, dt);
                    let a = if r.dir > 0 { a } else { 1. - a };
                    let gx = lx + a * (fw + gw) - gw;
                    if one {
                        light(p, (0., fw), gx, 0., gw, h - th, bright, 0.3);
                    }
                    light(p, (lx, lx + fw), gx, ly, gw, th, bright, 1.);
                }
            }
            Fx::Flow(watts) => {
                // огоньки вдоль нижнего края: больше ватт — быстрее
                let k = [(0., 0.), (0.12, 0.27), (0.88, 0.27), (1., 0.)].map(|(q, a)| (q, color, a));
                fill(p, lx, ly, lw, th, &gradient((lx, 0.), (lx + lw, 0.), &k));
                if anim {
                    let gw = if one { 46. } else { 34. } * s;
                    let a = self.advance(key, (0.25 + watts as f32 / 900.).min(1.3f32), dt);
                    for q in [0., 0.5] {
                        let gx = lx + (a + q).fract() * (lw + gw) - gw;
                        if one {
                            blob(p, (gx + gw / 2., h), gw * 0.55, color, 0.3);
                        }
                        light(p, (lx, lx + lw), gx, ly, gw, th, bright, 1.);
                    }
                }
            }
            Fx::Wave(waves) => {
                let period = w / f32::from(waves);
                let off = if anim { self.advance(key, 0.55, dt) } else { 0. };
                let e = 14. * s; // слева синусоида плавно проявляется, без резкого среза
                let paint = gradient((x0, 0.), (x0 + e, 0.), &[(0., color, 0.), (1., color, 0.3)]);
                let steps = (w / (1.2 * s)).ceil() as i32;
                let pts = (0..=steps).map(|k| {
                    let x = k as f32 * w / steps as f32;
                    (x0 + x, y0 + rh / 2. - rh * 0.3 * ((x / period - off) * TAU).sin())
                });
                polyline(p, pts, 1.5 * s, &paint);
            }
            Fx::None => {}
        }
        if let Some((at, color)) = flash {
            let q = t - at;
            let a = 0.59 * (1. - q / FLASH) * (0.55 + 0.45 * (q * TAU * 1.4).cos());
            fill(p, x0, y0, w, rh, &solid(color, a));
        }
    }

    fn dot(&self, img: &mut Pixmap, x: f32, y: f32, i: usize, t: f32) {
        let on = self.model.as_ref().unwrap().stations[i].online;
        let color = if on { self.pal.done } else { self.muted() };
        let r = if self.rows() < 3 { 3.6 } else { 2.8 } * self.s;
        if on && self.anim() {
            let p = (t / 2.2).fract(); // расходящееся кольцо
            circle(img, x, y, r * (1. + 1.5 * p), &solid(color, 0.43 * (1. - p)));
        }
        circle(img, x, y, r, &solid(color, 1.));
    }
}

fn value(w: &Tween, t: f32) -> f64 {
    let p = ((t - w.t) / TWEEN).clamp(0., 1.);
    if p >= 1. { w.to } else { w.from + (w.to - w.from) * f64::from(1. - (1. - p).powi(3)) }
}

/// Пятно света шириной gw, обрезанное границами clip.
#[allow(clippy::too_many_arguments)]
fn light(p: &mut Pixmap, clip: (f32, f32), gx: f32, y: f32, gw: f32, h: f32, c: Rgb, a: f32) {
    let (x0, x1) = (gx.max(clip.0), (gx + gw).min(clip.1));
    if x1 > x0 {
        let k = [(0., 0.), (0.25, 0.3), (0.5, 1.), (0.75, 0.3), (1., 0.)].map(|(q, k)| (q, c, a * k));
        fill(p, x0, y, x1 - x0, h, &gradient((gx, 0.), (gx + gw, 0.), &k));
    }
}

/// Иконки в поле 16×16.
pub fn icon(p: &mut Pixmap, kind: &str, x: f32, y: f32, size: f32, c: Rgb) {
    let k = size / 16.;
    let ink = solid(c, 1.);
    let w = 1.6 * k;
    let at = |(a, b): (f32, f32)| (x + a * k, y + b * k);
    let map = |pts: &[(f32, f32)]| pts.iter().map(|q| at(*q)).collect::<Vec<_>>();
    match kind {
        "soc" | "low" | "full" => {
            let a = at((1., 4.));
            stroke_round(p, a.0, a.1, 12.4 * k, 8. * k, 2. * k, w, &ink);
            let a = at((14., 6.4));
            fill_round(p, a.0, a.1, 1.4 * k, 3.2 * k, 0.5 * k, &ink);
            let a = at((3.4, 6.3));
            let len = match kind {
                "low" => 1.8,
                "full" => 7.6,
                _ => 5.2,
            };
            fill_round(p, a.0, a.1, len * k, 3.4 * k, 0.5 * k, &ink);
        }
        "in" | "out" => {
            let (tip, tail, s) = if kind == "in" { (10., 1.5, -1.) } else { (2., 10.5, 1.) };
            polyline(p, map(&[(8., tail), (8., tip)]), w, &ink);
            polyline(p, map(&[(4.4, tip + s * 3.6), (8., tip), (11.6, tip + s * 3.6)]), w, &ink);
            polyline(p, map(&[(2., 10.5), (2., 14.), (14., 14.), (14., 10.5)]), w, &ink);
        }
        "vin" => polygon(p, &map(&[(9.4, 0.8), (3.4, 9.2), (7.2, 9.2), (6.2, 15.2), (12.6, 6.4), (8.7, 6.4)]), &ink),
        "hz" => polyline(p, (0..29).map(|i| at((1. + i as f32 * 0.5, 8. - 5. * (i as f32 / 28. * TAU).sin()))), w, &ink),
        "sun" => {
            let a = at((8., 8.));
            circle(p, a.0, a.1, 3.2 * k, &ink);
            for i in 0..8 {
                let (s, c) = (i as f32 * PI / 4.).sin_cos();
                polyline(p, map(&[(8. + 5.2 * c, 8. + 5.2 * s), (8. + 7. * c, 8. + 7. * s)]), w, &ink);
            }
        }
        "eta" => {
            let a = at((8., 8.));
            ring(p, a.0, a.1, 5.9 * k, w, &ink);
            polyline(p, map(&[(8., 4.6), (8., 8.4), (10.6, 9.9)]), w, &ink);
        }
        "temp" => {
            let a = at((5.8, 1.));
            stroke_round(p, a.0, a.1, 4.4 * k, 10. * k, 2.2 * k, w, &ink);
            let a = at((8., 11.8));
            circle(p, a.0, a.1, 3.7 * k, &ink);
        }
        "vout" => {
            let a = at((8., 8.));
            ring(p, a.0, a.1, 6. * k, w, &ink);
            for q in [5.5, 10.5] {
                let a = at((q, 8.));
                circle(p, a.0, a.1, 1.2 * k, &ink);
            }
        }
        "usb" => {
            polyline(p, map(&[(8., 1.6), (8., 13.)]), w, &ink);
            polyline(p, map(&[(3.6, 6.), (3.6, 8.2), (8., 10.8)]), w, &ink);
            polyline(p, map(&[(12.4, 4.6), (12.4, 6.6), (8., 9.2)]), w, &ink);
            polygon(p, &map(&[(8., 0.4), (10.2, 3.6), (5.8, 3.6)]), &ink);
            for (q, r) in [((8., 13.6), 1.9), ((3.6, 5.6), 1.4), ((12.4, 4.4), 1.4)] {
                let a = at(q);
                circle(p, a.0, a.1, r * k, &ink);
            }
        }
        "car" => {
            // гнездо прикуривателя: кольцо с контактом
            let a = at((8., 8.));
            ring(p, a.0, a.1, 6. * k, w, &ink);
            circle(p, a.0, a.1, 2. * k, &ink);
        }
        "window" => {
            let a = at((1.4, 2.4));
            stroke_round(p, a.0, a.1, 13.2 * k, 11.2 * k, 2.4 * k, 1.3 * k, &ink);
            polyline(p, map(&[(2., 6.), (14., 6.)]), 1.3 * k, &ink);
        }
        "gear" => {
            let a = at((8., 8.));
            ring(p, a.0, a.1, 4.4 * k, 1.5 * k, &ink);
            for i in 0..8 {
                let (s, c) = (i as f32 * PI / 4.).sin_cos();
                polyline(p, map(&[(8. + 5.4 * c, 8. + 5.4 * s), (8. + 6.6 * c, 8. + 6.6 * s)]), 1.7 * k, &ink);
            }
        }
        "amp" => polyline(p, map(&[(1.5, 8.), (4.5, 8.), (6.4, 3.), (9.4, 13.), (11.4, 8.), (14.5, 8.)]), w, &ink),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config, demo::Demo, strip};

    fn painter(items: &[&str], stations: usize, labels: bool, theme: &str) -> Painter {
        let d = Demo::new().snapshots();
        let cfg = config::Strip { items: items.iter().map(|s| s.to_string()).collect(), labels, ..Default::default() };
        let pal = Palette::of(theme);
        let mut p = Painter::new();
        p.update(strip::model(&d[..stations], Some(&d[0].sn), &cfg, &pal), pal, 1.5, 42., false);
        p
    }

    /// Рисует все виды ячеек; с ECOFLOW_SHOTS=папка сохраняет картинки для просмотра.
    #[test]
    fn frames() {
        let all = ["soc", "in", "out", "vin", "hz", "sun", "eta", "temp", "vout", "amp"];
        for (i, (n, labels, theme)) in [(1, true, "dark"), (2, true, "dark"), (1, false, "light"), (2, false, "sand")].into_iter().enumerate() {
            let mut p = painter(&all, n, labels, theme);
            let mut img = p.frame_at(0.1);
            for k in 1..8 {
                img = p.frame_at(0.1 + k as f32 * 0.1);
            }
            assert!(img.width() > 400 && img.height() == 69);
            if let Ok(dir) = std::env::var("ECOFLOW_SHOTS") {
                img.save_png(format!("{dir}/strip{i}.png")).unwrap();
            }
        }
    }
}
