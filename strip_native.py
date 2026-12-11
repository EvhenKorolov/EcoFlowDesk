"""Полоска показателей поверх панели задач.

Нативное layered-окно Win32 с попиксельной прозрачностью: плашки рисуются в PIL и
выводятся через UpdateLayeredWindow. (WebView2 так не умеет: его фон всегда
непрозрачный.) Пустые места между плашками сквозные — и для глаза, и для мыши.
Окно живёт в своём потоке со своим циклом сообщений.
"""

import ctypes
import threading
from ctypes import wintypes

from PIL import Image, ImageChops, ImageDraw, ImageFont

import desktop

user32 = ctypes.WinDLL("user32", use_last_error=True)     # свои экземпляры — см. desktop.py
gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)
kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)

LRESULT = ctypes.c_ssize_t
WNDPROC = ctypes.WINFUNCTYPE(LRESULT, wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM)

WS_POPUP = 0x80000000
WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_NOACTIVATE = 0x80000, 0x80, 0x8, 0x08000000
WM_DESTROY, WM_CLOSE, WM_TIMER = 0x2, 0x10, 0x113
WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONUP = 0x200, 0x201, 0x202, 0x205
WM_MOUSEACTIVATE, WM_MOUSELEAVE, WM_DPICHANGED = 0x21, 0x2A3, 0x2E0
MA_NOACTIVATE, ULW_ALPHA, AC_SRC_ALPHA = 3, 2, 1
SW_HIDE, SW_SHOWNOACTIVATE = 0, 4
TME_LEAVE = 2


class WNDCLASSEXW(ctypes.Structure):
    _fields_ = [("cbSize", wintypes.UINT), ("style", wintypes.UINT), ("lpfnWndProc", WNDPROC),
                ("cbClsExtra", ctypes.c_int), ("cbWndExtra", ctypes.c_int), ("hInstance", wintypes.HINSTANCE),
                ("hIcon", wintypes.HICON), ("hCursor", wintypes.HANDLE), ("hbrBackground", wintypes.HBRUSH),
                ("lpszMenuName", wintypes.LPCWSTR), ("lpszClassName", wintypes.LPCWSTR), ("hIconSm", wintypes.HICON)]


class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [("biSize", wintypes.DWORD), ("biWidth", ctypes.c_long), ("biHeight", ctypes.c_long),
                ("biPlanes", wintypes.WORD), ("biBitCount", wintypes.WORD), ("biCompression", wintypes.DWORD),
                ("biSizeImage", wintypes.DWORD), ("biXPelsPerMeter", ctypes.c_long), ("biYPelsPerMeter", ctypes.c_long),
                ("biClrUsed", wintypes.DWORD), ("biClrImportant", wintypes.DWORD)]


class BLENDFUNCTION(ctypes.Structure):
    _fields_ = [("BlendOp", ctypes.c_ubyte), ("BlendFlags", ctypes.c_ubyte),
                ("SourceConstantAlpha", ctypes.c_ubyte), ("AlphaFormat", ctypes.c_ubyte)]


class TRACKMOUSEEVENT(ctypes.Structure):
    _fields_ = [("cbSize", wintypes.DWORD), ("dwFlags", wintypes.DWORD),
                ("hwndTrack", wintypes.HWND), ("dwHoverTime", wintypes.DWORD)]


user32.DefWindowProcW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
user32.DefWindowProcW.restype = LRESULT
user32.CreateWindowExW.argtypes = [wintypes.DWORD, wintypes.LPCWSTR, wintypes.LPCWSTR, wintypes.DWORD,
                                   ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int,
                                   wintypes.HWND, wintypes.HMENU, wintypes.HINSTANCE, wintypes.LPVOID]
user32.CreateWindowExW.restype = wintypes.HWND
user32.SendMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
user32.SendMessageW.restype = LRESULT
user32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
user32.ShowWindow.argtypes = [wintypes.HWND, ctypes.c_int]
user32.SetTimer.argtypes = [wintypes.HWND, ctypes.c_size_t, wintypes.UINT, ctypes.c_void_p]
user32.SetCapture.argtypes = [wintypes.HWND]
user32.SetWindowPos.argtypes = [wintypes.HWND, wintypes.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, wintypes.UINT]
user32.GetDC.argtypes = [wintypes.HWND]
user32.GetDC.restype = wintypes.HDC
user32.ReleaseDC.argtypes = [wintypes.HWND, wintypes.HDC]
user32.GetDpiForWindow.argtypes = [wintypes.HWND]
user32.UpdateLayeredWindow.argtypes = [wintypes.HWND, wintypes.HDC, ctypes.POINTER(wintypes.POINT), ctypes.POINTER(wintypes.SIZE),
                                       wintypes.HDC, ctypes.POINTER(wintypes.POINT), wintypes.DWORD,
                                       ctypes.POINTER(BLENDFUNCTION), wintypes.DWORD]
