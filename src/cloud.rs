//! Облако EcoFlow: свои станции аккаунта и те, к которым открыли доступ.
//!
//! Вход в API приложения EcoFlow, MQTT-сертификат, подписка и запрос «пришли всё». Станция отправляет
//! данные в облако, только пока её об этом просят: запрос latestQuotas в .../thing/property/get (его же
//! шлёт приложение на телефоне) возвращает полный набор в get_reply и будит поток обновлений в
//! /app/device/property/<sn>.

use crate::{now, proto, Flat};
use base64::Engine;
use rumqttc::{Client, Event, MqttOptions, Packet, QoS, TlsConfiguration, Transport};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
    thread,
    time::Duration,
};

const UA: &str = "EcoFlow/5.1.0 (Android; 10)";
const ONLINE_TIMEOUT: f64 = 90.; // секунд без данных — станция не на связи
const QUOTA_INTERVAL: f64 = 30.; // между полными запросами, пока данные идут
const WAKE_INTERVAL: f64 = 5.; // и пока станция молчит
const QUIET_AFTER: f64 = 15.;
const LIST_INTERVAL: f64 = 120.; // обновление списка станций

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Conn {
    Connecting,
    Online,
    Offline,
    Error,
}
impl Conn {
    pub fn id(self) -> &'static str {
        match self {
            Conn::Connecting => "connecting",
            Conn::Online => "online",
            Conn::Offline => "offline",
            Conn::Error => "error",
        }
    }
}

/// Одна станция: последние значения и состояние связи.
#[derive(Clone, Debug)]
pub struct Device {
    pub sn: String,
    pub name: String,
    pub shared: bool,
    pub data: Flat,
    pub last_update: f64,
    /// заряд из списка станций, пока данных нет
    pub soc: Option<f64>,
    live: bool,           // данные приходили в этом запуске
    listed: Option<bool>, // отметка «на связи» из списка станций
    cloud_offline: bool,  // облако ответило, что станция не подключена
    next_request: f64,
    born: f64,
}

impl Device {
    pub fn new(sn: &str, name: &str, shared: bool, data: Flat, last_update: f64) -> Self {
        Self {
            sn: sn.into(),
            name: if name.is_empty() { sn.into() } else { name.into() },
            shared,
            data,
            last_update,
            soc: None,
            live: false,
            listed: None,
            cloud_offline: false,
            next_request: 0.,
            born: now(),
        }
    }
    fn status(&self, conn: Conn) -> Conn {
        let fresh = self.live && now() - self.last_update <= ONLINE_TIMEOUT;
        if conn == Conn::Error || (conn == Conn::Connecting && !fresh) {
            return conn;
        }
        if fresh && !self.cloud_offline {
            return Conn::Online;
        }
        let waiting = !self.live && now() - self.born < ONLINE_TIMEOUT;
        if waiting && !self.cloud_offline && self.listed != Some(false) { Conn::Connecting } else { Conn::Offline }
    }
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub sn: String,
    pub name: String,
    pub shared: bool,
    pub data: Flat,
    pub last_update: f64,
    pub soc: Option<f64>,
    pub status: Conn,
    pub error: String,
}

pub struct Account {
    pub email: String,
    pub password: String,
    pub sn: String,
    pub host: String,
}

struct Inner {
    devices: Vec<Device>,
    conn: Conn,
    error: String,
    mqtt: Option<Client>,
}

struct Session {
    token: String,
    user_id: String,
    http_host: String,
    mqtt_host: String,
    mqtt_port: u16,
    mqtt_user: String,
    mqtt_pass: String,
}

pub struct Cloud {
    acc: Account,
    inner: Mutex<Inner>,
    stop: AtomicBool,
}

type Res<T> = Result<T, String>;

impl Cloud {
    pub fn start(acc: Account, cached: Vec<Device>) -> Arc<Self> {
        let mut devices = cached;
        if !devices.iter().any(|d| d.sn == acc.sn) {
            devices.push(Device::new(&acc.sn, "", false, Flat::new(), 0.));
        }
        let c = Arc::new(Self {
            acc,
            inner: Mutex::new(Inner { devices, conn: Conn::Connecting, error: String::new(), mqtt: None }),
            stop: AtomicBool::new(false),
        });
        let run = c.clone();
        thread::spawn(move || run.run());
        c
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.drop_mqtt();
    }

