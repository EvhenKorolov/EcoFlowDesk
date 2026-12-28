//! Вид «Диспетчер задач»: плитки сливаются с панелью задач, подпись слева, значение справа, внизу график.
//!
//! Если станций несколько, числа стоят строками, а линии всех станций — на общем графике под ними.
//! Чёрточка слева от числа показывает, какая линия его: первая станция — цвет подписи, другие светлее.

use super::*;
use crate::strip::Chart;

const RADIUS: f32 = 4.;

impl Painter {
    /// Цвет текста: плитки прозрачные, поэтому решает панель задач, а не тема программы.
    fn tile_ink(&self) -> Rgb {
        if self.model.as_ref().is_some_and(|m| m.light) { Rgb(26, 26, 26) } else { Rgb::WHITE }
    }
    /// Цвет показателя, заметный на панели задач.
    fn tile_color(&self, c: Rgb) -> Rgb {
        match (self.model.as_ref().is_some_and(|m| m.light), self.pal.dark) {
            (false, true) => c.mix(Rgb::WHITE, 0.15),
            (false, false) => c.mix(Rgb::WHITE, 0.4),
            (true, _) => c.mix(Rgb::BLACK, 0.35),
        }
    }
    fn tile_px(&self, rows: usize) -> (f32, f32) {
        let (value, label) = [(14., 12.), (12., 11.5), (10., 9.5)][rows.min(3) - 1];
        (value * self.s, label * self.s)
    }

    /// Доля высоты под строками чисел, ниже — график. На низкой панели задач нескольким станциям график не помещается.
    pub(super) fn tiles_text(&self, rows: usize) -> f32 {
        match rows {
            1 => 0.5,
            _ if self.h < 36. * self.s => 1.,
            2 => 0.66,
            _ => 0.78,
        }
    }
    /// Цвет линии станции номер i.
    fn line_color(&self, c: Rgb, i: usize) -> Rgb {
        self.tile_color(c).mix(self.tile_ink(), [0., 0.6, 0.9][i.min(2)])
    }

    pub(super) fn tiles_layout(&self, m: &StripModel) -> Vec<Slot> {
        let (bold, regular) = (Font::bold(), Font::regular());
        let n = m.stations.len().clamp(1, MAX_ROWS);
        let (val, lbl) = self.tile_px(n);
        let (pad, gap) = (self.px(9.), self.px(7.));
        let mut x = self.px(3.);
        let mut out = vec![];
        let mut put = |w: f32, col, num| {
            out.push(Slot { x, w, col, icon: 0., lead: 0., left: pad, num });
            x += w + gap;
        };
        if m.named {
            let w = m.stations.iter().map(|s| bold.width(&s.name, lbl)).fold(0., f32::max).ceil();
            put(pad * 2. + self.px(12.) + w, None, 0.);
        }
        for (i, col) in m.cols.iter().enumerate() {
            let sample = |r: &Cell| {
                let t = r.text(None);
                if r.v.is_none() { t } else { "8".repeat(min_digits(col.id).saturating_sub(t.chars().count())) + &t }
            };
            let num = col.rows.iter().map(|r| bold.width(&sample(r), val)).fold(0., f32::max).ceil();
            let unit = col.rows.iter().map(|r| regular.width(r.unit, val * 0.9)).fold(0., f32::max).ceil();
            let label = if m.labels && !col.label.is_empty() { regular.width(col.label, lbl).ceil() + self.px(10.) } else { 0. };
            let body = label + num + if unit > 0. { self.px(3.) + unit } else { 0. };
            // узкой плитке не хватит места на график
            let w = if col.id.is_empty() { body } else { body.max(self.px(58.)) } + pad * 2.;
            put(w, Some(i), w - pad);
        }
        out
    }

    /// Плитка на расстоянии x от левого края: показатель, её начало и ширина. Плитка с именами — это заряд.
    pub fn tile_at(&self, x: f32) -> Option<(&'static str, f32, f32)> {
        let m = self.model.as_ref().filter(|_| self.tiled())?;
        // промежуток относится к плитке слева от него
        let c = self.slots.iter().rev().find(|c| c.x <= x).or(self.slots.first())?;
        let id = c.col.map_or("soc", |i| m.cols[i].id);
        (!id.is_empty()).then_some((id, c.x, c.w))
    }

    /// Новый цвет панели задач под плитками, сглаженный вдоль неё. Возвращает, изменился ли он.
    pub fn set_under(&mut self, row: &[Rgb]) -> bool {
        const R: usize = 24;
        let sums = row.iter().scan([0u32; 3], |s, c| {
            (s[0], s[1], s[2]) = (s[0] + u32::from(c.0), s[1] + u32::from(c.1), s[2] + u32::from(c.2));
            Some(*s)
        });
        let sums: Vec<[u32; 3]> = std::iter::once([0; 3]).chain(sums).collect();
        let under: Vec<Rgb> = (0..row.len())
            .map(|i| {
                let (a, b) = (i.saturating_sub(R), (i + R + 1).min(row.len()));
                let avg = |k: usize| ((sums[b][k] - sums[a][k]) / (b - a) as u32) as u8;
                Rgb(avg(0), avg(1), avg(2))
            })
            .collect();
        let changed = under != self.under;
        self.under = under;
        changed
    }

