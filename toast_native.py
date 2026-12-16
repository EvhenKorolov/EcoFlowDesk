"""Анимированные оповещения в углу экрана (сеть пропала / появилась).

Как и полоска, это нативное layered-окно: карточка рисуется в PIL с попиксельной
прозрачностью. Появляется с выездом снизу и проявлением, вокруг значка расходятся
волны, внизу тает полоса оставшегося времени. Наведение мыши ставит таймер на паузу,
щелчок открывает окно программы, крестик закрывает оповещение.
"""

import ctypes
import math
import queue
import threading
import time
from ctypes import wintypes

from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

from strip_native import (AC_SRC_ALPHA, BITMAPINFOHEADER, BLENDFUNCTION, MA_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE,
                          TME_LEAVE, TRACKMOUSEEVENT, ULW_ALPHA, WM_CLOSE, WM_DESTROY, WM_LBUTTONUP, WM_MOUSEACTIVATE,
                          WM_MOUSELEAVE, WM_MOUSEMOVE, WM_TIMER, WNDCLASSEXW, WNDPROC, WS_EX_LAYERED, WS_EX_NOACTIVATE,
                          WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, gdi32, kernel32, user32)
from strip_render import _font, _hex, _mix

WM_APP_SHOW = 0x8000 + 7
SPI_GETWORKAREA = 0x30
FRAME_MS = 16
SHOW_SECONDS = 9
SS = 3                      # суперсэмплинг для гладких краёв

_icon_font = {}


def _icons(px):
    if px not in _icon_font:
        for n in ("SegoeIcons.ttf", "segmdl2.ttf"):
            try:
                _icon_font[px] = ImageFont.truetype(n, px)
                break
            except OSError:
                continue
        else:
            _icon_font[px] = None
    return _icon_font[px]


def _ease_out(t):
    return 1 - (1 - t) ** 3


def _ease_in(t):
    return t ** 3


