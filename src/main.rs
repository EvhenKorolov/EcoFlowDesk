//! EcoFlow Desk — показатели станций EcoFlow: окно, полоска на панели задач, трей и оповещения.
//!
//! Главный поток держит окно со страницей из папки ui и значок в трее. Полоска, оповещения, облако и
//! история работают в своих потоках и просят главный о действиях командами Cmd.

#![cfg_attr(all(not(debug_assertions), not(test)), windows_subsystem = "windows")]

mod app;
mod cloud;
mod config;
mod demo;
mod history;
mod paint;
mod panel;
mod proto;
mod strip;
mod strip_paint;
mod theme;
mod toast;
mod tray;
mod update;
mod view;
mod win;

use app::App;
use std::{
    borrow::Cow,
    io::Write,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use tao::{
    dpi::{LogicalSize, PhysicalPosition},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop, EventLoopBuilder},
    platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows},
    window::{Icon, ResizeDirection, Window, WindowBuilder},
};
use wry::{
    http::{header::CONTENT_TYPE, Request, Response},
    MemoryUsageLevel, PageLoadEvent, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows,
};

/// Плоский набор значений станции: «узел.параметр» -> число.
pub type Flat = std::collections::BTreeMap<String, f64>;

/// Просьбы к главному потоку.
#[derive(Debug)]
pub enum Cmd {
    /// страница загрузилась
    Ready,
    /// раз в секунду: обновить значок
    Tray,
    Show { settings: bool },
    Hide,
    Minimize,
    Quit,
    OnTop,
    Compact,
    Drag,
    Resize(String),
    /// новая версия на месте: перезапуститься, как только окно не на виду
    Updated,
    Restart,
}

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0., |d| d.as_secs_f64())
}

const TITLE: &str = "EcoFlow Desk";
const FULL: (f64, f64) = (440., 900.);
const MIN: (f64, f64) = (400., 480.);
const COMPACT: (f64, f64) = (390., 176.);
const URL: &str = "http://app.localhost/";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    let demo = has("--demo") || std::env::var("ECOFLOW_DEMO").is_ok_and(|v| v == "1");
    // посмотреть программу на примере или с журналом на экране можно и рядом с работающей копией
    if !demo && !has("--debug") && !win::single_instance(TITLE) {
        return;
    }
    start_log(has("--debug"));
    if !demo {
        win::sync_installed_version(env!("CARGO_PKG_VERSION"));
    }

    let events: EventLoop<Cmd> = EventLoopBuilder::with_user_event().build();
    let proxy = Mutex::new(events.create_proxy());
    let app = App::new(demo, move |c| {
        let _ = proxy.lock().unwrap().send_event(c);
    });
    let hidden = !has("--show") && (has("--tray") || app.cfg().start_hidden);
    let mut main = match Main::new(&events, app.clone(), hidden, has("--debug")) {
        Ok(m) => m,
        Err(e) => {
            log::error!("окно не создано: {e}");
            win::message(TITLE, &format!("Не удалось открыть окно: {e}\n\nУстановите Microsoft Edge WebView2 Runtime с сайта Microsoft и запустите программу ещё раз."));
            return;
        }
    };
    strip::start(app.clone());
    panel::start(app.clone());
    toast::start(app.clone());
    update::start(app);

    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Cmd::Quit) => {
                main.quit();
                *flow = ControlFlow::Exit;
            }
            Event::UserEvent(Cmd::Restart) => {
                main.restart();
                *flow = ControlFlow::Exit;
            }
            Event::UserEvent(c) => main.on(c),
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested if main.app.cfg().close_to_tray => main.hide(),
                WindowEvent::CloseRequested => {
                    main.quit();
                    *flow = ControlFlow::Exit;
                }
                WindowEvent::Moved(_) | WindowEvent::Resized(_) => main.moved = true,
                WindowEvent::Focused(true) => {
                    let _ = main.view.focus();
                }
                _ => {}
            },
            _ => {}
        }
    });
}

struct Main {
    app: Arc<App>,
    view: WebView, // закрывается раньше окна
    window: Window,
    tray: Option<tray::Tray>,
    /// страница загружена, её можно показывать
    ready: bool,
    want_show: bool,
    moved: bool,
    updated: bool,
    _web: WebContext,
}

