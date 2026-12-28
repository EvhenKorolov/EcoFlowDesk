//! Обновление с GitHub: проверка новых версий, загрузка и замена своего exe.
//!
//! Файл сверяется с контрольной суммой, которую GitHub хранит вместе с релизом. Работающий exe удалить
//! нельзя, но можно переименовать: новый встаёт на его место, а прежний удаляется при следующем запуске.
//! Перезапускает программу главный поток, когда окно не на виду (Cmd::Updated).

use crate::{app::App, cloud, Cmd};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    thread,
    time::Duration,
};

const RELEASES: &str = "https://api.github.com/repos/EvhenKorolov/EcoFlowDesk/releases?per_page=30";
const DOWNLOADS: &str = "https://github.com/EvhenKorolov/EcoFlowDesk/releases/download/";
const ASSET: &str = "EcoFlowDesk.exe";
const MAX_SIZE: u64 = 64 << 20;
const FIRST: Duration = Duration::from_secs(20); // после запуска, чтобы не мешать подключению
const EVERY: Duration = Duration::from_secs(6 * 3600);
const RETRY: Duration = Duration::from_secs(15 * 60);

type Version = [u32; 3];

#[derive(Clone, PartialEq, Debug)]
struct Release {
    version: Version,
    url: String,
    sha256: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Want {
    Check,
    Install,
}

#[derive(Clone, PartialEq)]
enum State {
    Idle,
    Checking,
    Latest,
    Available(Version),
    Loading(Version),
    /// новый exe на месте, нужен перезапуск
    Ready(Version),
    Failed(String),
}

static STATE: Mutex<State> = Mutex::new(State::Idle);
static WANT: Mutex<Option<Want>> = Mutex::new(None);
static WAKE: Condvar = Condvar::new();

fn set(s: State) {
    *STATE.lock().unwrap() = s;
}
fn text(v: Version) -> String {
    format!("{}.{}.{}", v[0], v[1], v[2])
}

/// Состояние для страницы настроек.
pub fn state() -> Value {
    let (id, info) = match STATE.lock().unwrap().clone() {
        State::Idle => ("idle", String::new()),
        State::Checking => ("checking", String::new()),
        State::Latest => ("latest", String::new()),
        State::Available(v) => ("available", text(v)),
        State::Loading(v) => ("loading", text(v)),
        State::Ready(v) => ("ready", text(v)),
        State::Failed(e) => ("failed", e),
    };
    json!({"state": id, "info": info})
}

/// Просьба со страницы: «install» — сразу поставить найденное, иначе только проверить.
pub fn ask(what: &str) {
    *WANT.lock().unwrap() = Some(if what == "install" { Want::Install } else { Want::Check });
    WAKE.notify_all();
}

pub fn start(app: Arc<App>) {
    let Ok(exe) = std::env::current_exe() else { return };
    let _ = fs::remove_file(beside(&exe, "update-old"));
    let _ = fs::remove_file(beside(&exe, "update-new"));
    thread::spawn(move || {
        let mut pause = FIRST;
        loop {
            let want = {
                let guard = WANT.lock().unwrap();
                WAKE.wait_timeout_while(guard, pause, |w| w.is_none()).unwrap().0.take()
            };
            // сам себя обновляет только выпущенный exe: сборку разработчика и демо не трогаем
            let auto = app.cfg().auto_update && !app.demo && !cfg!(debug_assertions);
            pause = EVERY;
            if want.is_none() && !auto {
                continue;
            }
            if let Err(e) = run(&exe, auto || want == Some(Want::Install)) {
                log::warn!("обновление: {e}");
                set(State::Failed(e));
                pause = RETRY;
            }
            if matches!(*STATE.lock().unwrap(), State::Ready(_)) {
                app.send(Cmd::Updated);
                return; // дальше — после перезапуска
            }
        }
    });
}

fn run(exe: &Path, install: bool) -> Result<(), String> {
    set(State::Checking);
    let mine = parse(env!("CARGO_PKG_VERSION")).unwrap();
    let list = cloud::agent().get(RELEASES).header("User-Agent", "EcoFlowDesk").header("Accept", "application/vnd.github+json").call();
    let mut r = list.map_err(|_| "нет связи с GitHub")?;
    if r.status() != 200 {
        return Err(format!("GitHub ответил ошибкой {}", r.status().as_u16()));
    }
    let list: Value = r.body_mut().read_json().map_err(|_| "непонятный ответ GitHub")?;
    // тот же файл под новым номером (версию в нём забыли поднять) ставить незачем: иначе перезапуск шёл бы по кругу
    let same = |n: &Release| fs::read(exe).is_ok_and(|d| matches(&d, &n.sha256));
    let Some(new) = newest(&list).filter(|n| n.version > mine && !same(n)) else {
        set(State::Latest);
        return Ok(());
    };
    if !install {
        set(State::Available(new.version));
        return Ok(());
    }
    set(State::Loading(new.version));
    log::info!("обновление {} -> {}", text(mine), text(new.version));
    let data = download(&new)?;
    replace(exe, &data).map_err(|e| format!("не удалось заменить {}: {e}", exe.display()))?;
    set(State::Ready(new.version));
    Ok(())
}

/// «v2.3.0» или «2.3.0». Метки вроде macos-v2.2.1 — не для Windows.
fn parse(tag: &str) -> Option<Version> {
    let v: Vec<u32> = tag.strip_prefix('v').unwrap_or(tag).split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    v.try_into().ok()
}

/// Самый новый релиз с exe и контрольной суммой.
fn newest(list: &Value) -> Option<Release> {
    let one = |r: &Value| {
        if r["draft"] != false || r["prerelease"] != false {
            return None;
        }
        let a = r["assets"].as_array()?.iter().find(|a| a["name"] == ASSET)?;
        let url = a["browser_download_url"].as_str().filter(|u| u.starts_with(DOWNLOADS))?;
        let sha256 = a["digest"].as_str()?.strip_prefix("sha256:").filter(|s| s.len() == 64)?;
        Some(Release { version: parse(r["tag_name"].as_str()?)?, url: url.into(), sha256: sha256.to_lowercase() })
    };
    list.as_array()?.iter().filter_map(one).max_by_key(|r| r.version)
}

fn download(r: &Release) -> Result<Vec<u8>, String> {
    let req = cloud::agent().get(&r.url).header("User-Agent", "EcoFlowDesk").config().timeout_global(Some(Duration::from_secs(300))).build();
    let mut res = req.call().map_err(|_| "загрузка прервалась")?;
    if res.status() != 200 {
        return Err(format!("GitHub не отдал файл: ошибка {}", res.status().as_u16()));
    }
    let data = res.body_mut().with_config().limit(MAX_SIZE).read_to_vec().map_err(|_| "загрузка прервалась")?;
    if !matches(&data, &r.sha256) {
        return Err("файл повреждён: контрольная сумма не совпала".into());
    }
    Ok(data)
}

fn matches(data: &[u8], sha256: &str) -> bool {
    let sum: String = Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect();
    data.starts_with(b"MZ") && sum == sha256
}

/// EcoFlowDesk.exe -> EcoFlowDesk.update-old.exe в той же папке.
fn beside(exe: &Path, what: &str) -> PathBuf {
    exe.with_extension(format!("{what}.exe"))
}

fn replace(exe: &Path, data: &[u8]) -> std::io::Result<()> {
    let (old, new) = (beside(exe, "update-old"), beside(exe, "update-new"));
    fs::write(&new, data)?;
    let _ = fs::remove_file(&old);
    fs::rename(exe, &old)?;
    fs::rename(&new, exe).inspect_err(|_| {
        let _ = fs::rename(&old, exe); // без программы остаться нельзя
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUM: &str = "58fada67d6c27677a08f3907b1ec95552770e6b27262b6d2a490f9452b3730e5";

    fn release(tag: &str, name: &str, digest: Value, pre: bool) -> Value {
        json!({"tag_name": tag, "draft": false, "prerelease": pre,
            "assets": [{"name": name, "digest": digest, "browser_download_url": format!("{DOWNLOADS}{tag}/{name}")}]})
    }

    #[test]
    fn picks_the_newest_windows_release() {
        let sum = json!(format!("sha256:{SUM}"));
        let mut foreign = release("v9.0.0", ASSET, sum.clone(), false);
        foreign["assets"][0]["browser_download_url"] = json!("https://example.com/EcoFlowDesk.exe");
        let list = json!([
            release("macos-v5.0.0", "EcoFlowDesk-macOS.zip", sum.clone(), false),
            release("v2.9.0", ASSET, sum.clone(), false),
            release("v2.10.0", ASSET, sum.clone(), false),
            release("v3.0.0", ASSET, sum.clone(), true),
            release("v4.0.0", ASSET, Value::Null, false),
            foreign,
        ]);
        let r = newest(&list).unwrap();
        assert_eq!((r.version, r.sha256.as_str()), ([2, 10, 0], SUM));
        assert_eq!(newest(&json!({"message": "rate limit"})), None);
        assert_eq!([parse("v2.3.0"), parse("2.3"), parse("v2.3.0-beta")], [Some([2, 3, 0]), None, None]);
    }

    #[test]
    fn broken_file_is_rejected() {
        let sum = |d: &[u8]| Sha256::digest(d).iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert!(matches(b"MZ1", &sum(b"MZ1")));
        assert!(!matches(b"MZ2", &sum(b"MZ1")));
        assert!(!matches(b"<html>", &sum(b"<html>")));
    }

    #[test]
    fn replaces_the_file_and_keeps_the_old_one() {
        let dir = std::env::temp_dir().join(format!("ecoflowdesk-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("My Desk.exe");
        fs::write(&exe, "one").unwrap();
        replace(&exe, b"two").unwrap();
        replace(&exe, b"three").unwrap();
        let read = |p: &Path| fs::read_to_string(p).unwrap();
        assert_eq!((read(&exe), read(&beside(&exe, "update-old"))), ("three".into(), "two".into()));
        assert!(!beside(&exe, "update-new").exists());
        assert!(replace(&dir.join("нет").join("a.exe"), b"x").is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
