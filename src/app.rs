//! Состояние программы: настройки, станции, история. Им пользуются окно, полоска, трей и оповещения.

use crate::{
    cloud::{Account, Cloud, Conn, Device, Snapshot},
    config::{self, Config, Look},
    demo::{self, Demo},
    history::{History, Point, POINTS, STEP},
    now, panel,
    strip::{self, StripModel},
    theme::Palette,
    toast::{Kind, Toast},
    update,
    view::{self, fmt_dur, Mode, View},
    win, Cmd, Flat,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    collections::HashMap,
    fs,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

const HIDDEN_PASSWORD: &str = "••••••••";

enum Source {
    None,
    Cloud(Arc<Cloud>),
    Demo(Demo),
}

pub struct App {
    pub demo: bool,
    cfg: Mutex<Config>,
    source: Mutex<Source>,
    hist: Mutex<HashMap<String, History>>,
    send: Box<dyn Fn(Cmd) + Send + Sync>,
}

/// Станция в файле last.json: последние значения и история видны сразу при запуске.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Cached {
    sn: String,
    name: String,
    shared: bool,
    t: f64,
    data: Flat,
    history: Vec<Point>,
}

impl App {
    pub fn new(demo: bool, send: impl Fn(Cmd) + Send + Sync + 'static) -> Arc<Self> {
        let app = Arc::new(Self {
            demo,
            cfg: Mutex::new(Config::load()),
            source: Mutex::new(Source::None),
            hist: Mutex::default(),
            send: Box::new(send),
        });
        app.connect();
        let a = app.clone();
        thread::spawn(move || a.watch());
        app
    }

    /// Копия настроек: наружу не выходит блокировка, на которой потоки могли бы застрять.
    pub fn cfg(&self) -> Config {
        self.cfg.lock().unwrap().clone()
    }
    pub fn edit(&self, f: impl FnOnce(&mut Config)) {
        let mut c = self.cfg.lock().unwrap();
        f(&mut c);
        if !self.demo {
            c.save();
        }
    }
    pub fn send(&self, c: Cmd) {
        (self.send)(c)
    }
    pub fn palette(&self) -> Palette {
        Palette::of(&self.cfg().theme)
    }

    // ---------------------------------------------------------------- станции
    fn connect(&self) {
        let c = self.cfg();
        let mut src = self.source.lock().unwrap();
        if let Source::Cloud(old) = &*src {
            old.stop();
        }
        *src = if self.demo {
            let mut h = self.hist.lock().unwrap();
            let d = Demo::new();
            for s in d.snapshots() {
                h.entry(s.sn.clone()).or_default().load(demo::history(&s.sn, now(), win::local_hour()));
            }
            Source::Demo(d)
        } else if c.email.is_empty() || c.password.is_empty() || c.sn.is_empty() {
            Source::None
        } else {
            // данные другого аккаунта не нужны
            let cached = self.load_cache();
            let cached = if cached.iter().any(|d| d.sn == c.sn) { cached } else { vec![] };
            let host = if c.api_host.is_empty() { "api.ecoflow.com".into() } else { c.api_host };
            Source::Cloud(Cloud::start(Account { email: c.email, password: c.password, sn: c.sn, host }, cached))
        };
    }

    pub fn snapshots(&self) -> Vec<Snapshot> {
        match &*self.source.lock().unwrap() {
            Source::None => vec![],
            Source::Cloud(c) => c.snapshots(),
            Source::Demo(d) => d.snapshots(),
        }
    }
    /// Основная станция: за ней следят трей и оповещения.
    fn main(&self) -> Option<Snapshot> {
        self.snapshots().into_iter().next()
    }

    fn load_cache(&self) -> Vec<Device> {
        let Ok(raw) = fs::read(config::dir().join("last.json")) else { return vec![] };
        let Ok(v) = serde_json::from_slice::<Value>(&raw) else { return vec![] };
        let list: Vec<(String, Value)> = match v["devices"].as_object() {
            Some(m) => m.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            None => vec![(v["sn"].as_str().unwrap_or_default().into(), v)], // формат до 1.3: одна станция
        };
        let cutoff = (now() - POINTS as f64 * STEP) as i64;
        let mut hist = self.hist.lock().unwrap();
        hist.clear();
        list.into_iter()
            .filter(|(sn, _)| !sn.is_empty())
            .filter_map(|(sn, v)| {
                let c: Cached = serde_json::from_value(v).ok()?;
                hist.entry(sn.clone()).or_default().load(c.history.into_iter().filter(|p| p.t >= cutoff));
                Some(Device::new(&sn, &c.name, c.shared, c.data, c.t))
            })
            .collect()
    }

