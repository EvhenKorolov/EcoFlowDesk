//! Windows: панели задач и мониторы, вывод окна вперёд, автозапуск, прозрачные окна.

use std::{mem::size_of, ptr::null_mut};
use tiny_skia::Pixmap;
use windows_sys::{
    core::BOOL,
    Win32::{
        Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::Gdi::*,
        System::{LibraryLoader::{GetModuleHandleW, GetProcAddress}, Registry::*, SystemInformation::GetLocalTime, Threading::*},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn local_hour() -> f64 {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    f64::from(t.wHour) + f64::from(t.wMinute) / 60.
}

pub fn local_time() -> String {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Папка для журнала и данных страницы.
pub fn local_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("EcoFlowDesk")
}

pub fn message(title: &str, text: &str) {
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide(title).as_ptr(), MB_ICONERROR) };
}

// ---------------------------------------------------------------- геометрия
pub fn rect(h: HWND) -> RECT {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { GetWindowRect(h, &mut r) };
    r
}

fn monitor_info(m: HMONITOR) -> MONITORINFOEXW {
    let mut i: MONITORINFOEXW = unsafe { std::mem::zeroed() };
    i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    unsafe { GetMonitorInfoW(m, &mut i as *mut _ as *mut MONITORINFO) };
    i
}

/// Рабочая область монитора, на котором стоит окно.
pub fn work_area(h: HWND) -> RECT {
    monitor_info(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY) }).monitorInfo.rcWork
}

/// Видна ли на каком-нибудь мониторе область под заголовок окна.
pub fn on_screen(x: i32, y: i32, w: i32) -> bool {
    let r = RECT { left: x + 40, top: y, right: x + w - 40, bottom: y + 30 };
    unsafe { !MonitorFromRect(&r, MONITOR_DEFAULTTONULL).is_null() }
}

fn monitor_scale(m: HMONITOR) -> f64 {
    let (mut x, mut y) = (96, 96);
    unsafe { GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y) };
    f64::from(x.max(96)) / 96.
}

pub struct Taskbar {
    pub primary: bool,
    pub rect: RECT,
    /// имя монитора вида DISPLAY2: по нему запоминается место полоски
    pub device: String,
    pub scale: f64,
    monitor: HMONITOR,
    hwnd: HWND,
}

impl Taskbar {
    fn new(hwnd: HWND, primary: bool) -> Self {
        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        let dev = monitor_info(monitor).szDevice;
        let len = dev.iter().position(|c| *c == 0).unwrap_or(dev.len());
        Self { primary, rect: rect(hwnd), device: String::from_utf16_lossy(&dev[..len]), scale: monitor_scale(monitor), monitor, hwnd }
    }
    /// Левый край часов и значков; на других мониторах их границы неизвестны.
    pub fn notify_left(&self) -> Option<i32> {
        let n = unsafe { FindWindowExW(self.hwnd, null_mut(), wide("TrayNotifyWnd").as_ptr(), null_mut()) };
        (!n.is_null()).then(|| rect(n).left).filter(|l| *l > self.rect.left)
    }
}

/// Все панели задач: главная и панели на других мониторах (если они включены).
pub fn taskbars() -> Vec<Taskbar> {
    let mut out = vec![];
    unsafe {
        let main = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null_mut());
        if !main.is_null() {
            out.push(Taskbar::new(main, true));
        }
        let (class, mut h) = (wide("Shell_SecondaryTrayWnd"), null_mut());
        loop {
            h = FindWindowExW(null_mut(), h, class.as_ptr(), null_mut());
            if h.is_null() {
                break;
            }
            if IsWindowVisible(h) != 0 {
                out.push(Taskbar::new(h, false));
            }
        }
    }
    out
}

/// Панель задач на мониторе, где находится точка.
pub fn taskbar_at(p: POINT) -> Option<Taskbar> {
    let m = unsafe { MonitorFromPoint(p, MONITOR_DEFAULTTONULL) };
    taskbars().into_iter().find(|b| !m.is_null() && b.monitor == m)
}