    /// Основная станция первой, затем остальные свои, затем с общим доступом.
    pub fn snapshots(&self) -> Vec<Snapshot> {
        let i = self.lock();
        let mut out: Vec<_> = i
            .devices
            .iter()
            .map(|d| Snapshot {
                sn: d.sn.clone(),
                name: d.name.clone(),
                shared: d.shared,
                data: d.data.clone(),
                last_update: d.last_update,
                soc: d.soc,
                status: d.status(i.conn),
                error: i.error.clone(),
            })
            .collect();
        out.sort_by_key(|d| (d.sn != self.acc.sn, d.shared, d.name.clone()));
        out
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap()
    }
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
    fn wait(&self, sec: f64) {
        let end = now() + sec;
        while now() < end && !self.stopped() {
            thread::sleep(Duration::from_millis(250));
        }
    }
    fn drop_mqtt(&self) {
        if let Some(c) = self.lock().mqtt.take() {
            let _ = c.try_disconnect();
        }
    }

    fn run(self: Arc<Self>) {
        let mut backoff = 5.;
        while !self.stopped() {
            match self.session() {
                Ok(()) => backoff = 5.,
                Err(e) => {
                    log::warn!("{e}");
                    {
                        let mut i = self.lock();
                        i.conn = Conn::Error;
                        i.error = e;
                    }
                    self.wait(backoff);
                    backoff = (backoff * 2f64).min(120.);
                }
            }
            self.drop_mqtt();
        }
    }

    /// Один вход в аккаунт; возврат без ошибки — пора войти заново.
    fn session(self: &Arc<Self>) -> Res<()> {
        {
            let mut i = self.lock();
            i.conn = Conn::Connecting;
            i.error.clear();
        }
        let s = Arc::new(self.authorize()?);
        self.refresh_devices(&s);
        let alive = self.connect(&s);
        let start = now();
        let mut last_list = start;
        while !self.stopped() {
            let t = now();
            self.request_due(&s, t);
            if t - last_list > LIST_INTERVAL {
                last_list = t;
                self.refresh_devices(&s);
            }
            // сертификат со временем устаревает: входим заново раз в 6 часов или после долгой тишины
            let last = self.lock().devices.iter().map(|d| d.last_update).fold(start, f64::max);
            if t - start > 6. * 3600. || t - last > 300. {
                log::info!("повторный вход");
                break;
            }
            self.wait(1.);
        }
        alive.store(false, Ordering::Relaxed);
        Ok(())
    }

    fn authorize(&self) -> Res<Session> {
        let host = &self.acc.host;
        let login = json!({
            "email": self.acc.email, "password": base64::engine::general_purpose::STANDARD.encode(&self.acc.password),
            "scene": "IOT_APP", "userType": "ECOFLOW",
        });
        let r = agent()
            .post(format!("https://{host}/auth/login"))
            .header("lang", "en_US")
            .header("User-Agent", UA)
            .send_json(&login);
        let r = body(r)?;
        let code = r["code"].as_str().map(String::from).unwrap_or_else(|| r["code"].to_string());
        let token = r["data"]["token"].as_str();
        let user_id = text(&r["data"]["user"]["userId"]);
        let (Some(token), true) = (token, (code == "0" || code == "null") && !user_id.is_empty()) else {
            return Err(format!("Вход не выполнен: {}", r["message"].as_str().unwrap_or("неизвестный ответ сервера")));
        };
        let r = agent()
            .get(format!("https://{host}/iot-auth/app/certification"))
            .query("userId", &user_id)
            .header("lang", "en_US")
            .header("User-Agent", UA)
            .header("authorization", format!("Bearer {token}"))
            .call();
        let cert = body(r)?["data"].clone();
        let mqtt_host = text(&cert["url"]);
        if mqtt_host.is_empty() {
            return Err("Облако не выдало доступ к данным станций".into());
        }
        Ok(Session {
            http_host: if mqtt_host.contains("-e.ecoflow") { "api-e.ecoflow.com".into() } else { host.clone() },
            mqtt_port: text(&cert["port"]).parse().unwrap_or(8883),
            mqtt_user: text(&cert["certificateAccount"]),
            mqtt_pass: text(&cert["certificatePassword"]),
            token: token.into(),
            user_id,
            mqtt_host,
        })
    }