    pub(super) fn tiles_frame(&self, t: f32) -> Pixmap {
        let m = self.model.as_ref().unwrap();
        let (n, h, s, ink) = (self.rows(), self.h, self.s, self.tile_ink());
        let (val, lbl) = self.tile_px(n);
        let (bold, regular) = (Font::bold(), Font::regular());
        let part = self.tiles_text(n);
        let mut img = pixmap(self.size.0 as i32, self.size.1 as i32);
        if let Some(end) = self.under.last() {
            for x in 0..img.width() as usize {
                let c = self.under.get(x).unwrap_or(end);
                fill(&mut img, x as f32, self.margin, 1., h, &solid(*c, 1.));
            }
        }
        for c in &self.slots {
            let mut p = pixmap(c.w as i32, h as i32);
            fill(&mut p, 0., 0., c.w, h, &solid(ink, if self.hover { 0.14 } else { 0.08 }));
            let col = c.col.map(|k| &m.cols[k]);
            // садится батарея — желтеет или краснеет, как у диспетчера при нагрузке
            let alert = |r: &Cell| r.color.filter(|k| *k != self.pal.done).map(|k| self.tile_color(k));
            if let Some((rows, k)) = col.filter(|_| part < 1.).and_then(|c| Some((&c.rows, c.color?))) {
                let top = (h * part).round();
                // первая станция поверх остальных
                for (i, r) in rows.iter().take(n).enumerate().rev() {
                    let color = alert(r).filter(|_| n == 1).unwrap_or(self.line_color(k, i));
                    plot(&mut p, &r.chart, (0., top, c.w, h - s.round() - top), s, color, if i == 0 { 0.27 } else { 0. });
                }
            }
            for (i, st) in m.stations.iter().take(n).enumerate() {
                let (y0, y1) = (h * part * i as f32 / n as f32, h * part * (i + 1) as f32 / n as f32);
                // над строками небольшой отступ от края плитки
                let cy = (y0 + y1) / 2. + if part < 1. { h * if n == 1 { 0.04 } else { 0.03 } } else { 0. };
                let Some(col) = col else {
                    let color = if st.online { self.tile_color(self.pal.done) } else { ink };
                    circle(&mut p, c.left + 3. * s, cy, 3. * s, &solid(color, if st.online { 1. } else { 0.4 }));
                    bold.draw(&mut p, &st.name, lbl, c.left + self.px(12.), cy, 0., ink, if st.online { 1. } else { 0.55 });
                    continue;
                };
                let Some(cell) = col.rows.get(i) else { continue };
                if let Some((at, k)) = self.flash.get(&st.sn).filter(|f| col.id == "vin" && t - f.0 < FLASH) {
                    let q = t - at;
                    let (y0, y1) = if n == 1 { (0., h) } else { (y0, y1) };
                    fill(&mut p, 0., y0, c.w, y1 - y0, &solid(*k, 0.5 * (1. - q / FLASH) * (0.55 + 0.45 * (q * TAU * 1.4).cos())));
                }
                if let Some(k) = col.color.filter(|_| m.labels) {
                    if i == 0 {
                        regular.draw(&mut p, col.label, lbl, c.left, cy, 0., self.tile_color(k), 1.);
                    } else if part < 1. && !cell.chart.parts.is_empty() {
                        fill_round(&mut p, c.left, cy, 9. * s, 1.5 * s, s, &solid(self.line_color(k, i), 1.));
                    }
                }
                let (color, a) = if cell.dim { (ink, 0.55) } else { (alert(cell).unwrap_or(ink), 1.) };
                let mut x = c.num;
                if !cell.unit.is_empty() {
                    regular.draw(&mut p, cell.unit, val * 0.9, x, cy, 1., color, 0.7);
                    x -= regular.width(cell.unit, val * 0.9) + self.px(3.);
                }
                bold.draw(&mut p, &cell.text(self.value(col.id, &st.sn, t)), val, x, cy, 1., color, a);
            }
            clip_round(&mut p, RADIUS * s);
            draw(&mut img, &p, c.x as i32, self.margin as i32, 1.);
        }
        img
    }
}