/// Игра или видео на весь экран на том же мониторе — тогда полоску прячем.
pub fn fullscreen_over(h: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() || fg == h {
            return false;
        }
        let mut b = [0u16; 64];
        let n = GetClassNameW(fg, b.as_mut_ptr(), 64) as usize;
        if ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"].contains(&String::from_utf16_lossy(&b[..n]).as_str()) {
            return false;
        }
        let m = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        if m != MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) {
            return false;
        }
        let (r, m) = (rect(fg), monitor_info(m).monitorInfo.rcMonitor);
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

pub fn cursor() -> POINT {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    p
}

// ---------------------------------------------------------------- стекло
/// Размывает то, что лежит под прозрачным окном. Штатный акрил DWM гаснет у окна без фокуса, а виджет
/// почти всегда без фокуса, поэтому используется SetWindowCompositionAttribute.
pub fn set_blur(h: HWND, on: bool, tint: (u8, u8, u8)) {
    #[repr(C)]
    struct Accent {
        state: u32,
        flags: u32,
        color: u32,
        anim: u32,
    }
    #[repr(C)]
    struct Data {
        attr: u32,
        data: *mut Accent,
        size: usize,
    }
    const ACCENT_POLICY: u32 = 19;
    const ACRYLIC: u32 = 4;
    unsafe {
        let Some(f) = GetProcAddress(GetModuleHandleW(wide("user32.dll").as_ptr()), c"SetWindowCompositionAttribute".as_ptr().cast()) else { return };
        let set: unsafe extern "system" fn(HWND, *mut Data) -> BOOL = std::mem::transmute(f);
        // цвет 0xAABBGGRR; с нулевой непрозрачностью акрил не включается
        let color = 1 << 24 | u32::from(tint.2) << 16 | u32::from(tint.1) << 8 | u32::from(tint.0);
        let mut a = Accent { state: if on { ACRYLIC } else { 0 }, flags: 0, color, anim: 0 };
        set(h, &mut Data { attr: ACCENT_POLICY, data: &mut a, size: size_of::<Accent>() });
    }
}

// ---------------------------------------------------------------- показ окна
/// Показывает окно, выводит его поверх остальных и передаёт ему клавиатуру.
///
/// Windows разрешает забрать фокус не всегда. Если прямой вызов не сработал, на мгновение подключаемся
/// к очереди ввода активного окна, а в крайнем случае хотя бы поднимаем окно наверх.
pub fn bring_to_front(h: HWND, on_top: bool) {
    unsafe {
        ShowWindow(h, if IsIconic(h) != 0 { SW_RESTORE } else { SW_SHOW });
        let front = || GetForegroundWindow() == h;
        if SetForegroundWindow(h) != 0 && front() {
            return;
        }
        let other = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
        let me = GetCurrentThreadId();
        let joined = other != 0 && other != me && AttachThreadInput(me, other, 1) != 0;
        BringWindowToTop(h);
        SetForegroundWindow(h);
        if joined {
            AttachThreadInput(me, other, 0);
        }
        if !front() {
            let keep = SWP_NOMOVE | SWP_NOSIZE;
            SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, keep);
            if !on_top {
                SetWindowPos(h, HWND_NOTOPMOST, 0, 0, 0, 0, keep);
            }
            log::info!("Windows не отдала фокус, окно поднято наверх");
        }
    }
}

/// true — это первая копия программы. Иначе просит уже запущенную показать окно.
pub fn single_instance(title: &str) -> bool {
    unsafe {
        CreateMutexW(null_mut(), 0, wide("Local\\EcoFlowDeskSingleInstance").as_ptr());
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return true;
        }
        let strip = FindWindowW(wide(crate::strip::CLASS).as_ptr(), null_mut());
        if !strip.is_null() {
            let mut pid = 0;
            GetWindowThreadProcessId(strip, &mut pid);
            AllowSetForegroundWindow(pid); // фокус сейчас у нас — разрешаем первой копии забрать его
            PostMessageW(strip, crate::strip::WM_SHOW_MAIN, 0, 0);
            return false;
        }
        let w = FindWindowW(null_mut(), wide(title).as_ptr()); // работает прежняя версия
        if !w.is_null() {
            ShowWindow(w, SW_RESTORE);
            SetForegroundWindow(w);
        }
        false
    }
}

// ---------------------------------------------------------------- автозапуск
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "EcoFlowDesk";