impl Main {
    fn new(events: &EventLoop<Cmd>, app: Arc<App>, hidden: bool, debug: bool) -> Result<Self, Box<dyn std::error::Error>> {
        let cfg = app.cfg();
        let bg = app.palette().bg;
        let icon = Icon::from_resource(1, None).ok();
        let window = WindowBuilder::new()
            .with_title(TITLE)
            .with_visible(false)
            .with_decorations(false)
            .with_undecorated_shadow(true) // тень, скруглённые углы и края, за которые тянут размер
            .with_maximizable(false)
            .with_always_on_top(cfg.on_top)
            .with_background_color((bg.0, bg.1, bg.2, 255))
            .with_window_icon(icon.clone())
            .with_taskbar_icon(icon)
            .with_inner_size(LogicalSize::new(FULL.0, FULL.1))
            .build(events)?;
        if let Some((x, y)) = cfg.x.zip(cfg.y).filter(|p| win::on_screen(p.0, p.1, 300)) {
            window.set_outer_position(PhysicalPosition::new(x, y));
        }
        fit(&window, cfg.compact, cfg.w.zip(cfg.h));

        let mut web = WebContext::new(Some(win::local_dir().join("WebView2")));
        let (api, loaded) = (app.clone(), app.clone());
        let view = WebViewBuilder::new_with_web_context(&mut web)
            .with_background_color((bg.0, bg.1, bg.2, 255))
            .with_custom_protocol("app".into(), move |_, r| serve(&api, r))
            .with_url(URL)
            .with_navigation_handler(|u| u.starts_with(URL))
            .with_on_page_load_handler(move |e, _| {
                if matches!(e, PageLoadEvent::Finished) {
                    loaded.send(Cmd::Ready);
                }
            })
            .with_browser_accelerator_keys(debug)
            .with_devtools(debug)
            .build(&window)?;
        Ok(Self { tray: tray::Tray::new(&app), app, view, window, ready: false, want_show: !hidden, moved: false, updated: false, _web: web })
    }

    fn on(&mut self, c: Cmd) {
        match c {
            Cmd::Ready => {
                self.ready = true;
                if std::mem::take(&mut self.want_show) {
                    self.show(false);
                } else if !self.window.is_visible() {
                    self.sleep(true);
                }
            }
            Cmd::Tray => {
                if let Some(t) = &mut self.tray {
                    t.update(&self.app);
                }
                if std::mem::take(&mut self.moved) {
                    self.remember();
                }
            }
            Cmd::Show { settings } => self.show(settings),
            Cmd::Hide => self.hide(),
            Cmd::Minimize => self.window.set_minimized(true),
            Cmd::OnTop => self.window.set_always_on_top(self.app.cfg().on_top),
            Cmd::Compact => {
                let c = self.app.cfg();
                fit(&self.window, c.compact, c.w.zip(c.h));
            }
            Cmd::Drag => {
                let _ = self.window.drag_window();
            }
            Cmd::Resize(d) => {
                let d = match d.as_str() {
                    "n" => ResizeDirection::North,
                    "nw" => ResizeDirection::NorthWest,
                    _ => ResizeDirection::NorthEast,
                };
                let _ = self.window.drag_resize_window(d);
            }
            Cmd::Updated => {
                self.updated = true;
                if !self.window.is_visible() && !self.want_show {
                    self.app.send(Cmd::Restart);
                }
            }
            Cmd::Quit | Cmd::Restart => {}
        }
    }

    fn show(&mut self, settings: bool) {
        if !self.ready {
            self.want_show = true;
            return;
        }
        self.sleep(false);
        win::bring_to_front(self.window.hwnd() as _, self.app.cfg().on_top);
        self.window.set_visible(true); // чтобы библиотека окна знала о показе
        let _ = self.view.focus();
        if settings {
            let _ = self.view.evaluate_script("openSettings()");
        }
    }

    fn hide(&mut self) {
        self.remember();
        self.window.set_visible(false);
        self.sleep(true);
        if self.updated {
            self.app.send(Cmd::Restart);
        }
    }

    /// Пока окна не видно, страница не рисует и отдаёт память.
    fn sleep(&self, on: bool) {
        let _ = self.view.set_visible(!on);
        let _ = self.view.set_memory_usage_level(if on { MemoryUsageLevel::Low } else { MemoryUsageLevel::Normal });
        let _ = self.view.evaluate_script(&format!("window.appHidden && appHidden({on})"));
    }

