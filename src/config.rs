//! Настройки в %APPDATA%\EcoFlowDesk\config.json. Формат тот же, что у версии на Python.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

/// Вид полоски на панели задач.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    /// плотные карточки с иконками и анимацией
    #[default]
    Cards,
    /// плитки в цвет панели задач с графиком, как у диспетчера задач
    Tiles,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Strip {
    pub enabled: bool,
    pub look: Look,
    pub items: Vec<String>,
    pub labels: bool,
    /// отступ правого края от правого края панели задач, логические px; None — у часов
    pub offset: Option<f64>,
    pub monitor: Option<String>,
    pub locked: bool,
    pub anim: bool,
    /// SN станций на полоске; пусто — основная
    pub devices: Vec<String>,
}
impl Default for Strip {
    fn default() -> Self {
        Self {
            enabled: true,
            look: Look::default(),
            items: ["soc", "in", "out", "vin"].map(String::from).into(),
            labels: true,
            offset: None,
            monitor: None,
            locked: false,
            anim: true,
            devices: vec![],
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Notify {
    pub grid: bool,
    pub sound: bool,
    pub low: bool,
    pub full: bool,
}
impl Default for Notify {
    fn default() -> Self {
        Self { grid: true, sound: true, low: true, full: false }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub email: String,
    pub password: String,
    pub sn: String,
    pub api_host: String,
    /// SN станции, открытой в окне; пусто — основная
    pub device: String,
    pub on_top: bool,
    pub compact: bool,
    pub x: Option<i32>,
    pub y: Option<i32>,
    /// размер окна, логические px
    pub w: Option<f64>,
    pub h: Option<f64>,
    pub theme: String,
    /// поколение внешнего вида; 27 — стиль iOS
    pub look: u32,
    pub show: BTreeMap<String, bool>,
    pub collapsed: BTreeMap<String, bool>,
    pub range: u32,
    pub order: Vec<String>,
    pub notify: Notify,
    pub close_to_tray: bool,
    pub start_hidden: bool,
    /// ставить новые версии с GitHub без вопросов
    pub auto_update: bool,
    pub strip: Strip,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            email: String::new(),
            password: String::new(),
            sn: String::new(),
            api_host: "api.ecoflow.com".into(),
            device: String::new(),
            on_top: false,
            compact: false,
            x: None,
            y: None,
            w: None,
            h: None,
            theme: "ios".into(),
            look: LOOK,
            show: BTreeMap::new(),
            collapsed: BTreeMap::new(),
            range: 6,
            order: vec![],
            notify: Notify::default(),
            close_to_tray: true,
            start_hidden: false,
            auto_update: true,
            strip: Strip::default(),
        }
    }
}

const LOOK: u32 = 27;

/// Настройки версий до 2.2: один раз включаем тему iOS той же яркости, прежние темы остаются в списке.
fn modernize(c: &mut Config, saved: &Map<String, Value>) {
    if !saved.is_empty() && !saved.contains_key("look") {
        let light = ["light", "cloud", "sand", "mint", "lavender"].contains(&c.theme.as_str());
        c.theme = if light { "ios-light" } else { "ios" }.into();
    }
}

pub fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("EcoFlowDesk")
}

/// Запись через временный файл: обрыв питания не оставит половину настроек.
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(d) = path.parent() {
        fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, data)?;
    fs::rename(tmp, path)
}

/// Накладывает изменения по одному полю: испорченное значение пропускается, остальные настройки не теряются.
pub fn merge(cfg: &Config, patch: &Map<String, Value>) -> Config {
    let mut cur = serde_json::to_value(cfg).unwrap();
    for (k, v) in patch {
        match v {
            Value::Object(sub) if k == "strip" || k == "notify" => {
                for (sk, sv) in sub {
                    try_set(&mut cur, &[k, sk], sv);
                }
            }
            _ => try_set(&mut cur, &[k], v),
        }
    }
    serde_json::from_value(cur).unwrap()
}

