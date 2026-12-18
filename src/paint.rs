//! Рисование полоски, оповещений и значка: фигуры tiny-skia и текст шрифтами Windows.

use crate::theme::Rgb;
use ab_glyph::{Font as _, FontVec, GlyphId, PxScale, ScaleFont};
use std::sync::OnceLock;
use tiny_skia::*;

pub fn rgba(c: Rgb, a: f32) -> Color {
    Color::from_rgba(f32::from(c.0) / 255., f32::from(c.1) / 255., f32::from(c.2) / 255., a.clamp(0., 1.)).unwrap()
}
pub fn solid(c: Rgb, a: f32) -> Paint<'static> {
    Paint { shader: Shader::SolidColor(rgba(c, a)), anti_alias: true, ..Default::default() }
}
pub fn pixmap(w: i32, h: i32) -> Pixmap {
    Pixmap::new(w.max(1) as u32, h.max(1) as u32).unwrap()
}
fn xywh(x: f32, y: f32, w: f32, h: f32) -> Option<Rect> {
    Rect::from_xywh(x, y, w, h).filter(|r| r.width() > 0. && r.height() > 0.)
}

/// Градиент между двумя точками.
pub fn gradient(from: (f32, f32), to: (f32, f32), stops: &[(f32, Rgb, f32)]) -> Paint<'static> {
    let g: Vec<_> = stops.iter().map(|(p, c, a)| GradientStop::new(*p, rgba(*c, *a))).collect();
    let shader = LinearGradient::new(from.into(), to.into(), g, SpreadMode::Pad, Transform::identity());
    Paint { shader: shader.unwrap_or(Shader::SolidColor(rgba(stops[0].1, stops[0].2))), anti_alias: true, ..Default::default() }
}

/// Мягкое пятно: в центре цвет с прозрачностью a, к радиусу r сходит на нет.
pub fn blob(p: &mut Pixmap, (cx, cy): (f32, f32), r: f32, c: Rgb, a: f32) {
    let stops = [(0., 1.), (0.35, 0.62), (0.7, 0.16), (1., 0.)].map(|(q, k)| GradientStop::new(q, rgba(c, a * k))).to_vec();
    let s = RadialGradient::new((cx, cy).into(), 0., (cx, cy).into(), r, stops, SpreadMode::Pad, Transform::identity());
    if let (Some(shader), Some(rc)) = (s, xywh(cx - r, cy - r, r * 2., r * 2.)) {
        p.fill_rect(rc, &Paint { shader, ..Default::default() }, Transform::identity(), None);
    }
}

pub fn fill(p: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, paint: &Paint) {
    if let Some(r) = xywh(x, y, w, h) {
        p.fill_rect(r, paint, Transform::identity(), None);
    }
}