class Card:
    """Статичная часть карточки рисуется один раз, анимация — поверх неё каждый кадр."""

    def __init__(self, kind, title, body, chips, pal, scale):
        self.kind, self.s = kind, scale
        s = scale
        dark = pal.get("dark", True)
        self.color = _hex(pal.get("late", "#e0697a")) if kind == "off" else _hex(pal.get("done", "#3fb98a"))
        bg = (30, 33, 44) if dark else (252, 252, 254)
        text = _hex(pal.get("text", "#e6e9f2"))
        if (sum(text) / 3 > 140) != dark:            # текст не подходит к фону — берём стандартный
            text = (230, 233, 242) if dark else (28, 32, 44)
        muted = _mix(bg, text, .62)
        self.W, self.H = round(392 * s), round(118 * s if chips else 92 * s)
        self.M = round(14 * s)                         # поле под тень
        W, H, M = self.W, self.H, self.M
        self.icon_c = (M + round(38 * s), M + round(H / 2 if not chips else 40 * s))
        self.icon_r = round(21 * s)

        k = SS
        big = Image.new("RGBA", ((W + 2 * M) * k, (H + 2 * M) * k), (0, 0, 0, 0))
        # тень
        sh = Image.new("RGBA", big.size, (0, 0, 0, 0))
        ImageDraw.Draw(sh).rounded_rectangle((M * k, (M + 3 * s) * k, (M + W) * k, (M + H + 3 * s) * k),
                                             radius=14 * s * k, fill=(0, 0, 0, 120 if dark else 60))
        big = Image.alpha_composite(big, sh.filter(ImageFilter.GaussianBlur(8 * s * k)))
        d = ImageDraw.Draw(big)
        box = (M * k, M * k, (M + W) * k - 1, (M + H) * k - 1)
        d.rounded_rectangle(box, radius=14 * s * k, fill=bg + (246,),
                            outline=_mix(bg, (255, 255, 255) if dark else (0, 0, 0), .12) + (255,), width=max(1, round(s * k)))
        # цветное свечение слева
        glow = Image.new("RGBA", big.size, (0, 0, 0, 0))
        cx, cy = self.icon_c
        ImageDraw.Draw(glow).ellipse(((cx - 60 * s) * k, (cy - 60 * s) * k, (cx + 60 * s) * k, (cy + 60 * s) * k),
                                     fill=self.color + (70 if dark else 45,))
        glow = glow.filter(ImageFilter.GaussianBlur(26 * s * k))
        mask = Image.new("L", big.size, 0)
        ImageDraw.Draw(mask).rounded_rectangle(box, radius=14 * s * k, fill=255)
        big.paste(Image.alpha_composite(big, glow), (0, 0), mask)
        d = ImageDraw.Draw(big)
        # кружок значка
        r = self.icon_r
        d.ellipse(((cx - r) * k, (cy - r) * k, (cx + r) * k, (cy + r) * k), fill=self.color + (255,))
        f = _icons(round(22 * s * k))
        if f:
            d.text((cx * k, cy * k), "", font=f, fill=(255, 255, 255, 255), anchor="mm")
            if kind == "off":     # перечёркнутая молния
                w = round(2.6 * s * k)
                d.line(((cx - 11 * s) * k, (cy - 11 * s) * k, (cx + 11 * s) * k, (cy + 11 * s) * k), fill=self.color + (255,), width=w * 3)
                d.line(((cx - 11 * s) * k, (cy - 11 * s) * k, (cx + 11 * s) * k, (cy + 11 * s) * k), fill=(255, 255, 255, 255), width=w)
        # текст
        tx = M + round(72 * s)
        ty = M + round(19 * s)
        d.text((tx * k, ty * k), title, font=_font(True, round(15 * s * k)), fill=text + (255,), anchor="lt")
        bf = _font(False, round(12.5 * s * k))
        room = (M + W - 16 * s - tx) * k
        if bf.getlength(body) > room:
            while body and bf.getlength(body + "…") > room:
                body = body[:-1]
            body = body.rstrip(" ·") + "…"
        d.text((tx * k, (ty + 23 * s) * k), body, font=bf, fill=muted + (255,), anchor="lt")
        # плашки с цифрами
        if chips:
            x, y = tx, ty + round(50 * s)
            cf, vf = _font(False, round(11 * s * k)), _font(True, round(12.5 * s * k))
            chip_bg = _mix(bg, (255, 255, 255) if dark else (0, 0, 0), .07)
            for lbl, val in chips:
                w = (cf.getlength(lbl) + vf.getlength(val)) / k + 21 * s
                if x + w > M + W - 14 * s:
                    break
                d.rounded_rectangle((x * k, y * k, (x + w) * k, (y + 24 * s) * k), radius=7 * s * k, fill=chip_bg + (255,))
                d.text(((x + 8 * s) * k, (y + 12 * s) * k), lbl, font=cf, fill=muted + (255,), anchor="lm")
                d.text(((x + 8 * s) * k + cf.getlength(lbl) + 5 * s * k, (y + 12 * s) * k), val, font=vf, fill=text + (255,), anchor="lm")
                x += w + 6 * s
        # крестик
        self.close_box = (M + W - round(30 * s), M + round(8 * s), M + W - round(8 * s), M + round(30 * s))
        x0, y0, x1, y1 = self.close_box
        c = (x0 + x1) / 2, (y0 + y1) / 2
        q = 4.5 * s
        for a, b in (((c[0] - q, c[1] - q), (c[0] + q, c[1] + q)), ((c[0] - q, c[1] + q), (c[0] + q, c[1] - q))):
            d.line((a[0] * k, a[1] * k, b[0] * k, b[1] * k), fill=muted + (255,), width=round(1.4 * s * k))
        self.base = big.resize((W + 2 * M, H + 2 * M), Image.LANCZOS)
        self.track = _mix(bg, text, .12)
        self.box = (M, M, M + W, M + H)

    def frame(self, t, left):
        """t — секунды с появления, left — доля оставшегося времени."""
        img = self.base.copy()
        s, (cx, cy), r = self.s, self.icon_c, self.icon_r
        over = Image.new("RGBA", img.size, (0, 0, 0, 0))
        d = ImageDraw.Draw(over)
        # расходящиеся волны вокруг значка
        for i in range(2):
            p = ((t * .7) + i * .5) % 1.0
            rr = r + p * 20 * s
            a = int(150 * (1 - p) ** 1.6)
            d.ellipse((cx - rr, cy - rr, cx + rr, cy + rr), outline=self.color + (a,), width=max(1, round(2 * s)))
        # полоса оставшегося времени
        x0, _, x1, y1 = self.box
        y = y1 - round(4 * s)
        pad = round(14 * s)
        d.rounded_rectangle((x0 + pad, y, x1 - pad, y + round(2 * s)), radius=round(s), fill=self.track + (255,))
        if left > 0:
            d.rounded_rectangle((x0 + pad, y, x0 + pad + (x1 - x0 - 2 * pad) * left, y + round(2 * s)), radius=round(s), fill=self.color + (255,))
        return Image.alpha_composite(img, over)