/// График в прямоугольнике (x, y, ширина, высота): линия и площадь под ней с непрозрачностью area_a.
pub fn plot(p: &mut Pixmap, c: &Chart, (x, y, w, h): (f32, f32, f32, f32), s: f32, color: Rgb, area_a: f32) {
    let line = 1.2 * s;
    let at = |v: f32| y + line / 2. + (h - line) * (1. - v);
    for part in &c.parts {
        let pts: Vec<_> = part.iter().map(|q| (x + q.0 * w, at(q.1))).collect();
        let (first, last) = (pts[0].0, pts[pts.len() - 1].0);
        let floor = if c.zero > 0. { at(c.zero) } else { y + h };
        let mut area = pts.clone();
        area.extend([(last, floor), (first, floor)]);
        polygon(p, &area, &solid(color, area_a));
        polyline(p, pts, line, &solid(color, 1.));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config, demo, strip};

    fn painter(items: &[&str], stations: usize, light: bool, theme: &str, height: f32) -> Painter {
        let d = demo::Demo::new().snapshots();
        let cfg = config::Strip { items: items.iter().map(|s| s.to_string()).collect(), look: Look::Tiles, ..Default::default() };
        let (pal, now) = (Palette::of(theme), crate::now());
        let mut m = strip::model(&d[..stations], Some(&d[0].sn), &cfg, &pal);
        m.light = light;
        strip::add_charts(&mut m, now, |sn| demo::history(sn, now, 15.8)); // в 16:00 в демо гаснет свет
        let mut p = Painter::new();
        p.update(m, pal, 1.5, height, false);
        p
    }

    /// С ECOFLOW_SHOTS=папка сохраняет картинки на фоне, похожем на панель задач.
    #[test]
    fn frames() {
        let all = ["soc", "in", "out", "vin", "hz", "sun", "eta", "temp", "vout", "amp"];
        let (dark, light) = (Rgb(107, 71, 61), Rgb(226, 232, 240));
        for (i, (n, bar, theme, height)) in [(1, dark, "ios", 42.), (2, dark, "ios", 42.), (1, light, "light", 42.), (2, light, "ios", 28.)].into_iter().enumerate() {
            let mut p = painter(&all, n, bar == light, theme, height);
            let img = p.frame_at(1.);
            assert!(img.width() > 400 && img.height() == (height * 1.5) as u32 + 6);
            // фон плитки просвечивает, промежутки между плитками пустые
            let alpha = |x: f32| img.pixel(x as u32, 8).unwrap().alpha();
            assert!((1..80).contains(&alpha(p.slots[0].x + 6.)));
            assert_eq!(alpha(p.slots[1].x - 4.), 0);
            if let Ok(dir) = std::env::var("ECOFLOW_SHOTS") {
                let mut on_bar = pixmap(img.width() as i32, img.height() as i32);
                on_bar.fill(rgba(bar, 1.));
                draw(&mut on_bar, &img, 0, 0, 1.);
                on_bar.save_png(format!("{dir}/tiles{i}.png")).unwrap();
            }
        }
    }

    #[test]
    fn taskbar_color_hides_what_is_below() {
        let mut p = painter(&["soc", "in"], 1, false, "ios", 42.);
        let w = p.frame_at(1.).width() as usize;
        assert!(p.set_under(&vec![Rgb(107, 71, 61); w - 5])); // полоска успела стать шире — хватает и этого
        assert!(!p.set_under(&vec![Rgb(107, 71, 61); w - 5]));
        let img = p.frame_at(1.);
        let px = |x: u32, y: u32| img.pixel(x, y).unwrap();
        for x in 0..w as u32 {
            assert_eq!((px(x, 0).alpha(), px(x, 30).alpha()), (0, 255)); // край над плитками пустой: по нему берётся цвет
        }
        let gap = px(p.slots[1].x as u32 - 4, 30);
        assert_eq!((gap.red(), gap.green(), gap.blue()), (107, 71, 61));
        assert!(p.set_under(&[]));
        assert_eq!(p.frame_at(1.).pixel(p.slots[1].x as u32 - 4, 30).unwrap().alpha(), 0);
    }

    #[test]
    fn clicks_hit_the_row_with_the_number() {
        let rows = |height| {
            let p = painter(&["soc"], 2, false, "ios", height);
            [0.1, 0.3, 0.4, 0.55, 0.95, 1.].map(|y| p.row_at(y))
        };
        assert_eq!(rows(42.), [0, 0, 1, 1, 1, 1]); // график под строками относится к последней
        assert_eq!(rows(28.), [0, 0, 0, 1, 1, 1]);
        let mut p = painter(&["out", "in"], 2, false, "ios", 42.);
        let at = |p: &Painter, i: usize| p.tile_at(p.slots[i].x + 2.).map(|t| t.0);
        assert_eq!([at(&p, 0), at(&p, 1), at(&p, 2), p.tile_at(-5.).map(|t| t.0)], [Some("soc"), Some("out"), Some("in"), Some("soc")]);
        p.model.as_mut().unwrap().look = Look::Cards;
        assert_eq!(at(&p, 1), None); // карточки сразу открывают окно
    }

    #[test]
    fn nothing_moves_when_values_stand_still() {
        let p = painter(&["soc", "in"], 2, false, "ios", 42.);
        assert!(!p.animated());
    }
}