pub fn round_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    xywh(x, y, w, h)?;
    let r = r.min(w / 2.).min(h / 2.).max(0.);
    let k = r * 0.5523;
    let mut b = PathBuilder::new();
    b.move_to(x + r, y);
    b.line_to(x + w - r, y);
    b.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    b.line_to(x + w, y + h - r);
    b.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    b.line_to(x + r, y + h);
    b.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    b.line_to(x, y + r);
    b.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    b.close();
    b.finish()
}
pub fn fill_round(p: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, paint: &Paint) {
    if let Some(path) = round_rect(x, y, w, h, r) {
        p.fill_path(&path, paint, FillRule::Winding, Transform::identity(), None);
    }
}
/// Рамка толщиной s внутри прямоугольника.
pub fn stroke_round(p: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, s: f32, paint: &Paint) {
    if let Some(path) = round_rect(x + s / 2., y + s / 2., w - s, h - s, r - s / 2.) {
        p.stroke_path(&path, paint, &Stroke { width: s, ..Default::default() }, Transform::identity(), None);
    }
}
pub fn circle(p: &mut Pixmap, x: f32, y: f32, r: f32, paint: &Paint) {
    if let Some(path) = PathBuilder::from_circle(x, y, r) {
        p.fill_path(&path, paint, FillRule::Winding, Transform::identity(), None);
    }
}
pub fn ring(p: &mut Pixmap, x: f32, y: f32, r: f32, w: f32, paint: &Paint) {
    if let Some(path) = PathBuilder::from_circle(x, y, r) {
        p.stroke_path(&path, paint, &Stroke { width: w, ..Default::default() }, Transform::identity(), None);
    }
}
pub fn polyline(p: &mut Pixmap, pts: impl IntoIterator<Item = (f32, f32)>, w: f32, paint: &Paint) {
    let mut b = PathBuilder::new();
    for (i, (x, y)) in pts.into_iter().enumerate() {
        if i == 0 { b.move_to(x, y) } else { b.line_to(x, y) }
    }
    if let Some(path) = b.finish() {
        let s = Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        p.stroke_path(&path, paint, &s, Transform::identity(), None);
    }
}
pub fn polygon(p: &mut Pixmap, pts: &[(f32, f32)], paint: &Paint) {
    let mut b = PathBuilder::new();
    b.move_to(pts[0].0, pts[0].1);
    pts[1..].iter().for_each(|q| b.line_to(q.0, q.1));
    b.close();
    if let Some(path) = b.finish() {
        p.fill_path(&path, paint, FillRule::Winding, Transform::identity(), None);
    }
}
/// Дуга от верхней точки по часовой стрелке на долю q окружности.
pub fn arc(p: &mut Pixmap, x: f32, y: f32, r: f32, q: f32, w: f32, paint: &Paint) {
    let n = (q.clamp(0., 1.) * 72.).ceil().max(1.) as i32;
    let pt = |i: i32| {
        let a = (i as f32 / n as f32 * q - 0.25) * std::f32::consts::TAU;
        (x + r * a.cos(), y + r * a.sin())
    };
    let mut b = PathBuilder::new();
    b.move_to(pt(0).0, pt(0).1);
    (1..=n).for_each(|i| b.line_to(pt(i).0, pt(i).1));
    if let Some(path) = b.finish() {
        p.stroke_path(&path, paint, &Stroke { width: w, ..Default::default() }, Transform::identity(), None);
    }
}

/// Картинка поверх картинки с общей непрозрачностью; координаты могут выходить за край.
pub fn draw(p: &mut Pixmap, src: &Pixmap, x: i32, y: i32, alpha: f32) {
    let paint = PixmapPaint { opacity: alpha.clamp(0., 1.), ..Default::default() };
    p.draw_pixmap(x, y, src.as_ref(), &paint, Transform::identity(), None);
}
/// То же с уменьшением и дробным сдвигом.
pub fn draw_scaled(p: &mut Pixmap, src: &Pixmap, x: f32, y: f32, k: f32, alpha: f32) {
    let paint = PixmapPaint { opacity: alpha.clamp(0., 1.), quality: FilterQuality::Bilinear, ..Default::default() };
    p.draw_pixmap(0, 0, src.as_ref(), &paint, Transform::from_row(k, 0., 0., k, x, y), None);
}

/// Обрезает картинку скруглённым прямоугольником во весь её размер.
pub fn clip_round(p: &mut Pixmap, r: f32) {
    let mut m = Mask::new(p.width(), p.height()).unwrap();
    if let Some(path) = round_rect(0., 0., p.width() as f32, p.height() as f32, r) {
        m.fill_path(&path, FillRule::Winding, true, Transform::identity());
    }
    p.apply_mask(&m);
}