user32.LoadCursorW.argtypes = [wintypes.HINSTANCE, ctypes.c_void_p]
user32.LoadCursorW.restype = wintypes.HANDLE
user32.TrackMouseEvent.argtypes = [ctypes.POINTER(TRACKMOUSEEVENT)]
gdi32.CreateCompatibleDC.argtypes = [wintypes.HDC]
gdi32.CreateCompatibleDC.restype = wintypes.HDC
gdi32.CreateDIBSection.argtypes = [wintypes.HDC, ctypes.c_void_p, wintypes.UINT, ctypes.POINTER(ctypes.c_void_p), wintypes.HANDLE, wintypes.DWORD]
gdi32.CreateDIBSection.restype = wintypes.HBITMAP
gdi32.SelectObject.argtypes = [wintypes.HDC, wintypes.HGDIOBJ]
gdi32.SelectObject.restype = wintypes.HGDIOBJ
gdi32.DeleteObject.argtypes = [wintypes.HGDIOBJ]
gdi32.DeleteDC.argtypes = [wintypes.HDC]
kernel32.GetModuleHandleW.restype = wintypes.HMODULE


def _hex(c):
    c = c.lstrip("#")
    return tuple(int(c[i:i + 2], 16) for i in (0, 2, 4))


def _mix(a, b, t):
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


_fonts = {}


def _font(bold, px):
    key = (bold, px)
    if key not in _fonts:
        names = ("segoeuisb.ttf", "segoeuib.ttf", "arialbd.ttf") if bold else ("segoeui.ttf", "arial.ttf")
        for n in names:
            try:
                _fonts[key] = ImageFont.truetype(n, px)
                break
            except OSError:
                continue
        else:
            _fonts[key] = ImageFont.load_default()
    return _fonts[key]