    /// Свои ("bound") и общие ("share") станции. При ошибке остаётся прежний список.
    fn refresh_devices(&self, s: &Session) {
        let r = agent()
            .get(format!("https://{}/iot-service/user/device", s.http_host))
            .query("userId", &s.user_id)
            .header("lang", "en_US")
            .header("User-Agent", UA)
            .header("authorization", format!("Bearer {}", s.token))
            .call();
        let found = match body(r) {
            Ok(v) if v["data"].is_object() => v["data"].clone(),
            Ok(_) => return log::warn!("список станций: пустой ответ"),
            Err(e) => return log::warn!("список станций: {e}"),
        };
        let mut listed: Vec<(String, bool, Value)> = vec![];
        for (group, shared) in [("bound", false), ("share", true)] {
            for (sn, info) in found[group].as_object().into_iter().flatten() {
                if !listed.iter().any(|l| &l.0 == sn) {
                    listed.push((sn.clone(), shared, info.clone()));
                }
            }
        }
        let mut new = vec![];
        let client = {
            let mut i = self.lock();
            for (sn, shared, info) in &listed {
                if !i.devices.iter().any(|d| &d.sn == sn) {
                    i.devices.push(Device::new(sn, "", *shared, Flat::new(), 0.));
                    new.push(sn.clone());
                }
                let d = i.devices.iter_mut().find(|d| &d.sn == sn).unwrap();
                if let Some(n) = info["deviceName"].as_str().filter(|n| !n.is_empty()) {
                    d.name = n.into();
                }
                d.shared = *shared;
                d.listed = info["online"].as_i64().map(|x| x != 0).or(info["online"].as_bool());
                d.soc = info["soc"].as_f64();
            }
            i.devices.retain(|d| d.sn == self.acc.sn || listed.iter().any(|l| l.0 == d.sn)); // доступ отозван
            i.mqtt.clone()
        };
        if let Some(c) = client {
            new.iter().for_each(|sn| subscribe(&c, &s.user_id, sn));
        }
        log::info!("станций в аккаунте: {}", listed.len());
    }

    /// Поток MQTT. Флаг гасит его, когда сессия закончилась.
    fn connect(self: &Arc<Self>, s: &Arc<Session>) -> Arc<AtomicBool> {
        let id = format!("ANDROID_{}_{}", uuid(), s.user_id);
        let mut o = MqttOptions::new(id, &s.mqtt_host, s.mqtt_port);
        o.set_credentials(&s.mqtt_user, &s.mqtt_pass)
            .set_keep_alive(Duration::from_secs(60))
            .set_max_packet_size(1 << 20, 1 << 16)
            .set_transport(Transport::Tls(TlsConfiguration::Native));
        let (client, mut conn) = Client::new(o, 64);
        self.lock().mqtt = Some(client.clone());
        let alive = Arc::new(AtomicBool::new(true));
        let (me, on, s) = (self.clone(), alive.clone(), s.clone());
        thread::spawn(move || {
            let mut pause = 1;
            for ev in conn.iter() {
                if !on.load(Ordering::Relaxed) || me.stopped() {
                    break;
                }
                match ev {
                    Ok(Event::Incoming(Packet::ConnAck(_))) => {
                        pause = 1;
                        log::info!("MQTT подключён");
                        let sns: Vec<String> = {
                            let mut i = me.lock();
                            i.conn = Conn::Online;
                            i.error.clear();
                            i.devices.iter_mut().for_each(|d| d.next_request = 0.);
                            i.devices.iter().map(|d| d.sn.clone()).collect()
                        };
                        sns.iter().for_each(|sn| subscribe(&client, &s.user_id, sn));
                    }
                    Ok(Event::Incoming(Packet::Publish(p))) => me.on_message(&p.topic, &p.payload),
                    Ok(_) => {}
                    Err(e) => {
                        log::warn!("MQTT: {e}");
                        if let rumqttc::ConnectionError::ConnectionRefused(c) = &e {
                            let mut i = me.lock();
                            i.conn = Conn::Error;
                            i.error = format!("Облако отклонило подключение: {c:?}");
                        }
                        thread::sleep(Duration::from_secs(pause));
                        pause = (pause * 2).min(60);
                    }
                }
            }
        });
        alive
    }

