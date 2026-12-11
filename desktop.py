"""Windows-специфика: значок в области уведомлений, геометрия панели задач, автозапуск."""

import ctypes
import os
import sys
import threading
import winreg
from ctypes import wintypes

from PIL import Image, ImageDraw, ImageFont

# Свои экземпляры DLL: argtypes, заданные на общем ctypes.windll.user32, ломают pywebview
# (его move() передаёт None в SetWindowPos — так перестало перетаскиваться окно).
user32 = ctypes.WinDLL("user32", use_last_error=True)
kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)

HWND_TOPMOST = -1
SWP_NOSIZE, SWP_NOMOVE, SWP_NOACTIVATE = 0x1, 0x2, 0x10
RUN_KEY = r"Software\Microsoft\Windows\CurrentVersion\Run"
RUN_NAME = "EcoFlowDesk"

user32.FindWindowW.restype = wintypes.HWND
user32.FindWindowExW.restype = wintypes.HWND
user32.GetForegroundWindow.restype = wintypes.HWND
user32.SetWindowPos.argtypes = [wintypes.HWND, wintypes.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_uint]
user32.MonitorFromWindow.restype = wintypes.HANDLE


class MONITORINFO(ctypes.Structure):
    _fields_ = [("cbSize", wintypes.DWORD), ("rcMonitor", wintypes.RECT),
                ("rcWork", wintypes.RECT), ("dwFlags", wintypes.DWORD)]


class MONITORINFOEXW(ctypes.Structure):
    _fields_ = [("cbSize", wintypes.DWORD), ("rcMonitor", wintypes.RECT),
                ("rcWork", wintypes.RECT), ("dwFlags", wintypes.DWORD), ("szDevice", wintypes.WCHAR * 32)]


user32.MonitorFromPoint.argtypes = [wintypes.POINT, wintypes.DWORD]
user32.MonitorFromPoint.restype = wintypes.HANDLE
user32.MonitorFromWindow.argtypes = [wintypes.HWND, wintypes.DWORD]
user32.FindWindowExW.argtypes = [wintypes.HWND, wintypes.HWND, wintypes.LPCWSTR, wintypes.LPCWSTR]


def monitor_device(hmon):
    """Имя монитора (например DISPLAY2) — по нему запоминаем, на каком мониторе полоска."""
    mi = MONITORINFOEXW(cbSize=ctypes.sizeof(MONITORINFOEXW))
    return mi.szDevice if hmon and user32.GetMonitorInfoW(hmon, ctypes.byref(mi)) else ""


def monitor_scale(hmon):
    dpi, _y = ctypes.c_uint(96), ctypes.c_uint(96)
    try:
        ctypes.windll.shcore.GetDpiForMonitor(wintypes.HANDLE(hmon), 0, ctypes.byref(dpi), ctypes.byref(_y))
    except Exception:
        pass
    return (dpi.value or 96) / 96


class Taskbar:
    def __init__(self, hwnd, primary):
        self.hwnd, self.primary = hwnd, primary
        self.rect = rect(hwnd)
        self.monitor = user32.MonitorFromWindow(hwnd, 2)
        self.device = monitor_device(self.monitor)
        self.scale = monitor_scale(self.monitor)


def taskbars():
    """Все панели задач: главная и панели на других мониторах (если они включены)."""
    out = []
    main = user32.FindWindowW("Shell_TrayWnd", None)
    if main:
        out.append(Taskbar(main, True))
    h = None
    while True:
        h = user32.FindWindowExW(None, h, "Shell_SecondaryTrayWnd", None)
        if not h:
            break
        if user32.IsWindowVisible(h):
            out.append(Taskbar(h, False))
    return out


def taskbar_at(x, y):
    """Панель задач на мониторе, где находится точка (x, y), или None."""
    mon = user32.MonitorFromPoint(wintypes.POINT(int(x), int(y)), 0)
    return next((b for b in taskbars() if b.monitor == mon), None) if mon else None


# ---------------------------------------------------------------- one instance
_mutex = None


def single_instance(name="Local\\EcoFlowDeskSingleInstance"):
    """True, если это первая копия программы. Иначе — показать уже запущенную."""
    global _mutex
    _mutex = kernel32.CreateMutexW(None, False, name)
    if ctypes.get_last_error() == 183:      # ERROR_ALREADY_EXISTS
        hwnd = user32.FindWindowW(None, "EcoFlow Desk")
        if hwnd:
            user32.ShowWindow(hwnd, 9)                     # SW_RESTORE
            user32.SetForegroundWindow(hwnd)
        return False
    return True


# ---------------------------------------------------------------- windows geometry
def rect(hwnd):
    r = wintypes.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(r))
    return r