class Toaster(threading.Thread):
    """show(kind, title, body, chips) — из любого потока. on_click() — щелчок по карточке."""

    def __init__(self, on_click, palette):
        super().__init__(daemon=True)
        self.on_click, self.palette = on_click, palette
        self.hwnd = None
        self._proc = WNDPROC(self._wndproc)
        self._q = queue.Queue()
        self._card = None
        self._ready = threading.Event()
        self._hover = False

    def show(self, kind, title, body, chips=()):
        self._q.put((kind, title, body, list(chips)))
        if self._ready.wait(3):
            user32.PostMessageW(self.hwnd, WM_APP_SHOW, 0, 0)

    def stop(self):
        if self.hwnd:
            user32.PostMessageW(self.hwnd, WM_CLOSE, 0, 0)

    def run(self):
        try:
            user32.SetThreadDpiAwarenessContext(ctypes.c_void_p(-4))
        except Exception:
            pass
        hinst = kernel32.GetModuleHandleW(None)
        wc = WNDCLASSEXW(cbSize=ctypes.sizeof(WNDCLASSEXW), lpfnWndProc=self._proc, hInstance=hinst,
                         hCursor=user32.LoadCursorW(None, ctypes.c_void_p(32649)), lpszClassName="EcoFlowDeskToast")
        user32.RegisterClassExW(ctypes.byref(wc))
        self.hwnd = user32.CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                                           "EcoFlowDeskToast", "EcoFlow Desk Notification", WS_POPUP,
                                           0, 0, 10, 10, None, None, hinst, None)
        self._ready.set()
        msg = wintypes.MSG()
        while user32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
            user32.TranslateMessage(ctypes.byref(msg))
            user32.DispatchMessageW(ctypes.byref(msg))

    # --- поток окна ---
    def _start_next(self):
        item = None
        while not self._q.empty():
            item = self._q.get_nowait()        # показываем самое свежее
        if not item:
            return
        kind, title, body, chips = item
        scale = user32.GetDpiForWindow(self.hwnd) / 96 if self.hwnd else 1.0
        try:
            scale = max(1.0, scale)
        except Exception:
            scale = 1.0
        self._card = Card(kind, title, body, chips, self.palette(), scale)
        self._t0 = time.monotonic()
        self._shown_for = 0.0
        self._last = self._t0
        self._closing = None
        wa = wintypes.RECT()
        user32.SystemParametersInfoW(SPI_GETWORKAREA, 0, ctypes.byref(wa), 0)
        w, h = self._card.base.size
        self._dest = (wa.right - w - round(4 * scale), wa.bottom - h - round(4 * scale))
        self._slide = round(40 * scale)
        user32.SetTimer(self.hwnd, 1, FRAME_MS, None)
        self._frame()

    def _frame(self):
        c = self._card
        if not c:
            return
        now = time.monotonic()
        if not self._hover and self._closing is None:
            self._shown_for += now - self._last
        self._last = now
        t = now - self._t0
        left = max(0.0, 1 - self._shown_for / SHOW_SECONDS)
        if left <= 0 and self._closing is None:
            self._closing = now
        if self._closing is not None:
            p = min(1.0, (now - self._closing) / .28)
            alpha, dy, dx = 1 - _ease_in(p), 0, round(_ease_in(p) * 60 * c.s)
            if p >= 1:
                self._hide()
                return
        else:
            p = min(1.0, t / .42)
            alpha, dy, dx = _ease_out(p), round((1 - _ease_out(p)) * self._slide), 0
        img = c.frame(t, left)
        self._push(img, (self._dest[0] + dx, self._dest[1] + dy), int(255 * alpha))

    def _hide(self):
        user32.KillTimer(self.hwnd, 1)
        user32.ShowWindow(self.hwnd, SW_HIDE)
        self._card = None
        self._hover = False
        if not self._q.empty():
            self._start_next()

    def _dismiss(self):
        if self._card and self._closing is None:
            self._closing = time.monotonic()

    def _push(self, img, pos, alpha):
        w, h = img.size
        r, g, b, a = img.split()
        r, g, b = (ImageChops.multiply(ch, a) for ch in (r, g, b))
        data = Image.merge("RGBA", (b, g, r, a)).tobytes()
        bmi = BITMAPINFOHEADER(biSize=ctypes.sizeof(BITMAPINFOHEADER), biWidth=w, biHeight=-h, biPlanes=1, biBitCount=32)
        screen = user32.GetDC(None)
        mem = gdi32.CreateCompatibleDC(screen)
        bits = ctypes.c_void_p()
        bmp = gdi32.CreateDIBSection(mem, ctypes.byref(bmi), 0, ctypes.byref(bits), None, 0)
        ctypes.memmove(bits, data, len(data))
        old = gdi32.SelectObject(mem, bmp)
        blend = BLENDFUNCTION(0, 0, max(0, min(255, alpha)), AC_SRC_ALPHA)
        user32.UpdateLayeredWindow(self.hwnd, screen, ctypes.byref(wintypes.POINT(*map(int, pos))),
                                   ctypes.byref(wintypes.SIZE(w, h)), mem, ctypes.byref(wintypes.POINT(0, 0)), 0,
                                   ctypes.byref(blend), ULW_ALPHA)
        gdi32.SelectObject(mem, old)
        gdi32.DeleteObject(bmp)
        gdi32.DeleteDC(mem)
        user32.ReleaseDC(None, screen)
        user32.ShowWindow(self.hwnd, SW_SHOWNOACTIVATE)

    def _wndproc(self, hwnd, msg, wp, lp):
        if msg == WM_APP_SHOW:
            if self._card:
                user32.KillTimer(hwnd, 1)
                self._card = None
            self._start_next()
            return 0
        if msg == WM_TIMER:
            try:
                self._frame()
            except Exception:
                import logging
                logging.exception("toast frame")
                self._hide()
            return 0
        if msg == WM_MOUSEACTIVATE:
            return MA_NOACTIVATE
        if msg == WM_MOUSEMOVE:
            if not self._hover:
                self._hover = True
                user32.TrackMouseEvent(ctypes.byref(TRACKMOUSEEVENT(ctypes.sizeof(TRACKMOUSEEVENT), TME_LEAVE, hwnd, 0)))
            return 0
        if msg == WM_MOUSELEAVE:
            self._hover = False
            return 0
        if msg == WM_LBUTTONUP:
            x, y = ctypes.c_short(lp & 0xFFFF).value, ctypes.c_short((lp >> 16) & 0xFFFF).value
            c = self._card
            if c:
                x0, y0, x1, y1 = c.close_box
                if not (x0 - 4 <= x <= x1 + 4 and y0 - 4 <= y <= y1 + 4):
                    threading.Thread(target=self.on_click, daemon=True).start()
                self._dismiss()
            return 0
        if msg == WM_CLOSE:
            user32.DestroyWindow(hwnd)
            return 0
        if msg == WM_DESTROY:
            user32.PostQuitMessage(0)
            return 0
        return user32.DefWindowProcW(hwnd, msg, wp, lp)


user32.SystemParametersInfoW.argtypes = [wintypes.UINT, wintypes.UINT, ctypes.c_void_p, wintypes.UINT]
user32.KillTimer.argtypes = [wintypes.HWND, ctypes.c_size_t]
