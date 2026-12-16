"""Отрисовка полоски на панели задач: ячейки со значениями одной или нескольких станций.

Одна ячейка — один показатель. Если станций несколько, ячейка делится на строки, по одной
на станцию. Кадр собирается из слоёв: фон и текст рисуются только при изменениях, а каждый
кадр двигаются лишь маленькие готовые картинки, поэтому анимация почти не нагружает процессор.

Модель: {
  "stations": [{"sn", "name", "online"}], "named": bool, "labels": bool, "anim": bool,
  "cols": [{"id", "label", "color", "rows": [ячейка на станцию]}] }
Ячейка: v (число, меняется плавно) или txt, d — знаков после запятой, u — единица, color — цвет эффекта,
fx: "fill" (заливка на v процентов, dir — направление блика), "flow" (бегущий свет, p — ватты),
"wave" (синусоида, p — число периодов).
"""

import math
import time

from PIL import Image, ImageChops, ImageDraw, ImageFont

MAX_ROWS = 3
TWEEN = .7              # секунд на плавную смену числа
FLASH = 3.0             # секунд мигает ячейка сети при отключении и включении света
MIN_DIGITS = {"in": 3, "out": 3, "sun": 3, "vin": 3, "soc": 2, "hz": 2}     # чтобы ячейка не дёргалась
WHITE, BLACK = (255, 255, 255), (0, 0, 0)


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


def _num(v, d):
    return f"{v:,.{d}f}".replace(",", " ").replace(".", ",")


def _tint(color, alpha):
    out = Image.new("RGBA", alpha.size, color + (0,))
    out.putalpha(alpha)
    return out


# ---------------------------------------------------------------- иконки, поле 16×16
def _icon(kind, px, color):
    k = px * 4 / 16
    img = Image.new("L", (px * 4, px * 4), 0)
    d = ImageDraw.Draw(img)
    w = max(1, round(1.6 * k))

    def P(*pts):
        return [(x * k, y * k) for x, y in pts]

    def line(*pts):
        d.line(P(*pts), fill=255, width=w, joint="curve")

    if kind == "soc":
        d.rounded_rectangle(P((1, 4), (13.2, 12)), radius=2 * k, outline=255, width=w)
        d.rectangle(P((14, 6.4), (15.4, 9.6)), fill=255)
        d.rectangle(P((3.2, 6.2), (8.6, 9.8)), fill=255)
    elif kind in ("in", "out"):          # стрелка к станции и от неё
        tip, tail, s = (10, 1.5, -1) if kind == "in" else (2, 10.5, 1)
        line((8, tail), (8, tip))
        line((4.4, tip + s * 3.6), (8, tip), (11.6, tip + s * 3.6))
        line((2, 10.5), (2, 14), (14, 14), (14, 10.5))
    elif kind == "vin":
        d.polygon(P((9.4, .8), (3.4, 9.2), (7.2, 9.2), (6.2, 15.2), (12.6, 6.4), (8.7, 6.4)), fill=255)
    elif kind == "hz":
        line(*[(1 + i * .5, 8 - 5 * math.sin(i / 28 * 2 * math.pi)) for i in range(29)])
    elif kind == "sun":
        d.ellipse(P((4.8, 4.8), (11.2, 11.2)), fill=255)
        for i in range(8):
            c, s = math.cos(i * math.pi / 4), math.sin(i * math.pi / 4)
            line((8 + 5 * c, 8 + 5 * s), (8 + 7.2 * c, 8 + 7.2 * s))
    elif kind == "eta":
        d.ellipse(P((1.4, 1.4), (14.6, 14.6)), outline=255, width=w)
        line((8, 4.4), (8, 8.4), (10.8, 10))
    elif kind == "temp":
        d.rounded_rectangle(P((5.8, 1), (10.2, 11)), radius=2.2 * k, outline=255, width=w)
        d.ellipse(P((4.2, 8.4), (11.8, 15.6)), fill=255)
    elif kind == "vout":
        d.ellipse(P((1.2, 1.2), (14.8, 14.8)), outline=255, width=w)
        d.ellipse(P((4.2, 6.8), (6.6, 9.2)), fill=255)
        d.ellipse(P((9.4, 6.8), (11.8, 9.2)), fill=255)
    elif kind == "amp":
        line((1.5, 8), (4.5, 8), (6.4, 3), (9.4, 13), (11.4, 8), (14.5, 8))
    return _tint(color, img.resize((px, px), Image.LANCZOS))