    pub fn save_cache(&self) {
        if self.demo {
            return;
        }
        let out: HashMap<String, Cached> = {
            let snaps = self.snapshots();
            let h = self.hist.lock().unwrap();
            let pts = |sn: &str| h.get(sn).map(|h| h.points.iter().cloned().collect()).unwrap_or_default();
            snaps
                .into_iter()
                .map(|s| {
                    let history = pts(&s.sn);
                    (s.sn.clone(), Cached { history, sn: s.sn, name: s.name, shared: s.shared, t: s.last_update, data: s.data })
                })
                .collect()
        };
        if out.values().all(|d| d.data.is_empty()) {
            return;
        }
        if let Err(e) = config::write_atomic(&config::dir().join("last.json"), &serde_json::to_vec(&json!({"devices": out})).unwrap()) {
            log::error!("история не сохранена: {e}");
        }
    }

    // ---------------------------------------------------------------- фоновая работа
    /// История раз в 5 секунд, значок и оповещения — раз в секунду.
    fn watch(&self) {
        let (mut last_save, mut last_hist) = (now(), 0.);
        let mut alerts = Alerts::default();
        loop {
            thread::sleep(Duration::from_secs(1));
            let t = now();
            if t - last_save > 60. {
                last_save = t;
                self.save_cache();
            }
            let snaps = self.snapshots();
            if t - last_hist >= 5. {
                last_hist = t;
                for s in snaps.iter().filter(|s| s.status == Conn::Online) {
                    if let Some(v) = view::build(&s.data, &s.sn, &s.name) {
                        self.hist.lock().unwrap().entry(s.sn.clone()).or_default().add(v, t);
                    }
                }
            }
            self.send(Cmd::Tray);
            if let Some(s) = snaps.first().filter(|s| s.status == Conn::Online && !self.demo) {
                if let Some(v) = view::build(&s.data, &s.sn, &s.name) {
                    for a in alerts.check(&s.sn, &v, t) {
                        self.notify(a);
                    }
                }
            } else {
                alerts.pending = None;
            }
        }
    }

    fn notify(&self, a: Alert) {
        let n = self.cfg().notify;
        let wanted = match a.kind {
            Kind::GridOn | Kind::GridOff => n.grid,
            Kind::Low => n.low,
            Kind::Full => n.full,
        };
        if wanted {
            crate::toast::show(a.toast(), n.sound);
        }
    }

    /// Пример оповещения из настроек.
    fn test_notify(&self, kind: &str) {
        let v = self.main().and_then(|s| view::build(&s.data, &s.sn, &s.name)).unwrap_or_default();
        let kind = match kind {
            "on" => Kind::GridOn,
            "low" => Kind::Low,
            "full" => Kind::Full,
            _ => Kind::GridOff,
        };
        crate::toast::show(Alert { kind, was: Some(2. * 3600. + 17. * 60.), view: v }.toast(), self.cfg().notify.sound);
    }

    // ---------------------------------------------------------------- трей и полоска
    /// (заряд, на связи, подсказка)
    pub fn tray(&self) -> (Option<f64>, bool, String) {
        let Some(s) = self.main() else { return (None, false, "EcoFlow Desk — не настроено".into()) };
        let Some(v) = view::build(&s.data, &s.sn, &s.name) else { return (None, false, "EcoFlow Desk — подключение…".into()) };
        let online = s.status == Conn::Online;
        let mode = match v.mode {
            Mode::Charging => "заряжается",
            Mode::Discharging => "разряжается",
            Mode::Full => "заряжена",
            Mode::Idle if v.grid_v().is_some() && v.w_out > 2. => "питание от сети",
            Mode::Idle => "ожидание",
        };
        let name: String = s.name.chars().take(24).collect();
        let grid = match (v.grid_v(), v.ac_in.hz) {
            (Some(u), Some(hz)) => format!("сеть {u:.0} В, {hz:.0} Гц"),
            (Some(u), None) => format!("сеть {u:.0} В"),
            _ => "сети нет".into(),
        };
        let text = format!(
            "{name}{}\n{}\nвход {:.0} Вт, выход {:.0} Вт\n{grid}",
            v.soc.map(|x| format!(": {x:.0}%")).unwrap_or_default(),
            if online { mode } else { "нет связи" },
            v.w_in,
            v.w_out
        );
        (v.soc, online, text)
    }