fn try_set(cur: &mut Value, path: &[&str], v: &Value) {
    let mut next = cur.clone();
    let slot = path.iter().fold(&mut next, |n, k| &mut n[*k]);
    *slot = v.clone();
    if serde_json::from_value::<Config>(next.clone()).is_ok() {
        *cur = next;
    }
}

impl Config {
    pub fn load() -> Self {
        let saved = fs::read(dir().join("config.json")).ok().and_then(|b| serde_json::from_slice::<Map<String, Value>>(&b).ok()).unwrap_or_default();
        let mut c = merge(&Config::default(), &saved);
        modernize(&mut c, &saved);
        if c.sn.is_empty() {
            c = merge(&c, &env_settings());
        }
        c
    }
    pub fn save(&self) {
        if let Err(e) = write_atomic(&dir().join("config.json"), &serde_json::to_vec_pretty(self).unwrap()) {
            log::error!("настройки не сохранены: {e}");
        }
    }
}

const ENV: [(&str, &str); 4] =
    [("DEVICE_SN", "sn"), ("ECOFLOW_USERNAME", "email"), ("ECOFLOW_PASSWORD", "password"), ("ECOFLOW_API_HOST", "api_host")];

/// .env рядом с exe (как у ecoflow_exporter) или переменные окружения.
fn env_settings() -> Map<String, Value> {
    let exe = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join(".env")));
    let text = exe.into_iter().chain([PathBuf::from(".env")]).find_map(|p| fs::read_to_string(p).ok());
    let mut out = parse_env(&text.unwrap_or_default());
    for (env, key) in ENV {
        if let Some(v) = std::env::var(env).ok().filter(|v| !v.is_empty()) {
            out.insert(key.into(), json!(v));
        }
    }
    out
}

fn parse_env(text: &str) -> Map<String, Value> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let (k, v) = l.split_once('=')?;
            let key = ENV.iter().find(|x| x.0 == k.trim())?.1;
            Some((key.to_string(), json!(v.trim().trim_matches(['"', '\'']))))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_and_broken_settings() {
        let m: Map<String, Value> = serde_json::from_str(
            r#"{"email":"a@b","x":104,"y":null,"range":"abc","theme":"sand","unknown":1,
            "strip":{"right":null,"y":null,"items":["soc","hz"],"labels":5,"look":"нет такого","offset":12.5},"notify":{"grid":false}}"#,
        )
        .unwrap();
        let c = merge(&Config::default(), &m);
        assert_eq!((c.email.as_str(), c.x, c.y, c.range, c.theme.as_str()), ("a@b", Some(104), None, 6, "sand"));
        assert_eq!((c.strip.items.len(), c.strip.labels, c.strip.offset, c.strip.enabled), (2, true, Some(12.5), true));
        assert_eq!((c.notify.grid, c.notify.sound), (false, true));
        assert_eq!(c.strip.look, Look::Cards);
        let m: Map<String, Value> = serde_json::from_str(r#"{"strip":{"look":"tiles"}}"#).unwrap();
        assert_eq!(merge(&c, &m).strip.look, Look::Tiles);
    }

    #[test]
    fn ios_theme_is_switched_on_once() {
        let theme = |json: &str| {
            let m: Map<String, Value> = serde_json::from_str(json).unwrap();
            let mut c = merge(&Config::default(), &m);
            modernize(&mut c, &m);
            c.theme
        };
        assert_eq!(theme(r#"{"theme":"cosmos","charge":"orb"}"#), "ios");
        assert_eq!(theme(r#"{"theme":"mint"}"#), "ios-light");
        assert_eq!(theme(r#"{"theme":"cosmos","look":27}"#), "cosmos");
    }

    #[test]
    fn env_file() {
        let m = parse_env("# x\nDEVICE_SN = \"R1\"\nOTHER=2\nECOFLOW_PASSWORD='a=b'\n");
        assert_eq!((m["sn"].as_str(), m["password"].as_str(), m.len()), (Some("R1"), Some("a=b"), 2));
    }
}