/// Размытие: три прохода усреднением дают почти гауссово.
pub fn blur(p: &mut Pixmap, radius: usize) {
    if radius == 0 {
        return;
    }
    let (w, h) = (p.width() as usize, p.height() as usize);
    let mut line = vec![0u32; w.max(h)];
    let data = p.data_mut();
    for _ in 0..3 {
        for ch in 0..4 {
            for (count, len, step, stride) in [(h, w, 4, w * 4), (w, h, w * 4, 4)] {
                for j in 0..count {
                    let at = |i: usize| j * stride + i * step + ch;
                    (0..len).for_each(|i| line[i] = u32::from(data[at(i)]));
                    let mut sum: u32 = line[..radius.min(len)].iter().sum();
                    for i in 0..len {
                        if i + radius < len {
                            sum += line[i + radius];
                        }
                        if i > radius {
                            sum -= line[i - radius - 1];
                        }
                        data[at(i)] = (sum / (2 * radius as u32 + 1)) as u8;
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------- текст
pub struct Font(FontVec);

impl Font {
    fn load(names: &[&str]) -> Self {
        let dir = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into())).join("Fonts");
        names
            .iter()
            .find_map(|n| FontVec::try_from_vec(std::fs::read(dir.join(n)).ok()?).ok())
            .map(Font)
            .expect("в Windows нет ни Segoe UI, ни Arial")
    }
    pub fn regular() -> &'static Font {
        static F: OnceLock<Font> = OnceLock::new();
        F.get_or_init(|| Font::load(&["segoeui.ttf", "arial.ttf"]))
    }
    pub fn bold() -> &'static Font {
        static F: OnceLock<Font> = OnceLock::new();
        F.get_or_init(|| Font::load(&["seguisb.ttf", "segoeuib.ttf", "arialbd.ttf", "segoeui.ttf"]))
    }

    /// Размер задаётся кеглем, как в CSS, а не высотой строки.
    fn scale(&self, px: f32) -> PxScale {
        PxScale::from(px * self.0.height_unscaled() / self.0.units_per_em().unwrap_or(1000.))
    }
    fn layout(&self, text: &str, px: f32, mut each: impl FnMut(GlyphId, f32)) -> f32 {
        let f = self.0.as_scaled(self.scale(px));
        let (mut x, mut prev) = (0., None);
        for c in text.chars() {
            let g = f.glyph_id(c);
            if let Some(p) = prev {
                x += f.kern(p, g);
            }
            each(g, x);
            x += f.h_advance(g);
            prev = Some(g);
        }
        x
    }
    pub fn width(&self, text: &str, px: f32) -> f32 {
        self.layout(text, px, |_, _| ())
    }
    /// Текст с серединой строки на высоте cy; align: 0 — слева от x, 0.5 — по центру, 1 — справа.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, p: &mut Pixmap, text: &str, px: f32, x: f32, cy: f32, align: f32, c: Rgb, a: f32) {
        let scale = self.scale(px);
        let f = self.0.as_scaled(scale);
        let base = (cy + (f.ascent() + f.descent()) / 2.).round();
        let x0 = x - if align > 0. { self.width(text, px) * align } else { 0. };
        let (w, h) = (p.width() as i32, p.height() as i32);
        self.layout(text, px, |g, dx| {
            let glyph = g.with_scale_and_position(scale, ab_glyph::point(x0 + dx, base));
            let Some(o) = self.0.outline_glyph(glyph) else { return };
            let b = o.px_bounds();
            let data = p.data_mut();
            o.draw(|gx, gy, cov| {
                let (px, py) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if cov <= 0. || px < 0 || py < 0 || px >= w || py >= h {
                    return;
                }
                let k = cov.min(1.) * a;
                let d = &mut data[((py * w + px) * 4) as usize..][..4];
                for (d, s) in d.iter_mut().zip([c.0, c.1, c.2, 255]) {
                    *d = (f32::from(s) * k + f32::from(*d) * (1. - k)).round() as u8;
                }
            });
        });
    }
    /// Обрезает строку многоточием, чтобы она поместилась в max пикселей.
    pub fn ellipsis(&self, text: &str, px: f32, max: f32) -> String {
        if self.width(text, px) <= max {
            return text.into();
        }
        let mut s = text.to_string();
        while s.pop().is_some() {
            let t = format!("{}…", s.trim_end_matches([' ', '·']));
            if self.width(&t, px) <= max {
                return t;
            }
        }
        String::new()
    }
}

/// Число с запятой и пробелами между тысячами: 1 024,5
pub fn num(v: f64, d: usize) -> String {
    let s = format!("{:.d$}", v.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    if !frac.is_empty() {
        out = format!("{out},{frac}");
    }
    if v < 0. && out.chars().any(|c| ('1'..='9').contains(&c)) { format!("−{out}") } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!([num(1234567., 0), num(999.96, 1), num(-0.04, 1), num(-1.25, 1), num(0., 0)], ["1 234 567", "1 000,0", "0,0", "−1,2", "0"]);
    }

    #[test]
    fn text_and_blur_stay_in_bounds() {
        let mut p = pixmap(40, 12);
        Font::bold().draw(&mut p, "ЩЖ 8888", 22., -5., 3., 0., Rgb::WHITE, 1.);
        Font::bold().draw(&mut p, "", 22., 0., 0., 1., Rgb::WHITE, 1.);
        for r in [0, 1, 5, 30] {
            blur(&mut p, r);
        }
        assert!(p.data().chunks(4).all(|c| c[..3].iter().all(|x| *x <= c[3].saturating_add(1))));
        let f = Font::regular();
        assert!(f.width(&f.ellipsis("Станция перешла на батарею · сеть была", 12., 100.), 12.) <= 100.);
    }
}