    /// Станции на полоске в порядке списка; если ничего не выбрано — основная.
    fn strip_stations(&self) -> Vec<Snapshot> {
        let want = self.cfg().strip.devices;
        let mut all = self.snapshots();
        let picked: Vec<_> = all.iter().filter(|s| want.contains(&s.sn)).take(strip::MAX_ROWS).cloned().collect();
        if picked.is_empty() {
            all.truncate(1);
            return all;
        }
        picked
    }

    pub fn strip_model(&self) -> StripModel {
        let main = self.main().map(|s| s.sn);
        let mut m = strip::model(&self.strip_stations(), main.as_deref(), &self.cfg().strip, &self.palette());
        if m.look == Look::Tiles {
            m.light = win::taskbar_light();
            strip::add_charts(&mut m, now(), |sn| self.recent(sn));
        }
        m
    }

    /// Содержимое панели над плиткой; None — станции или данных нет.
    pub fn panel(&self, sn: &str, id: &str) -> Option<panel::Content> {
        let s = self.snapshots().into_iter().find(|s| s.sn == sn)?;
        let v = view::build(&s.data, &s.sn, &s.name)?;
        let (pal, pts) = (self.palette(), self.recent(&s.sn));
        let chart = strip::history_chart(id, &v, &pts, now(), &pal);
        panel::content(id, strip::short_name(&s.name), s.status == Conn::Online, &v, chart, &pal)
    }

    /// Последние точки истории для графиков полоски и панели.
    fn recent(&self, sn: &str) -> Vec<Point> {
        let hist = self.hist.lock().unwrap();
        hist.get(sn).map(|h| h.points.iter().rev().take(strip::CHART_POINTS).rev().cloned().collect()).unwrap_or_default()
    }

    /// Открывает окно на станции sn.
    pub fn open_station(&self, sn: &str) {
        if !sn.is_empty() {
            self.select(sn);
        }
        self.send(Cmd::Show { settings: false });
    }

    /// Щелчок по полоске открывает окно на той станции, по строке которой щёлкнули.
    pub fn open_row(&self, row: usize) {
        let st = self.strip_stations();
        let main = self.main().map(|s| s.sn);
        if st.len() > 1 || st.first().map(|s| &s.sn) != main.as_ref() {
            if let Some(s) = st.get(row.min(st.len().saturating_sub(1))) {
                self.select(&s.sn);
            }
        }
        self.send(Cmd::Show { settings: false });
    }

    fn select(&self, sn: &str) {
        let main = self.main().map(|s| s.sn);
        self.edit(|c| c.device = if Some(sn) == main.as_deref() { String::new() } else { sn.into() });
    }

    // ---------------------------------------------------------------- запросы страницы
    pub fn call(&self, method: &str, arg: Value) -> Value {
        match method {
            "get_state" => return self.state(),
            "get_history" => {
                let sn = self.selected(&self.snapshots()).map(|s| s.sn.clone()).unwrap_or_default();
                return json!(self.hist.lock().unwrap().get(&sn).map(|h| &h.points));
            }
            "get_config" => {
                let mut v = serde_json::to_value(self.cfg()).unwrap();
                v["autostart"] = json!(win::autostart_enabled());
                v["version"] = json!(env!("CARGO_PKG_VERSION"));
                if !self.cfg().password.is_empty() {
                    v["password"] = json!(HIDDEN_PASSWORD);
                }
                return v;
            }
            "save_settings" => self.save_settings(&arg),
            "save_prefs" => self.save_prefs(&arg),
            "select_device" => self.select(arg.as_str().unwrap_or_default()),
            "update_state" => return update::state(),
            "update" => match arg.as_str().unwrap_or_default() {
                "restart" => self.send(Cmd::Restart),
                what => update::ask(what),
            },
            "test_notify" => self.test_notify(arg.as_str().unwrap_or_default()),
            "set_on_top" => {
                let on = arg.as_bool().unwrap_or(false);
                self.edit(|c| c.on_top = on);
                self.send(Cmd::OnTop);
                return json!(on);
            }
            "set_compact" => {
                let on = arg.as_bool().unwrap_or(false);
                self.edit(|c| c.compact = on);
                self.send(Cmd::Compact);
                return json!(on);
            }
            "minimize" => self.send(if self.cfg().close_to_tray { Cmd::Hide } else { Cmd::Minimize }),
            "close" => self.send(if self.cfg().close_to_tray { Cmd::Hide } else { Cmd::Quit }),
            "drag" => self.send(Cmd::Drag),
            "resize" => self.send(Cmd::Resize(arg.as_str().unwrap_or_default().into())),
            _ => return Value::Null,
        }
        json!(true)
    }