    fn remember(&self) {
        if !self.window.is_visible() || self.window.is_minimized() {
            return;
        }
        let Ok(p) = self.window.outer_position() else { return };
        let s = self.window.inner_size().to_logical::<f64>(self.window.scale_factor());
        self.app.edit(|c| {
            (c.x, c.y) = (Some(p.x), Some(p.y));
            if !c.compact {
                (c.w, c.h) = (Some(s.width.round()), Some(s.height.round()));
            }
        });
    }

    /// Уступает место новой версии; окно остаётся таким же: открытым или в трее.
    fn restart(&mut self) {
        let mode = if self.window.is_visible() { "--show" } else { "--tray" };
        self.quit();
        win::release_instance();
        let debug = std::env::args().filter(|a| a == "--debug");
        let run = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg(mode).args(debug).spawn());
        if let Err(e) = run {
            log::error!("новая версия не запустилась: {e}");
        }
    }

    fn quit(&mut self) {
        self.remember();
        self.app.save_cache();
        self.tray = None; // значок исчезает сразу, а не после наведения мыши
        log::info!("выход");
    }
}

/// Размер окна: сохранённый или под весь дашборд, но не больше экрана.
fn fit(w: &Window, compact: bool, saved: Option<(f64, f64)>) {
    let size = if compact {
        COMPACT
    } else {
        let wa = win::work_area(w.hwnd() as _);
        let room = f64::from(wa.bottom - wa.top) / w.scale_factor() - 24.;
        let (x, y) = saved.unwrap_or(FULL);
        (x.max(MIN.0), y.min(room).max(MIN.1))
    };
    let min = if compact { COMPACT } else { MIN };
    w.set_min_inner_size(Some(LogicalSize::new(min.0, min.1)));
    w.set_inner_size(LogicalSize::new(size.0, size.1));
}

/// Страница и её запросы: http://app.localhost/<файл> и http://app.localhost/api/<метод>.
fn serve(app: &App, r: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let path = r.uri().path();
    let (kind, body): (_, Cow<'static, [u8]>) = match path {
        "/" => ("text/html; charset=utf-8", include_bytes!("../ui/index.html").into()),
        "/themes.js" => (JS, include_bytes!("../ui/themes.js").into()),
        "/charts.js" => (JS, include_bytes!("../ui/charts.js").into()),
        "/hero.js" => (JS, include_bytes!("../ui/hero.js").into()),
        _ => match path.strip_prefix("/api/") {
            Some(m) => {
                let arg = serde_json::from_slice(r.body()).unwrap_or_default();
                ("application/json", serde_json::to_vec(&app.call(m, arg)).unwrap().into())
            }
            None => return Response::builder().status(404).body(Cow::Borrowed(&b""[..])).unwrap(),
        },
    };
    Response::builder().header(CONTENT_TYPE, kind).header("Cache-Control", "no-store").body(body).unwrap()
}
const JS: &str = "text/javascript; charset=utf-8";

// ---------------------------------------------------------------- журнал
struct Log(Option<Mutex<std::fs::File>>);

impl log::Log for Log {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.target().starts_with("EcoFlowDesk") || m.level() <= log::Level::Warn
    }
    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let line = format!("{} {} {}\n", win::local_time(), r.level(), r.args());
        match &self.0 {
            Some(f) => drop(f.lock().unwrap().write_all(line.as_bytes())),
            None => print!("{line}"),
        }
    }
    fn flush(&self) {}
}

/// Журнал %LOCALAPPDATA%\EcoFlowDesk\log.txt: помогает понять, почему нет данных. Не растёт больше 512 КБ.
fn start_log(console: bool) {
    let path = win::local_dir().join("log.txt");
    let _ = std::fs::create_dir_all(win::local_dir());
    let big = std::fs::metadata(&path).is_ok_and(|m| m.len() > 512 * 1024);
    let file = std::fs::OpenOptions::new().create(true).append(!big).write(true).truncate(big).open(path).ok();
    let _ = log::set_boxed_logger(Box::new(Log(file.filter(|_| !console).map(Mutex::new))));
    log::set_max_level(log::LevelFilter::Info);
    std::panic::set_hook(Box::new(|p| log::error!("сбой: {p}")));
    log::info!("EcoFlow Desk {}", env!("CARGO_PKG_VERSION"));
}