pub fn set_autostart(on: bool) {
    unsafe {
        let mut k = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), 0, KEY_SET_VALUE, &mut k) != 0 {
            return log::error!("автозапуск: нет доступа к реестру");
        }
        let name = wide(RUN_NAME);
        if on {
            let exe = std::env::current_exe().unwrap_or_default();
            let cmd = wide(&format!("\"{}\" --tray", exe.display()));
            RegSetValueExW(k, name.as_ptr(), 0, REG_SZ, cmd.as_ptr().cast(), (cmd.len() * 2) as u32);
        } else {
            RegDeleteValueW(k, name.as_ptr());
        }
        RegCloseKey(k);
    }
}

pub fn autostart_enabled() -> bool {
    let (key, name) = (wide(RUN_KEY), wide(RUN_NAME));
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), null_mut()) == 0 }
}

// ---------------------------------------------------------------- прозрачные окна
pub type WndProc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

/// Окно с попиксельной прозрачностью поверх всех: не попадает на панель задач и не забирает фокус.
pub fn create_layered(class: &str, title: &str, cursor: *const u16, proc: WndProc) -> HWND {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let (class, title, inst) = (wide(class), wide(title), GetModuleHandleW(null_mut()));
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = inst;
        wc.hCursor = LoadCursorW(null_mut(), cursor);
        wc.lpszClassName = class.as_ptr();
        RegisterClassExW(&wc);
        let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
        CreateWindowExW(ex, class.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), inst, null_mut())
    }
}

pub fn message_loop() {
    unsafe {
        let mut m = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

pub fn track_leave(h: HWND) {
    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
    unsafe { TrackMouseEvent(&mut t) };
}

pub fn scale_of(h: HWND) -> f32 {
    unsafe { GetDpiForWindow(h) }.max(96) as f32 / 96.
}

/// Картинка окна в памяти GDI; пересоздаётся только при смене размера.
pub struct Layer {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    size: (u32, u32),
}

impl Layer {
    pub fn new() -> Self {
        Self { dc: null_mut(), bmp: null_mut(), old: null_mut(), bits: null_mut(), size: (0, 0) }
    }

    fn fit(&mut self, size: (u32, u32)) -> bool {
        if self.size == size {
            return true;
        }
        self.free();
        unsafe {
            let mut i: BITMAPINFO = std::mem::zeroed();
            i.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            (i.bmiHeader.biWidth, i.bmiHeader.biHeight) = (size.0 as i32, -(size.1 as i32));
            (i.bmiHeader.biPlanes, i.bmiHeader.biBitCount) = (1, 32);
            let mut bits = null_mut();
            self.dc = CreateCompatibleDC(null_mut());
            self.bmp = CreateDIBSection(self.dc, &i, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if self.bmp.is_null() || bits.is_null() {
                DeleteDC(self.dc);
                self.dc = null_mut();
                return false;
            }
            self.old = SelectObject(self.dc, self.bmp);
            self.bits = bits.cast();
        }
        self.size = size;
        true
    }

    /// Выводит картинку в окно: pos — левый верхний угол на экране, alpha — общая непрозрачность.
    pub fn push(&mut self, h: HWND, img: &Pixmap, pos: (i32, i32), alpha: f32) {
        if !self.fit((img.width(), img.height())) {
            return;
        }
        let src = img.data(); // RGBA с умножением на альфу, Windows ждёт BGRA
        let dst = unsafe { std::slice::from_raw_parts_mut(self.bits, src.len()) };
        for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
            (d[0], d[1], d[2], d[3]) = (s[2], s[1], s[0], s[3]);
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (alpha.clamp(0., 1.) * 255.).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let (at, zero) = (POINT { x: pos.0, y: pos.1 }, POINT { x: 0, y: 0 });
        let size = SIZE { cx: img.width() as i32, cy: img.height() as i32 };
        unsafe { UpdateLayeredWindow(h, null_mut(), &at, &size, self.dc, &zero, 0, &blend, ULW_ALPHA) as BOOL };
    }

    fn free(&mut self) {
        if !self.dc.is_null() {
            unsafe {
                SelectObject(self.dc, self.old);
                DeleteObject(self.bmp);
                DeleteDC(self.dc);
            }
        }
        (self.dc, self.size) = (null_mut(), (0, 0));
    }
}
impl Drop for Layer {
    fn drop(&mut self) {
        self.free();
    }
}