def taskbar_geometry():
    """(панель задач, область уведомлений) в физических пикселях."""
    tray = user32.FindWindowW("Shell_TrayWnd", None)
    if not tray:
        return None, None
    notify = user32.FindWindowExW(tray, None, "TrayNotifyWnd", None)
    return rect(tray), (rect(notify) if notify else None)


def default_strip_pos(w, h):
    bar, notify = taskbar_geometry()
    if not bar:
        return 100, 100
    y = bar.top + max(0, (bar.bottom - bar.top - h) // 2)
    right = notify.left if notify and notify.left > bar.left else bar.right - 300
    return max(bar.left, right - w - 8), y


def keep_on_top(hwnd):
    user32.SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)


def fullscreen_app_active(on_hwnd=None):
    """Игра/видео на весь экран (на мониторе окна on_hwnd, если задано) — тогда полоску прячем."""
    fg = user32.GetForegroundWindow()
    if not fg:
        return False
    cls = ctypes.create_unicode_buffer(64)
    user32.GetClassNameW(fg, cls, 64)
    if cls.value in ("Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"):
        return False
    mon = user32.MonitorFromWindow(fg, 2)
    if on_hwnd and user32.MonitorFromWindow(on_hwnd, 2) != mon:
        return False
    mi = MONITORINFO(cbSize=ctypes.sizeof(MONITORINFO))
    if not user32.GetMonitorInfoW(mon, ctypes.byref(mi)):
        return False
    r, m = rect(fg), mi.rcMonitor
    return r.left <= m.left and r.top <= m.top and r.right >= m.right and r.bottom >= m.bottom


# ---------------------------------------------------------------- autostart
def exe_command():
    if getattr(sys, "frozen", False):
        return f'"{sys.executable}" --tray'
    return f'"{sys.executable.replace("python.exe", "pythonw.exe")}" "{os.path.abspath(sys.argv[0])}" --tray'


def set_autostart(on):
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUN_KEY, 0, winreg.KEY_SET_VALUE) as k:
        if on:
            winreg.SetValueEx(k, RUN_NAME, 0, winreg.REG_SZ, exe_command())
        else:
            try:
                winreg.DeleteValue(k, RUN_NAME)
            except FileNotFoundError:
                pass


def autostart_enabled():
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUN_KEY) as k:
            winreg.QueryValueEx(k, RUN_NAME)
            return True
    except OSError:
        return False


# ---------------------------------------------------------------- tray icon
def _font(size):
    for name in ("segoeuib.ttf", "arialbd.ttf"):
        try:
            return ImageFont.truetype(name, size)
        except OSError:
            pass
    return ImageFont.load_default()


def tray_image(soc, color="#3fb98a", online=True):
    """Кольцо заряда с числом процентов."""
    S = 64
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.ellipse((2, 2, S - 2, S - 2), fill=(13, 18, 32, 235))
    d.arc((4, 4, S - 4, S - 4), 0, 360, fill=(255, 255, 255, 40), width=7)
    if soc is not None:
        c = color if online else "#8a90a0"
        d.arc((4, 4, S - 4, S - 4), -90, -90 + 360 * max(0, min(100, soc)) / 100, fill=c, width=7)
        txt = str(int(round(soc)))
        f = _font(30 if len(txt) < 3 else 23)
        d.text((S / 2, S / 2 + 1), txt, font=f, fill="white", anchor="mm")
    else:
        d.polygon([(35, 12), (20, 36), (31, 36), (28, 52), (44, 28), (33, 28)], fill="#7aa5ff")
    return img


class Tray:
    def __init__(self, on_open, on_quit, items):
        import pystray
        self._pystray = pystray
        self.icon = pystray.Icon(
            "EcoFlowDesk", tray_image(None), "EcoFlow Desk",
            menu=pystray.Menu(
                pystray.MenuItem("Открыть EcoFlow Desk", lambda *_: on_open(), default=True),
                *[pystray.MenuItem(text, (lambda f: (lambda *_: f()))(fn), checked=(lambda c: (lambda *_: c()))(chk) if chk else None)
                  for text, fn, chk in items],
                pystray.Menu.SEPARATOR,
                pystray.MenuItem("Выход", lambda *_: on_quit()),
            ),
        )
        self._last = None

    def start(self):
        threading.Thread(target=self.icon.run, daemon=True).start()

    def update(self, soc, color, online, title):
        key = (None if soc is None else int(round(soc)), color, online)
        if key != self._last:
            self._last = key
            self.icon.icon = tray_image(soc, color, online)
        self.icon.title = title[:127]

    def refresh_menu(self):
        try:
            self.icon.update_menu()
        except Exception:
            pass

    def stop(self):
        try:
            self.icon.stop()
        except Exception:
            pass