def render(chips, pal, scale, hover=False):
    """chips: [(цвет точки '#rrggbb' | None, подпись | '', значение, единица)] -> RGBA-картинка."""
    dark = pal.get("dark", True)
    s = scale
    chip_bg = (44, 45, 50) if dark else (250, 250, 252)
    if hover:
        chip_bg = _mix(chip_bg, (255, 255, 255) if dark else (0, 0, 0), .07)
    text = _hex(pal.get("text", "#e6e9f2"))
    muted = _mix(chip_bg, text, .66)
    edge = _mix(chip_bg, (255, 255, 255) if dark else (0, 0, 0), .09)
    f_lbl, f_val, f_unit = _font(False, round(12.5 * s)), _font(True, round(13.5 * s)), _font(False, round(11 * s))
    H, R, PAD, GAP, DOT, SP = round(30 * s), round(8 * s), round(3 * s), round(5 * s), round(8 * s), round(6 * s)

    def tw(f, t):
        return f.getlength(t) if t else 0

    widths = []
    for dot, lbl, val, unit in chips:
        w = round(9 * s) + (DOT + SP if dot else 0) + (tw(f_lbl, lbl) + SP if lbl else 0) + tw(f_val, val)
        w += (round(3 * s) + tw(f_unit, unit)) if unit else 0
        widths.append(int(round(w + 11 * s)))
    W = PAD * 2 + sum(widths) + GAP * max(0, len(chips) - 1)
    img = Image.new("RGBA", (max(W, 1), H + PAD * 2), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    x, cy = PAD, PAD + H / 2
    for (dot, lbl, val, unit), w in zip(chips, widths):
        d.rounded_rectangle((x, PAD, x + w - 1, PAD + H - 1), radius=R, fill=chip_bg + (255,), outline=edge + (255,), width=max(1, round(s)))
        cx = x + round(9 * s)
        if dot:
            d.ellipse((cx, cy - DOT / 2, cx + DOT, cy + DOT / 2), fill=_hex(dot) + (255,))
            cx += DOT + SP
        if lbl:
            d.text((cx, cy), lbl, font=f_lbl, fill=muted + (255,), anchor="lm")
            cx += tw(f_lbl, lbl) + SP
        d.text((cx, cy), val, font=f_val, fill=text + (255,), anchor="lm")
        cx += tw(f_val, val)
        if unit:
            d.text((cx + round(3 * s), cy + round(1 * s)), unit, font=f_unit, fill=muted + (255,), anchor="lm")
        x += w + GAP
    return img


class TaskbarStrip(threading.Thread):
    """get_chips() -> (chips, palette); on_click(); on_moved(offset); offset() -> float | None; locked() -> bool.

    Положение хранится как отступ правого края полоски от правого края панели задач в логических
    пикселях (без учёта масштаба). Так полоска встаёт на то же место после перезагрузки, смены
    разрешения или масштаба и перезапуска Проводника. По вертикали — всегда по центру панели.
    """

    def __init__(self, get_chips, on_click, on_moved, offset, enabled, locked=lambda: False):
        super().__init__(daemon=True)
        self.get_chips, self.on_click, self.on_moved, self.offset, self.enabled = get_chips, on_click, on_moved, offset, enabled
        self.locked = locked
        self._drag = None          # (x окна при нажатии, x курсора при нажатии) во время перетаскивания
        self._last_w = 0
        self.hwnd = None
        self._proc = WNDPROC(self._wndproc)    # держим ссылку, иначе сборщик мусора уронит окно
        self._last = None
        self._size = (0, 0)
        self._pos = None
        self._shown = False
        self._press = None
        self._hover = False
        self._dirty = True

    # --- из других потоков ---
    def refresh(self, reset_pos=False):
        self._dirty = True

    def stop(self):
        if self.hwnd:
            user32.PostMessageW(self.hwnd, WM_CLOSE, 0, 0)

    # --- поток окна ---
    def run(self):
        try:
            user32.SetThreadDpiAwarenessContext(ctypes.c_void_p(-4))   # per-monitor v2: честные пиксели
        except Exception:
            pass
        hinst = kernel32.GetModuleHandleW(None)
        wc = WNDCLASSEXW(cbSize=ctypes.sizeof(WNDCLASSEXW), lpfnWndProc=self._proc, hInstance=hinst,
                         hCursor=user32.LoadCursorW(None, ctypes.c_void_p(32512)), lpszClassName="EcoFlowDeskStrip")
        user32.RegisterClassExW(ctypes.byref(wc))
        self.hwnd = user32.CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                                           "EcoFlowDeskStrip", "EcoFlow Taskbar Strip", WS_POPUP,
                                           0, 0, 10, 10, None, None, hinst, None)
        user32.SetTimer(self.hwnd, 1, 1000, None)
        self._tick()
        msg = wintypes.MSG()
        while user32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
            user32.TranslateMessage(ctypes.byref(msg))
            user32.DispatchMessageW(ctypes.byref(msg))

    def _scale(self):
        try:
            return (user32.GetDpiForWindow(self.hwnd) or 96) / 96
        except Exception:
            return 1.0

    def _tick(self):
        try:
            bar, _ = desktop.taskbar_geometry()
            want = self.enabled() and bar is not None and not desktop.fullscreen_app_active()   # при загрузке Windows ждём панель задач
            if not want:
                if self._shown:
                    user32.ShowWindow(self.hwnd, SW_HIDE)
                    self._shown = False
                return
            chips, pal = self.get_chips()
            key = (tuple(chips), tuple(sorted(pal.items())), self._scale(), self._hover)
            if key != self._last or self._dirty or not self._shown:
                self._last, self._dirty = key, False
                self._paint(chips, pal)
            elif self._drag is None:
                pos = self._place_for(*self._size)          # панель задач сдвинулась или сменилось разрешение
                if pos and pos != self._pos:
                    self._move(pos)
            desktop.keep_on_top(self.hwnd)   # панель задач тоже «поверх всех» — возвращаемся наверх
        except Exception:
            import logging
            logging.exception("strip tick")

    def _paint(self, chips, pal):
        img = render(chips, pal, self._scale(), self._hover)
        w, h = img.size
        self._size = (w, h)
        if self._drag is not None and self._pos:
            self._pos = (self._pos[0] + (self._last_w or w) - w, self._pos[1])
        else:
            self._pos = self._place_for(w, h) or self._pos or (100, 100)
        self._last_w = w
        # premultiplied BGRA для UpdateLayeredWindow
        r, g, b, a = img.split()
        r, g, b = (ImageChops.multiply(c, a) for c in (r, g, b))
        data = Image.merge("RGBA", (b, g, r, a)).tobytes()
        bmi = BITMAPINFOHEADER(biSize=ctypes.sizeof(BITMAPINFOHEADER), biWidth=w, biHeight=-h, biPlanes=1, biBitCount=32)
        screen = user32.GetDC(None)
        mem = gdi32.CreateCompatibleDC(screen)
        bits = ctypes.c_void_p()
        bmp = gdi32.CreateDIBSection(mem, ctypes.byref(bmi), 0, ctypes.byref(bits), None, 0)
        ctypes.memmove(bits, data, len(data))
        old = gdi32.SelectObject(mem, bmp)
        blend = BLENDFUNCTION(0, 0, 255, AC_SRC_ALPHA)
        user32.UpdateLayeredWindow(self.hwnd, screen, ctypes.byref(wintypes.POINT(*map(int, self._pos))),
                                   ctypes.byref(wintypes.SIZE(w, h)), mem, ctypes.byref(wintypes.POINT(0, 0)), 0,
                                   ctypes.byref(blend), ULW_ALPHA)
        gdi32.SelectObject(mem, old)
        gdi32.DeleteObject(bmp)
        gdi32.DeleteDC(mem)
        user32.ReleaseDC(None, screen)
        if not self._shown:
            user32.ShowWindow(self.hwnd, SW_SHOWNOACTIVATE)
            self._shown = True

    def _place_for(self, w, h):
        """Где должна стоять полоска шириной w: по сохранённому отступу или у часов."""
        bar, _ = desktop.taskbar_geometry()
        if not bar:
            return None
        off = self.offset()
        if off is None:
            return desktop.default_strip_pos(w, h)
        x = bar.right - round(off * self._scale()) - w
        x = max(bar.left, min(bar.right - w, x))
        y = bar.top + max(0, (bar.bottom - bar.top - h) // 2)
        if bar.bottom - bar.top > bar.right - bar.left:          # вертикальная панель — ставим у нижнего края
            x, y = bar.left + max(0, (bar.right - bar.left - w) // 2), bar.bottom - h - 120
        return int(x), int(y)

    def _move(self, pos):
        self._pos = pos
        user32.SetWindowPos(self.hwnd, None, int(pos[0]), int(pos[1]), 0, 0, 0x1 | 0x4 | 0x10)   # NOSIZE|NOZORDER|NOACTIVATE

    def _wndproc(self, hwnd, msg, wp, lp):
        if msg == WM_TIMER:
            self._tick()
            return 0
        if msg == WM_MOUSEACTIVATE:
            return MA_NOACTIVATE
        if msg == WM_LBUTTONDOWN:
            pt = wintypes.POINT()
            user32.GetCursorPos(ctypes.byref(pt))
            self._press = (pt.x, pt.y)
            user32.SetCapture(hwnd)
            return 0
        if msg == WM_MOUSEMOVE:
            if not self._hover:
                self._hover = True
                user32.TrackMouseEvent(ctypes.byref(TRACKMOUSEEVENT(ctypes.sizeof(TRACKMOUSEEVENT), TME_LEAVE, hwnd, 0)))
                self._tick()
            if self._press:
                pt = wintypes.POINT()
                user32.GetCursorPos(ctypes.byref(pt))
                if self._drag is None and abs(pt.x - self._press[0]) > 4 and not self.locked():
                    self._drag = (self._pos[0], self._press[0])
                if self._drag is not None:
                    bar, _ = desktop.taskbar_geometry()
                    x = self._drag[0] + pt.x - self._drag[1]
                    if bar:
                        x = max(bar.left, min(bar.right - self._size[0], x))
                    self._move((x, self._pos[1]))      # только вдоль панели задач
            return 0
        if msg == WM_MOUSELEAVE:
            self._hover = False
            self._tick()
            return 0
        if msg == WM_LBUTTONUP:
            user32.ReleaseCapture()
            if self._drag is not None:
                self._drag = None
                self._press = None
                bar, _ = desktop.taskbar_geometry()
                if bar:
                    self.on_moved(round((bar.right - (self._pos[0] + self._size[0])) / self._scale(), 1))
            elif self._press:
                self._press = None
                self.on_click()
            return 0
        if msg == WM_RBUTTONUP:
            self.on_click()
            return 0
        if msg == WM_CLOSE:
            user32.DestroyWindow(hwnd)
            return 0
        if msg == WM_DESTROY:
            user32.PostQuitMessage(0)
            return 0
        return user32.DefWindowProcW(hwnd, msg, wp, lp)
