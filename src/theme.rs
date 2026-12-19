//! Цвета темы для полоски, значка и оповещений. Палитры описаны один раз — в ui/themes.js.

const THEMES_JS: &str = include_str!("../ui/themes.js");

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const WHITE: Rgb = Rgb(255, 255, 255);
    pub const BLACK: Rgb = Rgb(0, 0, 0);

    fn hex(s: &str) -> Option<Self> {
        let n = u32::from_str_radix(s.strip_prefix('#')?, 16).ok()?;
        Some(Self((n >> 16) as u8, (n >> 8) as u8, n as u8))
    }
    pub fn mix(self, o: Rgb, t: f32) -> Self {
        let f = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
        Self(f(self.0, o.0), f(self.1, o.1), f(self.2, o.2))
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Palette {
    pub dark: bool,
    pub bg: Rgb,
    pub text: Rgb,
    pub accent: Rgb,
    pub done: Rgb,
    pub late: Rgb,
    pub warn: Rgb,
    pub recv: Rgb,
    pub p75: Rgb,
}

impl Palette {
    pub fn of(id: &str) -> Self {
        Self::find(id).or_else(|| Self::find("dark")).expect("тема dark в themes.js")
    }
    fn find(id: &str) -> Option<Self> {
        let line = THEMES_JS.lines().find(|l| l.contains(&format!("{{ id: '{id}',")))?;
        let get = |k: &str| {
            let rest = line.split_once(&format!(" {k}: '"))?.1;
            Rgb::hex(rest.split_once('\'')?.0)
        };
        Some(Self {
            dark: line.contains("dark: 1"),
            bg: get("bg")?,
            text: get("text")?,
            accent: get("accent")?,
            done: get("done")?,
            late: get("late")?,
            warn: get("warn")?,
            recv: get("recv")?,
            p75: get("p75")?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_is_readable() {
        let ids: Vec<&str> = THEMES_JS.lines().filter_map(|l| l.trim().strip_prefix("{ id: '")?.split('\'').next()).collect();
        assert_eq!(ids.len(), 19);
        for id in ids {
            assert!(Palette::find(id).is_some(), "{id}");
        }
        assert_eq!(Palette::of("нет такой"), Palette::of("dark"));
        assert!(!Palette::of("light").dark);
    }
}