    /// Станция, открытая в окне. Если доступ к ней отозван — основная.
    fn selected<'a>(&self, snaps: &'a [Snapshot]) -> Option<&'a Snapshot> {
        let want = self.cfg().device;
        snaps.iter().find(|s| s.sn == want).or(snaps.first())
    }

    fn state(&self) -> Value {
        let snaps = self.snapshots();
        let Some(s) = self.selected(&snaps) else { return json!({"configured": false, "status": "setup", "demo": self.demo}) };
        let devices: Vec<Value> = snaps
            .iter()
            .map(|d| {
                let soc = view::build(&d.data, &d.sn, &d.name).and_then(|v| v.soc).or(d.soc);
                json!({"sn": d.sn, "name": d.name, "shared": d.shared, "soc": soc, "status": d.status.id()})
            })
            .collect();
        let rev = self.hist.lock().unwrap().get(&s.sn).map_or(0, |h| h.rev);
        json!({
            "configured": true, "demo": self.demo, "status": s.status.id(), "error": s.error,
            "age": (s.last_update > 0.).then(|| now() - s.last_update),
            "view": view::build(&s.data, &s.sn, &s.name), "hist_rev": format!("{}:{rev}", s.sn),
            "sn": s.sn, "name": s.name, "shared": s.shared, "devices": devices,
        })
    }

    fn save_settings(&self, form: &Value) {
        self.save_cache();
        self.edit(|c| {
            for (k, slot) in [("email", &mut c.email), ("sn", &mut c.sn), ("api_host", &mut c.api_host)] {
                if let Some(v) = form[k].as_str() {
                    *slot = v.trim().into();
                }
            }
            if let Some(p) = form["password"].as_str().filter(|p| !p.is_empty() && *p != HIDDEN_PASSWORD) {
                c.password = p.into();
            }
            c.device.clear();
        });
        self.connect();
    }

    fn save_prefs(&self, prefs: &Value) {
        const ALLOWED: [&str; 10] = ["auto_update", "collapsed", "order", "notify", "range", "theme", "show", "close_to_tray", "start_hidden", "strip"];
        let Some(p) = prefs.as_object() else { return };
        let patch: Map<String, Value> = p.iter().filter(|(k, _)| ALLOWED.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
        let reset = prefs["strip"]["reset_pos"].as_bool() == Some(true);
        self.edit(|c| {
            *c = config::merge(c, &patch);
            if reset {
                (c.strip.offset, c.strip.monitor) = (None, None);
            }
        });
        if let Some(on) = prefs["autostart"].as_bool() {
            win::set_autostart(on);
        }
        strip::refresh();
        self.send(Cmd::Tray);
    }
}

// ---------------------------------------------------------------- о чём сообщать
struct Alert {
    kind: Kind,
    was: Option<f64>,
    view: View,
}

impl Alert {
    fn toast(&self) -> Toast {
        let v = &self.view;
        let soc = v.soc.map(|s| ("Заряд".into(), format!("{s:.0} %")));
        let left = v.soc.zip(v.capacity_wh).filter(|_| v.w_out > 5.).map(|(s, cap)| {
            let floor = v.limits.min_soc.unwrap_or(0.);
            fmt_dur((s - floor).max(0.) / 100. * cap / v.w_out * 3600.)
        });
        let load = Some(("Нагрузка".into(), format!("{:.0} Вт", v.w_out)));
        let hold = left.map(|t| ("Хватит на".into(), t));
        let (title, body, chips): (&str, String, Vec<Option<(String, String)>>) = match self.kind {
            Kind::GridOn => (
                "Свет появился",
                self.was.map_or("Станция снова питается от сети".into(), |w| format!("Сети не было {}", fmt_dur(w))),
                vec![
                    soc,
                    v.grid_v().map(|u| ("Сеть".into(), format!("{u:.0} В"))),
                    v.ac_in.hz.map(|h| ("Частота".into(), format!("{h:.0} Гц"))),
                    (v.mode == Mode::Charging).then(|| ("Зарядка".into(), "идёт".into())),
                ],
            ),
            Kind::GridOff => {
                let was = self.was.filter(|w| *w < 7. * 86400.).map(|w| format!(" · сеть была {}", fmt_dur(w))).unwrap_or_default();
                ("Свет отключили", format!("Станция перешла на батарею{was}"), vec![soc, hold, load])
            }
            Kind::Low => ("Батарея садится", "Подключите станцию к сети или уменьшите нагрузку".into(), vec![soc, hold, load]),
            Kind::Full => ("Станция заряжена", "Батарея набрала заданный заряд".into(), vec![soc, load]),
        };
        Toast { kind: self.kind, title: title.into(), body, chips: chips.into_iter().flatten().collect() }
    }
}