    fn request_due(&self, s: &Session, t: f64) {
        let mut i = self.lock();
        let Some(c) = i.mqtt.clone().filter(|_| i.conn == Conn::Online) else { return };
        for d in i.devices.iter_mut().filter(|d| t >= d.next_request) {
            let asleep = d.cloud_offline || d.listed == Some(false);
            let quiet = t - d.last_update > QUIET_AFTER;
            d.next_request = t + if quiet && !asleep { WAKE_INTERVAL } else { QUOTA_INTERVAL };
            let topic = format!("/app/{}/{}/thing/property/get", s.user_id, d.sn);
            // DELTA 2 понимает JSON, DELTA 3 — только protobuf; пока станция не ответила, шлём оба запроса
            let v3 = d.data.keys().any(|k| k.starts_with("v3"));
            if !v3 {
                let ms = (t * 1000.) as u64;
                let q = json!({"from": "Android", "id": format!("{ms}{}", 100 + ms % 900), "moduleType": 0,
                    "operateType": "latestQuotas", "params": {}, "version": "1.1"});
                let _ = c.try_publish(&topic, QoS::AtMostOnce, false, q.to_string());
            }
            if v3 || d.data.is_empty() && !d.sn.starts_with('R') {
                let _ = c.try_publish(&topic, QoS::AtMostOnce, false, proto::get_all_request((t * 1000.) as u64));
            }
        }
    }

    fn on_message(&self, topic: &str, payload: &[u8]) {
        let flat = match serde_json::from_slice::<Value>(payload) {
            Ok(m) => Ok(flat_json(&m)),
            Err(_) => proto::decode(payload),
        };
        let mut i = self.lock();
        let Some(d) = i.devices.iter_mut().find(|d| topic.contains(&d.sn)) else { return };
        match flat {
            Ok(f) if !f.is_empty() => {
                d.data.extend(f);
                d.last_update = now();
                (d.live, d.cloud_offline) = (true, false);
            }
            Err(proto::Error::Offline) => d.cloud_offline = true,
            _ => {}
        }
    }
}

fn subscribe(c: &Client, uid: &str, sn: &str) {
    for t in [
        format!("/app/device/property/{sn}"),
        format!("/app/{uid}/{sn}/thing/property/get_reply"),
        format!("/app/{uid}/{sn}/thing/property/set_reply"),
    ] {
        let _ = c.try_subscribe(t, QoS::AtMostOnce);
    }
}

pub fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build())
        .build()
        .into()
}

fn body(r: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Res<Value> {
    let mut r = r.map_err(|e| format!("Нет связи с облаком EcoFlow: {e}"))?;
    if r.status() != 200 {
        return Err(format!("Облако EcoFlow ответило ошибкой {}", r.status().as_u16()));
    }
    r.body_mut().read_json().map_err(|e| format!("Непонятный ответ облака: {e}"))
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        v => v.to_string(),
    }
}

/// Случайный UUID из источника случайности стандартной библиотеки.
fn uuid() -> String {
    use std::hash::{BuildHasher, RandomState};
    let (a, b) = (RandomState::new().hash_one(1), RandomState::new().hash_one(2));
    let h = format!("{a:016X}{b:016X}");
    format!("{}-{}-4{}-A{}-{}", &h[..8], &h[8..12], &h[13..16], &h[17..20], &h[20..])
}