def _glow(w, h, color, peak, power=2.0):
    """Мягкое пятно света: ярче в середине, к краям сходит на нет."""
    a = Image.new("L", (w, h))
    a.putdata([round(peak * max(0, 1 - abs(2 * (x + .5) / w - 1)) ** power
                     * (1 if h < 6 else max(0, 1 - (2 * (y + .5) / h - 1) ** 2)))
               for y in range(h) for x in range(w)])
    return _tint(color, a)


def _disc(r, color, alpha=255):
    a = Image.new("L", (r * 8, r * 8), 0)
    ImageDraw.Draw(a).ellipse((0, 0, r * 8 - 1, r * 8 - 1), fill=alpha)
    return _tint(color, a.resize((2 * r, 2 * r), Image.LANCZOS))


def _stamp(dst, src, x, y):
    """alpha_composite с обрезкой по краям."""
    x, y = round(x), round(y)
    l, t = max(0, -x), max(0, -y)
    r, b = min(src.width, dst.width - x), min(src.height, dst.height - y)
    if r > l and b > t:
        dst.alpha_composite(src, (x + l, y + t), (l, t, r, b))


class StripPainter:
    def __init__(self):
        self.model, self.pal, self.rows, self.size = None, {}, 1, (1, 1)
        self._layout_key = self._text_key = None
        self._bg = self._text = None
        self._cells = []
        self._tw = {}               # (показатель, SN) -> [от, до, время начала]
        self._flash = {}            # SN -> (время, цвет)
        self._sprites = {}
        self._phase = {}            # накопленная фаза движения, чтобы смена скорости не давала скачка
        self._t = None

    # ---------------------------------------------------------------- данные
    def update(self, model, pal, scale, height, hover=False, now=None):
        """Новые показатели и оформление; height — высота ячейки в логических пикселях."""
        now = time.monotonic() if now is None else now
        old = {}
        if self.model:
            old = {(c["id"], s["sn"]): r for c in self.model["cols"] for s, r in zip(self.model["stations"], c["rows"])}
        self.model, self.pal = model, pal
        self.rows = max(1, min(MAX_ROWS, len(model["stations"])))
        for col in model["cols"]:
            for st, cell in zip(model["stations"], col["rows"]):
                key = (col["id"], st["sn"])
                prev, tw, v = old.get(key), self._tw.get(key), cell.get("v")
                if v is None:
                    self._tw.pop(key, None)
                elif not tw or not model["anim"]:
                    self._tw[key] = [v, v, now]
                elif tw[1] != v:
                    self._tw[key] = [self._value(key, now), v, now]
                if col["id"] == "vin" and prev and None not in (prev.get("grid"), cell.get("grid")) and prev["grid"] != cell["grid"]:
                    self._flash[st["sn"]] = (now, pal["done"] if cell["grid"] else pal["late"])
        self._layout(scale, height, hover)

    def _value(self, key, now):
        a, b, t0 = self._tw[key]
        p = min(1, max(0, (now - t0) / TWEEN))
        return b if p >= 1 else a + (b - a) * (1 - (1 - p) ** 3)

    @property
    def animated(self):
        """Есть ли чему двигаться. Если нет, хватит одного кадра в секунду."""
        if not self.model or not self.model["anim"]:
            return False
        now = time.monotonic()
        return (any(s["online"] for s in self.model["stations"])
                or any(now - t[2] < TWEEN for t in self._tw.values())
                or any(now - t < FLASH for t, _ in self._flash.values()))

    # ---------------------------------------------------------------- раскладка и фон
    def _layout(self, s, height, hover):
        m, n = self.model, self.rows
        dark = self.pal.get("dark", True)
        self.text_c = _hex(self.pal.get("text", "#e6e9f2"))
        base = (36, 39, 48) if dark else (251, 251, 253)
        self.muted = _mix(base, self.text_c, .62)
        self.s, self.H, self.M = s, round(height * s), round(2 * s)
        val_px = {1: 14.5 if m["labels"] else 15.5, 2: 13, 3: 10.5}[n]
        self.f_val, self.f_unit = _font(True, round(val_px * s)), _font(False, round(val_px * .78 * s))
        self.f_lbl = _font(False, round((10 if n == 1 else 9) * s))
        self.f_name = _font(True, round({1: 13, 2: 12, 3: 10}[n] * s))

        def tw(font, text):
            return math.ceil(font.getlength(text)) if text else 0

        def value_text(col, r):
            if r.get("v") is None:
                return r["txt"]
            text = _num(r["v"], r.get("d", 0))
            return "8" * (MIN_DIGITS.get(col["id"], 1) - len(text)) + text

        pad, gap = round(9 * s), round(5 * s)
        cells, x = [], round(3 * s)
        if m["named"]:
            w = pad * 2 + round(14 * s) + max(tw(self.f_name, st["name"]) for st in m["stations"])
            cells.append({"x": x, "w": w, "col": None, "left": pad})
            x += w + gap
        for col in m["cols"]:
            num = max(tw(self.f_val, value_text(col, r)) for r in col["rows"])
            if not col["id"]:                   # просто сообщение
                cells.append({"x": x, "w": num + pad * 2, "col": col, "left": pad, "num": pad + num})
                x += num + pad * 2 + gap
                continue
            icon = round((15 if n > 1 and m["labels"] else 17) * s)
            # несколько станций: иконка с подписью слева, значения строками справа
            lead = max(icon, tw(self.f_lbl, col["label"])) if n > 1 and m["labels"] else icon
            unit = max(tw(self.f_unit, r.get("u")) for r in col["rows"])
            body = num + (round(2.5 * s) + unit if unit else 0)
            if n == 1 and m["labels"]:
                body = max(body, tw(self.f_lbl, col["label"]))
            left = pad + lead + round(7 * s)
            cells.append({"x": x, "w": left + body + pad, "col": col, "icon": icon, "lead": lead, "left": left, "num": left + num})
            x += left + body + pad + gap
        self._cells = cells
        key = (s, self.H, hover, dark, self.text_c, n, m["labels"],
               tuple((c["x"], c["w"], c["col"] and (c["col"]["id"], c["col"]["color"])) for c in cells))
        if key != self._layout_key:
            self._layout_key, self._text_key = key, None
            self._sprites.clear()
            self.size = (x - gap + round(3 * s), self.H + 2 * self.M)
            self._draw_bg(base, dark, hover)

    def _mask(self, w):
        def make():
            a = Image.new("L", (w * 4, self.H * 4), 0)
            ImageDraw.Draw(a).rounded_rectangle((0, 0, w * 4 - 1, self.H * 4 - 1), radius=round(9 * self.s) * 4, fill=255)
            return a.resize((w, self.H), Image.LANCZOS)
        return self._sprite(("mask", w), make)

    def _draw_bg(self, base, dark, hover):
        s, H, n = self.s, self.H, self.rows
        img = Image.new("RGBA", self.size, (0, 0, 0, 0))
        top = _mix(base, WHITE, (.13 if dark else 0) + (.06 if hover and dark else 0))
        bottom = _mix(base, BLACK, .22 if dark else .05 + (.04 if hover else 0))
        rim_ink = WHITE if dark else BLACK
        ramp = Image.linear_gradient("L")               # 0 сверху, 255 снизу

        def gradient(size, a, b):
            return Image.composite(Image.new("RGB", size, b), Image.new("RGB", size, a), ramp.resize(size)).convert("RGBA")

        for c in self._cells:
            w, col, mask = c["w"], c["col"], self._mask(c["w"])
            cell = gradient((w, H), top, bottom)
            color = _hex(col["color"]) if col and col["color"] else None
            if color:                                   # подсветка цветом показателя под иконкой
                _stamp(cell, _glow(round(70 * s), round(H * 1.6), color, 52 if dark else 34), -round(24 * s), -round(H * .3))
            d = ImageDraw.Draw(cell)
            for i in range(1, n):                       # деление ячейки на строки
                y = round(H * i / n)
                d.rectangle((c["left"], y, w - round(9 * s), y + max(1, round(s * .8)) - 1), fill=_mix(base, self.text_c, .16) + (255,))
            # ободок, сверху светлее
            inner, e = Image.new("L", (w * 4, H * 4), 0), round(s * 4)
            ImageDraw.Draw(inner).rounded_rectangle((e, e, w * 4 - 1 - e, H * 4 - 1 - e), radius=round(9 * s) * 4 - e, fill=255)
            edge = gradient((w, H), _mix(base, rim_ink, .30 if dark else .12), _mix(base, rim_ink, .10))
            edge.putalpha(ImageChops.subtract(mask, inner.resize((w, H), Image.LANCZOS)))
            cell.alpha_composite(edge)
            if color:
                icon = _icon(col["id"], c["icon"], _mix(color, WHITE, .12) if dark else color)
                x, y = round(9 * s), (H - c["icon"]) // 2
                if n > 1 and self.model["labels"]:
                    lh = round(10 * s)
                    y = (H - c["icon"] - lh - round(2 * s)) // 2
                    d.text((x + c["lead"] / 2, y + c["icon"] + round(2 * s) + lh / 2), col["label"],
                           font=self.f_lbl, fill=self.muted + (255,), anchor="mm")
                    x += (c["lead"] - c["icon"]) // 2
                _stamp(cell, icon, x, y)
            cell.putalpha(mask)
            img.alpha_composite(cell, (c["x"], self.M))
        self._bg = img

    # ---------------------------------------------------------------- текст
    def _row_y(self, i):
        """Середина строки; последняя чуть выше, чтобы цифры не касались линии у нижнего края."""
        lift = round(2 * self.s) if self.rows > 1 and i == self.rows - 1 else 0
        return self.M + self.H * (i + .5) / self.rows - lift

    def _draw_text(self, now):
        n, H, s = self.rows, self.H, self.s
        strings = []
        for c in self._cells:
            for i, st in enumerate(self.model["stations"][:n]):
                r = c["col"]["rows"][i] if c["col"] else None
                if r is None:
                    strings.append((st["name"], st["online"], ""))
                elif r.get("v") is None:
                    strings.append((r["txt"], not r.get("dim"), r.get("u", "")))
                else:
                    strings.append((_num(self._value((c["col"]["id"], st["sn"]), now), r.get("d", 0)), True, r.get("u", "")))
        key = tuple(strings)
        if key == self._text_key:
            return
        self._text_key = key
        img = Image.new("RGBA", self.size, self.text_c + (0,))
        d = ImageDraw.Draw(img)
        full, dim = self.text_c + (255,), self.muted + (255,)
        it = iter(strings)
        for c in self._cells:
            label_above = n == 1 and self.model["labels"] and c["col"] and c["col"]["id"]
            for i in range(n):
                txt, on, unit = next(it)
                ink, cy = full if on else dim, self._row_y(i)
                if c["col"] is None:
                    d.text((c["x"] + round(23 * s), cy), txt, font=self.f_name, fill=ink, anchor="lm")
                    continue
                x = c["x"] + c["num"]
                if label_above:
                    d.text((c["x"] + c["left"], self.M + H * .27), c["col"]["label"], font=self.f_lbl, fill=dim, anchor="lm")
                    cy = self.M + H * .66
                    x = c["x"] + c["left"] + self.f_val.getlength(txt)
                d.text((x, cy), txt, font=self.f_val, fill=ink, anchor="rm")
                if unit:
                    d.text((x + round(2.5 * s), cy + round(.8 * s)), unit, font=self.f_unit, fill=dim, anchor="lm")
        self._text = img

    # ---------------------------------------------------------------- эффекты
    def _sprite(self, key, make):
        if key not in self._sprites:
            if len(self._sprites) > 200:
                self._sprites.clear()
            self._sprites[key] = make()
        return self._sprites[key]

    def _advance(self, key, speed, dt):
        self._phase[key] = p = (self._phase.get(key, 0) + speed * dt) % 1
        return p

    def _wave(self, w, h, color, waves):
        """Лента синусоиды длиннее ячейки на период: прокручивается сдвигом. -> (картинка, период)."""
        period = w / waves
        full = math.ceil(w + period) + 1
        a = Image.new("L", (full * 4, h * 4), 0)
        pts = [(x, (h / 2 - h * .30 * math.sin(x / 4 / period * 2 * math.pi)) * 4) for x in range(0, full * 4, 3)]
        ImageDraw.Draw(a).line(pts, fill=70, width=round(1.5 * self.s * 4), joint="curve")
        return _tint(color, a.resize((full, h), Image.LANCZOS)), period

    def frame(self, now=None):
        """Готовая картинка кадра (RGBA)."""
        now = time.monotonic() if now is None else now
        dt = 0 if self._t is None else min(.2, max(0, now - self._t))
        self._t = now
        self._draw_text(now)
        img = self._bg.copy()
        for c in self._cells:
            fx = None
            for i, st in enumerate(self.model["stations"][:self.rows]):
                if c["col"] is None:
                    self._dot(img, c["x"] + round(14 * self.s), self._row_y(i), st, now)
                    continue
                r = c["col"]["rows"][i]
                flash = self._flash.get(st["sn"]) if c["col"]["id"] == "vin" else None
                if flash and now - flash[0] >= FLASH:
                    flash = None
                if r.get("fx") or flash:
                    fx = fx or Image.new("RGBA", (c["w"], self.H), (0, 0, 0, 0))
                    self._row_fx(fx, c, i, st, r, flash, now, dt)
            if fx is not None:
                fx.putalpha(ImageChops.multiply(fx.getchannel("A"), self._mask(c["w"])))
                img.alpha_composite(fx, (c["x"], self.M))
        img.alpha_composite(self._text)
        return img

    def _row_fx(self, fx, c, i, st, r, flash, now, dt):
        """Эффект одной строки ячейки. Если станций несколько, иконка с подписью слева остаётся чистой."""
        s, H, n, anim = self.s, self.H, self.rows, self.model["anim"]
        x0 = 0 if n == 1 else c["left"] - round(4 * s)
        y0, w, h = round(H * i / n), c["w"] - x0, round(H * (i + 1) / n) - round(H * i / n)
        key, kind = (c["col"]["id"], st["sn"]), r.get("fx")
        color = _hex(r.get("color") or c["col"]["color"])
        bright, th = _mix(color, WHITE, .45), max(2, round(2 * s))
        if n > 1 and kind in ("fill", "flow"):
            self._row_line(fx, c, i, key, kind, r, color, bright, now, dt)
            kind = None
        row = Image.new("RGBA", (w, h), (0, 0, 0, 0))
        d = ImageDraw.Draw(row)
        if kind in ("fill", "flow"):
            d.rectangle((0, h - th, w, h), fill=color + (60,))
        if kind == "fill":                              # заряд: заливка и яркая полоса снизу на долю заряда
            fw = max(1, round(w * min(1, max(0, self._value(key, now) / 100))))
            layer = Image.new("RGBA", (fw, h), color + (44,))
            ImageDraw.Draw(layer).rectangle((0, h - th, fw, h), fill=color + (235,))
            if anim and r.get("dir"):                   # блик: вправо при зарядке, влево при разрядке
                gw = round(54 * s)
                p = self._advance(key, .42, dt)
                p = p if r["dir"] > 0 else 1 - p
                _stamp(layer, self._sprite(("shine", h, color), lambda: _glow(gw, h, bright, 90)), p * (fw + gw) - gw, 0)
                _stamp(layer, self._sprite(("flow", th, color), lambda: _glow(gw, th, bright, 255, 1.4)), p * (fw + gw) - gw, h - th)
            row.paste(layer, (0, 0))
        elif kind == "flow" and anim:                   # огоньки вдоль нижнего края: больше ватт — быстрее
            gw = round(46 * s)
            p = self._advance(key, min(1.3, .25 + r["p"] / 900), dt)
            light = self._sprite(("flow", th, color), lambda: _glow(gw, th, bright, 255, 1.4))
            halo = self._sprite(("halo", h, color), lambda: _glow(gw, h, color, 60))
            for k in (0, .5):
                x = (p + k) % 1 * (w + gw) - gw
                _stamp(row, halo, x, h * .45)
                _stamp(row, light, x, h - th)
        elif kind == "wave":
            tile, period = self._sprite(("wave", w, h, color, r["p"]), lambda: self._wave(w, h, color, r["p"]))
            off = round((1 - self._advance(key, .55, dt)) * period) if anim else 0
            row.alpha_composite(tile, (0, 0), (off, 0, off + w, h))
            if n > 1:                                   # слева синусоида плавно проявляется, без резкого среза
                row.putalpha(ImageChops.multiply(row.getchannel("A"), self._sprite(("fade", w, h), lambda: self._fade(w, h, left_only=True))))
        if flash:
            t = now - flash[0]
            a = round(150 * (1 - t / FLASH) * (.55 + .45 * math.cos(t * 2 * math.pi * 1.4)))
            row.alpha_composite(Image.new("RGBA", (w, h), _hex(flash[1]) + (max(0, a),)))
        fx.alpha_composite(row, (x0, y0))

    def _fade(self, w, h, left_only=False):
        """Маска: к краям прозрачнее."""
        e = round(10 * self.s)
        a = Image.new("L", (w, 1))
        a.putdata([round(255 * min(1, (x + 1) / e, 1 if left_only else (w - x) / e)) for x in range(w)])
        return a.resize((w, h))

    def _row_line(self, fx, c, i, key, kind, r, color, bright, now, dt):
        """Несколько станций: под цифрами чисто, заряд и мощность показывает тонкая линия под строкой.

        У верхних строк она идёт ровно по разделителю, у последней — вдоль нижнего края ячейки.
        """
        s, n, anim = self.s, self.rows, self.model["anim"]
        x, w, th = c["left"], c["w"] - round(9 * s) - c["left"], max(2, round(1.6 * s))
        y = round(self.H * (i + 1) / n) - th // 2 if i < n - 1 else self.H - th - max(1, round(s))
        line = Image.new("RGBA", (w, th), color + (70,))
        gw = round(34 * s)

        def light():
            return self._sprite(("light", th, color), lambda: _glow(gw, th, bright, 255, 1.4))
        if kind == "fill":
            fw = max(1, round(w * min(1, max(0, self._value(key, now) / 100))))
            bar = Image.new("RGBA", (fw, th), color + (235,))
            if anim and r.get("dir"):
                p = self._advance(key, .42, dt)
                _stamp(bar, light(), (p if r["dir"] > 0 else 1 - p) * (fw + gw) - gw, 0)
            line.paste(bar, (0, 0))
        else:
            if anim:
                p = self._advance(key, min(1.3, .25 + r["p"] / 900), dt)
                for k in (0, .5):
                    _stamp(line, light(), (p + k) % 1 * (w + gw) - gw, 0)
            line.putalpha(ImageChops.multiply(line.getchannel("A"), self._sprite(("fade2", w, th), lambda: self._fade(w, th))))
        fx.alpha_composite(line, (x, y))

    def _dot(self, img, x, y, st, now):
        color = _hex(self.pal["done"]) if st["online"] else self.muted
        r = round((3.6 if self.rows < 3 else 2.8) * self.s)
        if st["online"] and self.model["anim"]:         # расходящееся кольцо
            p = round(now / 2.2 % 1 * 24) / 24
            big = round(r * (1 + 1.5 * p))
            _stamp(img, self._sprite(("ring", big, p, color), lambda: _disc(big, color, round(110 * (1 - p)))), x - big, y - big)
        _stamp(img, self._sprite(("disc", r, color), lambda: _disc(r, color)), x - r, y - r)