/// Замечает переходы: сеть пропала или появилась, батарея садится, батарея заряжена.
#[derive(Default)]
struct Alerts {
    sn: String,
    grid: Option<bool>,
    since: f64,
    pending: Option<f64>,
    low: bool,
    full: Option<bool>,
}

impl Alerts {
    fn check(&mut self, sn: &str, v: &View, t: f64) -> Vec<Alert> {
        if self.sn != sn {
            *self = Self { sn: sn.into(), ..Default::default() };
        }
        let mut out = vec![];
        let grid = v.grid_v().is_some();
        match self.grid {
            None => (self.grid, self.since) = (Some(grid), t),
            Some(g) if g == grid => self.pending = None,
            // ждём 5 секунд, чтобы не сообщать о коротком скачке
            Some(_) => match self.pending {
                None => self.pending = Some(t),
                Some(p) if t - p >= 5. => {
                    let was = Some(t - self.since);
                    (self.grid, self.since, self.pending) = (Some(grid), t, None);
                    out.push(Alert { kind: if grid { Kind::GridOn } else { Kind::GridOff }, was, view: v.clone() });
                }
                _ => {}
            },
        }
        if let Some(soc) = v.soc {
            let on_battery = v.mode == Mode::Discharging;
            if soc < 20. && on_battery && !self.low {
                self.low = true;
                out.push(Alert { kind: Kind::Low, was: None, view: v.clone() });
            } else if soc > 25. {
                self.low = false;
            }
            let full = v.mode == Mode::Full;
            if full && self.full == Some(false) {
                out.push(Alert { kind: Kind::Full, was: None, view: v.clone() });
            }
            // заряд чуть просел и набрался снова — не повод сообщать второй раз
            if full || self.full.is_none() || soc < v.limits.max_soc.unwrap_or(100.) - 5. {
                self.full = Some(full);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::Port;

    fn v(grid: f64, soc: f64, mode: Mode) -> View {
        View { soc: Some(soc), mode, w_out: 100., capacity_wh: Some(1024.), ac_in: Port { v: Some(grid), ..Default::default() }, ..Default::default() }
    }
    fn kinds(a: Vec<Alert>) -> Vec<Kind> {
        a.into_iter().map(|a| a.kind).collect()
    }

    #[test]
    fn alerts() {
        let mut a = Alerts::default();
        assert!(a.check("x", &v(220., 90., Mode::Charging), 0.).is_empty());
        assert!(a.check("x", &v(0., 90., Mode::Discharging), 10.).is_empty());
        assert!(a.check("x", &v(220., 90., Mode::Charging), 12.).is_empty()); // скачок
        a.check("x", &v(0., 90., Mode::Discharging), 20.);
        assert_eq!(kinds(a.check("x", &v(0., 90., Mode::Discharging), 25.)), [Kind::GridOff]);
        assert_eq!(kinds(a.check("x", &v(0., 19.5, Mode::Discharging), 30.)), [Kind::Low]);
        assert!(a.check("x", &v(0., 19., Mode::Discharging), 40.).is_empty());
        a.check("x", &v(220., 30., Mode::Charging), 50.);
        assert_eq!(kinds(a.check("x", &v(220., 99.9, Mode::Full), 55.)), [Kind::GridOn, Kind::Full]);
        assert!(a.check("x", &v(220., 99., Mode::Charging), 60.).is_empty());
        assert!(a.check("x", &v(220., 100., Mode::Full), 65.).is_empty());
    }
}