/// Сообщение DELTA 2 -> плоские ключи вида "pd.soc", "bms_bmsStatus.temp".
pub fn flat_json(msg: &Value) -> Flat {
    let mut out = Flat::new();
    let body = ["params", "data"].iter().map(|k| &msg[*k]).find(|v| v.as_object().is_some_and(|o| !o.is_empty())).unwrap_or(msg);
    let body = if body["quotaMap"].is_object() { &body["quotaMap"] } else { body };
    flatten(body, "", &mut out, 0);
    // в части сообщений ключи без приставки, узел указан отдельно
    let prefix = match msg["typeCode"].as_str() {
        Some("pdStatus") => Some("pd"),
        Some("invStatus") => Some("inv"),
        Some("mpptStatus") => Some("mppt"),
        Some("bmsStatus") => Some("bms_bmsStatus"),
        Some("emsStatus") => Some("bms_emsStatus"),
        Some("bmsInfo") => Some("bms_bmsInfo"),
        Some("kitInfo") => Some("bms_kitInfo"),
        _ => match msg["moduleType"].as_i64() {
            Some(1) => Some("pd"),
            Some(2) => Some("bms_bmsStatus"),
            Some(3) => Some("inv"),
            Some(5) => Some("mppt"),
            _ => None,
        },
    };
    match prefix {
        Some(p) if !out.keys().any(|k| k.split_once('.').is_some_and(|(a, _)| a != "cellVol")) => {
            out.into_iter().map(|(k, v)| (format!("{p}.{k}"), v)).collect()
        }
        _ => out,
    }
}

fn flatten(v: &Value, prefix: &str, out: &mut Flat, depth: u8) {
    for (k, v) in v.as_object().into_iter().flatten() {
        let key = format!("{prefix}{k}");
        match v {
            Value::Bool(b) => {
                out.insert(key, f64::from(*b));
            }
            Value::Number(n) => {
                out.extend(n.as_f64().map(|x| (key, x)));
            }
            Value::Object(_) if depth < 2 => flatten(v, &format!("{key}."), out, depth + 1),
            // напряжения ячеек; в коротких сообщениях вместо них нули
            Value::Array(a) if k.ends_with("cellVol") && a.iter().any(|x| x.as_f64().is_some_and(|x| x > 0.)) => {
                out.extend(a.iter().enumerate().filter_map(|(i, x)| Some((format!("{key}.{i}"), x.as_f64()?))));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_shapes() {
        let f = flat_json(&json!({"data": {"quotaMap": {"pd.soc": 76, "bms_bmsStatus.cellVol": [3299, 3297], "inv": {"fanOn": true}}}}));
        assert_eq!((f["pd.soc"], f["bms_bmsStatus.cellVol.1"], f["inv.fanOn"]), (76., 3297., 1.));
        let f = flat_json(&json!({"typeCode": "bmsStatus", "params": {"soc": 5, "cellVol": [3300, 3301]}}));
        assert_eq!((f["bms_bmsStatus.soc"], f["bms_bmsStatus.cellVol.0"]), (5., 3300.));
        let f = flat_json(&json!({"params": {"bms_bmsStatus.cellVol": [0, 0], "bms_bmsStatus.vol": 52000}, "moduleType": 2}));
        assert_eq!(f.len(), 1);
    }

    /// Запись живых сообщений (строки JSON с полями dev и hex) -> готовые показатели каждой станции.
    /// Файл задаётся переменной ECOFLOW_RECORD, в репозитории его нет.
    #[test]
    fn replay_record() {
        let Ok(path) = std::env::var("ECOFLOW_RECORD") else { return };
        let mut all: std::collections::BTreeMap<String, Flat> = Default::default();
        for l in std::fs::read_to_string(path).unwrap().lines() {
            let m: Value = serde_json::from_str(l).unwrap();
            let hex = m["hex"].as_str().unwrap();
            let raw: Vec<u8> = (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[i * 2..][..2], 16).unwrap()).collect();
            let f = serde_json::from_slice(&raw).map(|v| flat_json(&v)).or_else(|_| proto::decode(&raw)).expect("сообщение не разобрано");
            all.entry(m["dev"].as_str().unwrap().into()).or_default().extend(f);
        }
        for (sn, f) in all {
            println!("{:#?}", crate::view::build(&f, &sn, ""));
        }
    }

    #[test]
    fn uuid_shape() {
        assert_eq!(uuid().split('-').map(str::len).collect::<Vec<_>>(), [8, 4, 4, 4, 12]);
        assert_ne!(uuid(), uuid());
    }
}
