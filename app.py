"""EcoFlow Desk — виджет для станций EcoFlow (DELTA 2, DELTA 3) в стиле «Рапорт-Контроль»."""

import json
import logging
import math
import os
import random
import re
import sys
import threading
import time
from collections import deque

import webview

import desktop
from ecoflow_client import EcoFlowClient

APP_NAME = "EcoFlow Desk"
CONFIG_DIR = os.path.join(os.environ.get("APPDATA", os.path.expanduser("~")), "EcoFlowDesk")
CONFIG_PATH = os.path.join(CONFIG_DIR, "config.json")
CACHE_PATH = os.path.join(CONFIG_DIR, "last.json")   # последние значения и график — видны сразу при запуске
CAPACITY_WH = 1024             # DELTA 2
# ёмкость по модели: сначала более длинные названия; первые символы SN — если станцию переименовали
CAPACITIES = [("DELTA 3 MAX", 2048), ("DELTA 3 ULTRA", 3072), ("DELTA 3 1500", 1536), ("DELTA 3", 1024),
              ("DELTA 2 MAX", 2048), ("DELTA 2", 1024), ("DELTA PRO 3", 4096), ("DELTA PRO ULTRA", 6144),
              ("DELTA PRO", 3600), ("RIVER 2 MAX", 512), ("RIVER 2 PRO", 768), ("RIVER 2", 256),
              ("RIVER 3 PLUS", 286), ("RIVER 3", 245)]
SN_CAPACITIES = {"R331": 1024, "D3M1": 2048}
HISTORY_STEP = 30              # seconds per history point
HISTORY_POINTS = 24 * 3600 // HISTORY_STEP  # сутки

FULL_SIZE = (440, 900)
MIN_SIZE = (400, 480)
COMPACT_SIZE = (390, 176)

DEFAULT_CONFIG = {
    "email": "", "password": "", "sn": "", "api_host": "api.ecoflow.com",
    "device": "",              # SN станции, открытой в окне; пусто — основная (sn)
    "on_top": False, "compact": False, "x": None, "y": None,
    "theme": "dark",
    "show": {},          # id показателя -> False, если скрыт (по умолчанию всё видно)
    "collapsed": {},           # id раздела -> True, если свёрнут
    "range": 6,                # окно графиков, часов: 1 / 6 / 24
    "order": [],               # порядок разделов (id), перетаскивание мышью
    "notify": {"grid": True, "sound": True},
    "close_to_tray": True,     # «Закрыть» и «Свернуть» прячут окно в область уведомлений
    "start_hidden": False,     # запускаться сразу в трей
    # полоска на панели задач; offset — отступ её правого края от правого края панели (логические px), None — у часов
    "strip": {"enabled": True, "items": ["soc", "in", "out", "vin"], "labels": True, "offset": None, "monitor": None,
              "locked": False, "anim": True, "devices": []},       # devices — SN станций на полоске; пусто — основная
}


def resource(*parts):
    base = getattr(sys, "_MEIPASS", os.path.dirname(os.path.abspath(__file__)))
    return os.path.join(base, *parts)


def load_config():
    cfg = json.loads(json.dumps(DEFAULT_CONFIG))
    try:
        with open(CONFIG_PATH, encoding="utf-8") as f:
            saved = json.load(f)
        strip = {**cfg["strip"], **(saved.pop("strip", None) or {})}
        notify = {**cfg["notify"], **(saved.pop("notify", None) or {})}
        cfg.update(saved)
        if strip.get("offset") is None and strip.get("right") is not None:     # старый формат: абсолютный x
            try:
                bar, _ = desktop.taskbar_geometry()
                if bar:
                    strip["offset"] = max(0, bar.right - strip["right"])
            except Exception:
                pass
        strip.pop("right", None)
        strip.pop("y", None)
        cfg["strip"], cfg["notify"] = strip, notify
    except Exception:
        pass
    if not cfg["sn"]:
        cfg.update(read_env_file())
    return cfg


def save_config(cfg):
    os.makedirs(CONFIG_DIR, exist_ok=True)
    with open(CONFIG_PATH, "w", encoding="utf-8") as f:
        json.dump(cfg, f, ensure_ascii=False, indent=2)


def read_env_file():
    """Подхватить .env (как у ecoflow_exporter) рядом с exe или из переменных окружения."""
    found = {}
    keys = {"DEVICE_SN": "sn", "ECOFLOW_USERNAME": "email",
            "ECOFLOW_PASSWORD": "password", "ECOFLOW_API_HOST": "api_host"}
    exe_dir = os.path.dirname(sys.executable if getattr(sys, "frozen", False) else os.path.abspath(__file__))
    for path in (os.path.join(exe_dir, ".env"), os.path.join(os.getcwd(), ".env")):
        if os.path.isfile(path):
            with open(path, encoding="utf-8") as f:
                for line in f:
                    line = line.strip()
                    if "=" in line and not line.startswith("#"):
                        k, v = line.split("=", 1)
                        if k.strip() in keys:
                            found[keys[k.strip()]] = v.strip().strip('"').strip("'")
            break
    for env, key in keys.items():
        if os.getenv(env):
            found[key] = os.getenv(env)
    return found


# ---------------------------------------------------------------- view model
def num(d, *keys, scale=1.0, default=None):
    for k in keys:
        v = d.get(k)
        if isinstance(v, (int, float)):
            return v * scale
    return default


def capacity_of(sn, name):
    """Ёмкость батареи, Вт·ч, или None для незнакомой модели."""
    cap = SN_CAPACITIES.get((sn or "")[:4])
    return cap or next((c for key, c in CAPACITIES if key in (name or "").upper()), None)


def estimate_minutes(mode, soc, net, cap, floor=0):
    """Время по энергии и мощности — если станция его не прислала. net = вход − выход, Вт."""
    if soc is None or not cap or abs(net) <= 5:
        return None
    if mode == "charging":
        return cap * (100 - soc) / 100 / net * 60
    if mode == "discharging":
        return cap * max(0, soc - floor) / 100 / -net * 60
    return None


def snap_view(snap):
    """Снимок станции -> значения для интерфейса; None, пока данных нет."""
    d = snap["data"]
    if not d:
        return None
    cap = capacity_of(snap.get("sn"), snap.get("name"))
    if any(k.startswith("v3.") for k in d):
        return build_view_v3(d, cap)
    return build_view(d, cap)


def build_view_v3(d, cap):
    """Ключи станций с протоколом protobuf (DELTA 3) -> та же структура, что у DELTA 2."""
    g = lambda *keys, **kw: num(d, *("v3." + k for k in keys), **kw)
    # мощность выходов приходит со знаком минус
    w = lambda *keys: sum(abs(g(k, default=0)) for k in keys)
    # напряжение в разных прошивках — в милливольтах или вольтах
    volts = lambda x: None if x is None else x / 1000 if x > 1000 else x
    packs = sorted({k.split(".")[0] for k in d if k.startswith("v3bms")})
    b = lambda key: d.get(f"{packs[0]}.{key}") if packs else None
    first = lambda *vals: next((x for x in vals if x is not None), None)
    on = lambda flow: None if flow is None else int(int(flow) & 3 in (2, 3))
    amps = lambda watts, v: watts / v if watts is not None and v and v > 5 else None    # ток считаем сами: единицы в прошивках разные

    soc = g("cms_batt_soc", "bms_batt_soc")
    w_in, w_out = g("pow_in_sum_w", default=0), abs(g("pow_out_sum_w", default=0))
    max_soc, min_soc = g("cms_max_chg_soc"), g("cms_min_dsg_soc")
    if soc is not None and soc >= 100 and w_in >= w_out:
        mode = "full"
    elif w_in > w_out + 3:
        mode = "charging"
    else:
        mode = "discharging" if w_out > 0 else "idle"
    mins = g("cms_chg_rem_time", "bms_chg_rem_time") if mode == "charging" else \
        g("cms_dsg_rem_time", "bms_dsg_rem_time") if mode == "discharging" else None
    if mins is not None and not 0 < mins < 5999:
        mins = None
    if mins is None:
        mins = estimate_minutes(mode, soc, w_in - w_out, cap, min_soc or 0)

    sun = g("pow_get_pv"), g("pow_get_pv2")
    sun = None if sun == (None, None) else (sun[0] or 0) + (sun[1] or 0)
    usb_a, usb_c = w("pow_get_qcusb1", "pow_get_qcusb2"), w("pow_get_typec1", "pow_get_typec2", "pow_get_typec3")
    car = w("pow_get_12v")
    ac_out = g("pow_get_ac_out")
    ac_out = abs(ac_out) if ac_out is not None else max(0, w_out - usb_a - usb_c - car)
    ac_flows = [f for f in (on(g("flow_info_ac_out")), on(g("flow_info_ac2_out"))) if f is not None]
    ac_on = max(ac_flows) if ac_flows else None
    v_in, v_out, v_pv = g("plug_in_info_ac_in_vol"), g("plug_in_info_ac_out_vol"), g("plug_in_info_pv_vol")
    v_bat = volts(first(g("bms_batt_vol", "cms_batt_vol"), b("vol")))
    v_in, v_out, v_pv = volts(v_in), volts(v_out), volts(v_pv)
    ac_in = g("pow_get_ac_in")
    plugged = g("plug_in_info_ac_in_flag")
    if v_in is not None and plugged == 0:
        v_in = 0.0
    w_bat = g("pow_get_bms")                    # плюс — заряд, минус — разряд
    mv = lambda x: None if x is None else x / 1000
    return {
        "soc": soc, "mode": mode, "minutes": mins,
        "energy_wh": round(cap * soc / 100) if cap and soc is not None else None, "capacity_wh": cap,
        "w_in": w_in, "w_out": w_out,
        "ac_in": {"w": ac_in, "v": v_in, "a": amps(ac_in, v_in), "hz": g("plug_in_info_ac_in_feq"), "plugged": plugged},
        "ac_out": {"w": ac_out, "v": v_out, "a": amps(ac_out, v_out),
                   "hz": g("plug_in_info_ac_out_freq", "ac_out_freq"), "on": ac_on, "xboost": g("xboost_en")},
        "solar": {"w": sun, "v": v_pv, "a": amps(g("pow_get_pv"), v_pv)},
        "usb_a": usb_a, "usb_c": usb_c,
        "car": {"w": car, "on": on(g("flow_info_12v"))},
        "battery": {
            "v": v_bat, "a": amps(w_bat, v_bat),
            "temp": first(b("temp"), g("bms_max_cell_temp")),
            "cell_min_t": first(g("bms_min_cell_temp"), b("min_cell_temp")),
            "cell_max_t": first(g("bms_max_cell_temp"), b("max_cell_temp")),
            "cell_min_v": mv(first(g("bms_min_cell_vol"), b("min_cell_vol"))),
            "cell_max_v": mv(first(g("bms_max_cell_vol"), b("max_cell_vol"))),
            "cycles": b("cycles"), "soh": first(g("bms_batt_soh"), b("soh")),
            "remain_mah": first(g("bms_remain_cap"), b("remain_cap")),
            "full_mah": first(g("bms_full_cap"), b("full_cap")),
            "design_mah": first(g("bms_design_cap"), b("design_cap")),
        },
        "temps": {"inv": g("temp_pcs_ac", "temp_pcs_dc"), "mppt": g("temp_pv"),
                  "bat": first(b("temp"), g("bms_max_cell_temp"))},
        "limits": {"max_soc": max_soc, "min_soc": min_soc, "ac_chg_w": g("plug_in_info_ac_in_chg_pow_max")},
        "fan": None, "keys": len(d),
    }


def build_view(d, cap=CAPACITY_WH):
    """Сырые ключи DELTA 2 -> понятные значения для интерфейса."""
    soc = num(d, "bms_bmsStatus.f32ShowSoc", "pd.soc", "bms_emsStatus.f32LcdShowSoc", "bms_bmsStatus.soc")
    w_in = num(d, "pd.wattsInSum", "inv.inputWatts", default=0)
    w_out = num(d, "pd.wattsOutSum", "inv.outputWatts", default=0)
    remain = num(d, "pd.remainTime")
    chg_mins = num(d, "bms_emsStatus.chgRemainTime")
    dsg_mins = num(d, "bms_emsStatus.dsgRemainTime")

    if w_in > w_out + 3:
        mode = "charging"
        mins = chg_mins if chg_mins is not None else (abs(remain) if remain else None)
    elif w_out > 0:
        mode = "discharging"
        mins = dsg_mins if dsg_mins is not None else (remain if remain and remain > 0 else None)
    else:
        mode = "idle"
        mins = None
    if soc is not None and soc >= 100 and mode != "discharging":
        mode, mins = "full", None
    if mins is not None and (mins <= 0 or mins >= 5999):
        mins = None
    # если станция не прислала время — оценка по энергии и мощности
    if mins is None:
        mins = estimate_minutes(mode, soc, (w_in - w_out) if mode == "charging" else -w_out, cap,
                                num(d, "bms_emsStatus.minDsgSoc", default=0))

    ac_on = num(d, "pd.acEnabled", "inv.cfgAcEnabled")
    view = {
        "soc": soc,
        "mode": mode,
        "minutes": mins,
        "energy_wh": round(cap * soc / 100) if cap and soc is not None else None,
        "capacity_wh": cap,
        "w_in": w_in,
        "w_out": w_out,
        "ac_in": {"w": num(d, "inv.inputWatts"), "v": num(d, "inv.acInVol", scale=.001),
                  "a": num(d, "inv.acInAmp", scale=.001), "hz": num(d, "inv.acInFreq")},
        "ac_out": {"w": num(d, "inv.outputWatts"), "v": num(d, "inv.invOutVol", scale=.001),
                   "a": num(d, "inv.invOutAmp", scale=.001), "hz": num(d, "inv.invOutFreq"),
                   "on": ac_on, "xboost": num(d, "inv.cfgAcXboost")},
        "solar": {"w": num(d, "mppt.inWatts", "pd.chgSunPower"), "v": num(d, "mppt.inVol", scale=.001),
                  "a": num(d, "mppt.inAmp", scale=.001)},
        "usb_a": (num(d, "pd.usb1Watts", default=0) + num(d, "pd.usb2Watts", default=0)
                  + num(d, "pd.qcUsb1Watts", default=0) + num(d, "pd.qcUsb2Watts", default=0)),
        "usb_c": num(d, "pd.typec1Watts", default=0) + num(d, "pd.typec2Watts", default=0),
        "car": {"w": num(d, "pd.carWatts", "mppt.carOutWatts", default=0), "on": num(d, "pd.carState", "mppt.carState")},
        "battery": {
            "v": num(d, "bms_bmsStatus.vol", scale=.001),
            "a": num(d, "bms_bmsStatus.amp", scale=.001),
            "temp": num(d, "bms_bmsStatus.temp"),
            "cell_min_t": num(d, "bms_bmsStatus.minCellTemp"),
            "cell_max_t": num(d, "bms_bmsStatus.maxCellTemp"),
            "cell_min_v": num(d, "bms_bmsStatus.minCellVol", scale=.001),
            "cell_max_v": num(d, "bms_bmsStatus.maxCellVol", scale=.001),
            "cycles": num(d, "bms_bmsStatus.cycles"),
            "soh": num(d, "bms_bmsStatus.soh"),
            "remain_mah": num(d, "bms_bmsStatus.remainCap"),
            "full_mah": num(d, "bms_bmsStatus.fullCap"),
            "design_mah": num(d, "bms_bmsStatus.designCap"),
        },
        "temps": {"inv": num(d, "inv.outTemp"), "mppt": num(d, "mppt.mpptTemp"),
                  "bat": num(d, "bms_bmsStatus.temp")},
        "limits": {"max_soc": num(d, "bms_emsStatus.maxChargeSoc"),
                   "min_soc": num(d, "bms_emsStatus.minDsgSoc"),
                   "ac_chg_w": num(d, "mppt.cfgChgWatts")},
        "fan": num(d, "bms_emsStatus.fanLevel", "inv.fanState"),
        "keys": len(d),
    }
    return view


def fmt_dur(sec):
    m = int(round(sec / 60))
    if m < 60:
        return f"{max(1, m)} мин"
    h, m = divmod(m, 60)
    if h >= 24:
        return f"{h // 24} д {h % 24} ч"
    return f"{h} ч {m} мин" if m else f"{h} ч"


def history_point(views, now):
    """Сводка за шаг истории: средние мощности, последние значения состояния."""
    def avg(f):
        vals = [x for x in (f(v) for v in views) if x is not None]
        return round(sum(vals) / len(vals), 1) if vals else None
    last = views[-1]
    return {
        "t": int(now),
        "in": avg(lambda v: v["w_in"]), "out": avg(lambda v: v["w_out"]),
        "soc": round(last["soc"], 1) if last["soc"] is not None else None,
        "vin": avg(lambda v: v["ac_in"]["v"]), "hz": avg(lambda v: v["ac_in"]["hz"]), "sun": avg(lambda v: v["solar"]["w"]),
        "ac": avg(lambda v: v["ac_out"]["w"]), "usb": avg(lambda v: (v["usb_a"] or 0) + (v["usb_c"] or 0)),
        "car": avg(lambda v: v["car"]["w"]),
        "tb": last["battery"]["temp"], "ti": last["temps"]["inv"],
    }


class History:
    """Точки за сутки одной станции."""

    def __init__(self):
        self.points = deque(maxlen=HISTORY_POINTS)
        self.rev = 0
        self._acc = []
        self._t = 0

    def add(self, view, now):
        self._acc.append(view)
        if now - self._t >= HISTORY_STEP:
            self.points.append(history_point(self._acc, now))
            self._acc, self._t = [], now
            self.rev += 1


def demo_history(now):
    """Сутки правдоподобных данных для демо: отключения света по графику, зарядка от сети и солнца."""
    pts, soc = [], 70.0
    start = now - HISTORY_POINTS * HISTORY_STEP
    for i in range(HISTORY_POINTS):
        t = start + i * HISTORY_STEP
        hour = time.localtime(t).tm_hour + time.localtime(t).tm_min / 60
        grid = not (6 <= hour < 10 or 16 <= hour < 19.5 or 1 <= hour < 2.5)
        sun = max(0, 160 * math.sin(math.pi * (hour - 7) / 11)) if 7 <= hour <= 18 else 0
        sun *= .75 + .25 * math.sin(i / 7)
        load = 70 + 35 * math.sin(i / 23) + (180 if 18.5 <= hour < 22 else 0) + random.uniform(-8, 8)
        chg = (700 if soc < 99 else 0) if grid else 0
        w_in = chg + sun
        if soc >= 99.5 and grid:
            w_in = load
        soc = max(5, min(100, soc + (w_in - load) * HISTORY_STEP / 3600 / CAPACITY_WH * 100))
        pts.append({"t": int(t), "in": round(w_in, 1), "out": round(load, 1), "soc": round(soc, 1),
                    "vin": round(228 + random.uniform(-4, 4), 1) if grid else 0.0, "hz": 50.0 if grid else 0.0, "sun": round(sun, 1),
                    "ac": round(load * .85, 1), "usb": round(load * .12, 1), "car": round(load * .03, 1),
                    "tb": round(26 + (w_in / 200) + random.uniform(-.4, .4), 1),
                    "ti": round(38 + load / 25 + (w_in / 100), 1)})
    shift = DemoClient().soc - pts[-1]["soc"]          # стыкуем с текущим демо-зарядом
    for p in pts:
        p["soc"] = round(max(5, min(100, p["soc"] + shift)), 1)
    return pts


# ---------------------------------------------------------------- demo data
class DemoClient:
    """Имитация двух станций — для проверки интерфейса без станции (ECOFLOW_DEMO=1)."""
    sn = "R331DEMO00000001"

    def __init__(self):
        self.t0 = time.time()
        self.soc = 63.0

    def start(self):
        pass

    def stop(self):
        pass

    def device_list(self):
        from ecoflow_client import Device
        devs = [Device(self.sn, "DELTA 2"), Device("D3M1DEMO00000002", "DELTA 3 Max Plus", shared=True)]
        for dev in devs:
            dev.soc = self.soc if dev.sn == self.sn else 81
            dev.status = lambda conn: "online"
        return devs

    def snapshot(self, sn=None):
        t = time.time() - self.t0
        if sn == "D3M1DEMO00000002":
            out = 310 + 40 * math.sin(t / 19)
            d = {"cms_batt_soc": 81.0, "pow_in_sum_w": 96.0, "pow_out_sum_w": out, "pow_get_ac_in": 0.0,
                 "pow_get_pv": 96.0, "pow_get_ac_out": -(out - 34), "pow_get_typec1": -22.0, "pow_get_qcusb1": -12.0,
                 "flow_info_ac_out": 14, "plug_in_info_ac_in_flag": 0, "plug_in_info_ac_in_vol": 0.0,
                 "plug_in_info_ac_out_vol": 230.0, "plug_in_info_ac_out_freq": 50, "bms_batt_vol": 52.6,
                 "pow_get_bms": 96 - out, "bms_batt_soh": 100.0, "bms_full_cap": 40000, "bms_remain_cap": 32400,
                 "bms_min_cell_vol": 3288, "bms_max_cell_vol": 3291, "bms_min_cell_temp": 24, "bms_max_cell_temp": 26,
                 "temp_pcs_ac": 37.0, "cms_max_chg_soc": 100, "cms_min_dsg_soc": 10}
            return {"sn": sn, "name": "DELTA 3 Max Plus", "shared": True, "age": 1.0, "status": "online", "error": "",
                    "data": {"v3." + k: v for k, v in d.items()}}
        w_in = max(0, 420 + 180 * math.sin(t / 40) + random.uniform(-15, 15))
        w_out = max(0, 160 + 60 * math.sin(t / 17) + random.uniform(-10, 10))
        self.soc = min(100, max(5, self.soc + (w_in - w_out) / 1024 / 36))
        d = {
            "pd.soc": round(self.soc), "bms_bmsStatus.f32ShowSoc": self.soc,
            "pd.wattsInSum": round(w_in), "pd.wattsOutSum": round(w_out),
            "inv.inputWatts": round(w_in * .7), "inv.outputWatts": round(w_out * .8),
            "inv.acInVol": 228400, "inv.acInAmp": int(w_in * .7 / 228 * 1000), "inv.acInFreq": 50,
            "inv.invOutVol": 229900, "inv.invOutAmp": int(w_out * .8 / 230 * 1000), "inv.invOutFreq": 50,
            "pd.acEnabled": 1, "inv.cfgAcXboost": 1,
            "mppt.inWatts": round(w_in * .3), "mppt.inVol": 38400, "mppt.inAmp": int(w_in * .3 / 38.4 * 1000),
            "pd.usb1Watts": 5, "pd.qcUsb1Watts": 12, "pd.typec1Watts": round(w_out * .12),
            "pd.carWatts": 0, "pd.carState": 0,
            "bms_bmsStatus.vol": 52890, "bms_bmsStatus.amp": int((w_in - w_out) / 52.9 * 1000),
            "bms_bmsStatus.temp": 29, "bms_bmsStatus.minCellTemp": 27, "bms_bmsStatus.maxCellTemp": 30,
            "bms_bmsStatus.minCellVol": 3301, "bms_bmsStatus.maxCellVol": 3307,
            "bms_bmsStatus.cycles": 41, "bms_bmsStatus.soh": 100,
            "bms_bmsStatus.remainCap": int(20000 * self.soc / 100), "bms_bmsStatus.fullCap": 20000,
            "bms_bmsStatus.designCap": 20000,
            "bms_emsStatus.chgRemainTime": int((100 - self.soc) / 100 * 1024 / max(1, w_in - w_out) * 60),
            "bms_emsStatus.dsgRemainTime": 380,
            "bms_emsStatus.maxChargeSoc": 100, "bms_emsStatus.minDsgSoc": 5,
            "mppt.cfgChgWatts": 1200, "inv.outTemp": 41, "mppt.mpptTemp": 33, "bms_emsStatus.fanLevel": 1,
        }
        return {"sn": self.sn, "name": "DELTA 2", "shared": False, "data": d, "age": 1.0, "status": "online", "error": ""}


# ---------------------------------------------------------------- JS API
class Api:
    def __init__(self, demo=False):
        self._demo = demo
        self._cfg = load_config()
        self._client = None
        self._window = None
        self._desk = None            # Desktop: трей и полоска
        self._quitting = False
        self._hist = {}              # SN -> History
        self._lock = threading.Lock()
        self._cache = {} if demo else self._load_cache()
        if demo:
            self._history(DemoClient.sn).points.extend(demo_history(time.time()))
        self._restart_client()
        threading.Thread(target=self._history_loop, daemon=True).start()

    # --- client ---
    def _restart_client(self):
        if self._client:
            self._client.stop()
        self._client = None
        if self._demo:
            self._client = DemoClient()
        elif self._cfg.get("email") and self._cfg.get("password") and self._cfg.get("sn"):
            cache = self._cache if self._cfg["sn"] in self._cache else {}      # другой аккаунт — чужие данные не нужны
            self._client = EcoFlowClient(self._cfg["email"], self._cfg["password"], self._cfg["sn"],
                                        self._cfg.get("api_host") or "api.ecoflow.com", cached=cache)
            self._client.start()

    def _history(self, sn):
        return self._hist.setdefault(sn, History())

    def _selected(self):
        """SN станции, открытой в окне. Если доступ к ней отозван — основная."""
        c, sn = self._client, self._cfg.get("device")
        return sn if c and sn and any(d.sn == sn for d in c.device_list()) else (c.sn if c else "")

    def _load_cache_fresh(self):
        with self._lock:
            self._hist.clear()
            return self._load_cache()

    def _load_cache(self):
        """{sn: {name, shared, data, t}}; история раскладывается по станциям."""
        try:
            with open(CACHE_PATH, encoding="utf-8") as f:
                cache = json.load(f)
            if "devices" not in cache:              # формат до 1.3: одна станция
                cache = {"devices": {cache["sn"]: cache}}
            cutoff = time.time() - HISTORY_POINTS * HISTORY_STEP
            for sn, dev in cache["devices"].items():
                self._history(sn).points.extend(p for p in dev.pop("history", []) if p.get("t", 0) >= cutoff)
            return cache["devices"]
        except Exception:
            return {}

    def _save_cache(self):
        c = self._client
        if not isinstance(c, EcoFlowClient):
            return
        try:
            out = {}
            for dev in c.device_list():
                with c.lock:
                    data = dict(dev.data)
                with self._lock:
                    hist = list(self._history(dev.sn).points)
                out[dev.sn] = {"name": dev.name, "shared": dev.shared, "t": dev.last_update, "data": data, "history": hist}
            if not any(d["data"] for d in out.values()):
                return
            os.makedirs(CONFIG_DIR, exist_ok=True)
            tmp = CACHE_PATH + ".tmp"
            with open(tmp, "w", encoding="utf-8") as f:
                json.dump({"devices": out}, f)
            os.replace(tmp, CACHE_PATH)
        except Exception:
            logging.exception("cache save failed")

    def _history_loop(self):
        last_save = time.time()
        while True:
            time.sleep(5)
            try:
                if time.time() - last_save > 60:
                    self._save_cache()
                    last_save = time.time()
                c = self._client
                for dev in c.device_list() if c else []:
                    snap = c.snapshot(dev.sn)
                    view = snap_view(snap) if snap["status"] == "online" else None
                    if view:
                        with self._lock:
                            self._history(dev.sn).add(view, time.time())
            except Exception:
                logging.exception("history")

    # --- exposed to JS ---
    def get_state(self):
        c = self._client
        if not c:
            return {"configured": False, "status": "setup", "demo": self._demo}
        snap = c.snapshot(self._selected())
        view = snap_view(snap)
        devices = []
        for dev in c.device_list():
            v = view if dev.sn == snap["sn"] else snap_view(c.snapshot(dev.sn))
            soc = v["soc"] if v and v["soc"] is not None else dev.soc
            devices.append({"sn": dev.sn, "name": dev.name, "shared": dev.shared, "soc": soc,
                            "status": dev.status(getattr(c, "status", "online"))})
        return {
            "configured": True, "visible": self._visible(), "demo": self._demo, "status": snap["status"], "error": snap["error"],
            "age": snap["age"], "view": view, "hist_rev": f'{snap["sn"]}:{self._history(snap["sn"]).rev}',
            "sn": snap["sn"], "name": snap["name"], "shared": snap["shared"], "devices": devices,
        }

    def select_device(self, sn):
        """Открыть станцию в окне. Полоска, значок и оповещения остаются за основной."""
        self._cfg["device"] = "" if self._client and sn == self._client.sn else str(sn)
        save_config(self._cfg)
        return True

    def test_notify(self, kind="off"):
        """Кнопка «Показать пример» в настройках."""
        if self._desk:
            self._desk.notify_grid(kind == "on", demo=True)
        return True

    def get_history(self):
        """Точки за сутки, шаг 30 с. JS запрашивает только когда меняется hist_rev."""
        with self._lock:
            return list(self._history(self._selected()).points)

    def get_config(self):
        c = json.loads(json.dumps(self._cfg))
        c["autostart"] = desktop.autostart_enabled()
        c["password"] = "" if not c.get("password") else "••••••••"
        return c

    def save_settings(self, form):
        for k in ("email", "sn", "api_host"):
            if k in form:
                self._cfg[k] = str(form[k]).strip()
        pw = form.get("password", "")
        if pw and pw != "••••••••":
            self._cfg["password"] = pw
        save_config(self._cfg)
        self._save_cache()
        self._cache = self._load_cache_fresh()
        self._cfg["device"] = ""
        self._demo = False
        self._restart_client()
        return True

    def save_prefs(self, prefs):
        """Тема и видимые показатели — без переподключения к станции."""
        if isinstance(prefs.get("collapsed"), dict):
            self._cfg["collapsed"] = {str(k): True for k, v in prefs["collapsed"].items() if v}
        if isinstance(prefs.get("order"), list):
            self._cfg["order"] = [str(x) for x in prefs["order"]][:40]
        if isinstance(prefs.get("notify"), dict):
            for k in ("grid", "sound"):
                if k in prefs["notify"]:
                    self._cfg["notify"][k] = bool(prefs["notify"][k])
        if prefs.get("range") in (1, 6, 24):
            self._cfg["range"] = prefs["range"]
        if "theme" in prefs:
            self._cfg["theme"] = str(prefs["theme"])
        if isinstance(prefs.get("show"), dict):
            self._cfg["show"] = {str(k): bool(v) for k, v in prefs["show"].items()}
        for k in ("close_to_tray", "start_hidden"):
            if k in prefs:
                self._cfg[k] = bool(prefs[k])
        if isinstance(prefs.get("strip"), dict):
            st = self._cfg["strip"]
            for k in ("enabled", "labels", "locked", "anim"):
                if k in prefs["strip"]:
                    st[k] = bool(prefs["strip"][k])
            if isinstance(prefs["strip"].get("items"), list):
                st["items"] = [str(x) for x in prefs["strip"]["items"]]
            if isinstance(prefs["strip"].get("devices"), list):
                st["devices"] = [str(x) for x in prefs["strip"]["devices"]]
            if prefs["strip"].get("reset_pos"):
                st["offset"] = st["monitor"] = None
            if self._desk:
                self._desk.strip_changed()
        if "autostart" in prefs:
            try:
                desktop.set_autostart(bool(prefs["autostart"]))
            except OSError:
                logging.exception("autostart")
        save_config(self._cfg)
        if self._desk:
            self._desk.tray_menu_changed()
        return True

    def set_palette(self, pal):
        """Цвета текущей темы — для полоски на панели задач."""
        if self._desk and isinstance(pal, dict):
            self._desk.set_palette(pal)
        return True

    def set_on_top(self, on):
        self._cfg["on_top"] = bool(on)
        save_config(self._cfg)
        if self._window:
            self._window.on_top = bool(on)
        if self._desk:
            self._desk.tray_menu_changed()
        return self._cfg["on_top"]

    def set_compact(self, on):
        self._cfg["compact"] = bool(on)
        save_config(self._cfg)
        if self._window:
            w, h = COMPACT_SIZE if on else full_size()
            self._window.resize(w, h)
        return self._cfg["compact"]

    def minimize(self):
        if self._cfg.get("close_to_tray", True):
            self.hide_to_tray()
        elif self._window:
            self._window.minimize()

    def close(self):
        if self._cfg.get("close_to_tray", True):
            self.hide_to_tray()
        else:
            self.quit()

    def _visible(self):
        """Видно ли окно. Спрятанная в трей страница сама этого не знает и продолжала бы рисовать анимацию."""
        try:
            return bool(desktop.user32.IsWindowVisible(self._window.native.Handle.ToInt64()))
        except Exception:
            return True

    def hide_to_tray(self):
        self._remember_position()
        if self._window:
            self._window.hide()

    def show_main(self, settings=False):
        if not self._window:
            return
        self._window.show()
        self._window.restore()
        self._window.evaluate_js("Hero.pause(false)")
        if settings:
            self._window.evaluate_js("openSettings()")

    def quit(self):
        self._quitting = True
        self._remember_position()
        if self._desk:
            self._desk.stop()
        for w in list(webview.windows):
            try:
                w.destroy()
            except Exception:
                pass

    def _on_closing(self):
        """Alt+F4 / закрытие из панели задач: в трей, если так настроено."""
        if self._quitting or not self._cfg.get("close_to_tray", True):
            self._quitting = True
            if self._desk:
                self._desk.stop()
            self._remember_position()
            return True
        threading.Thread(target=self.hide_to_tray, daemon=True).start()
        return False

    def _remember_position(self):
        self._save_cache()
        try:
            self._cfg["x"], self._cfg["y"] = self._window.x, self._window.y
            save_config(self._cfg)
        except Exception:
            pass


def full_size():
    """Высота под весь дашборд, но не больше экрана."""
    w, h = FULL_SIZE
    try:
        h = min(h, int(webview.screens[0].height) - 80)
    except Exception:
        pass
    return w, max(MIN_SIZE[1], h)


STRIP_COLS = {"soc": ("Заряд", "done"), "in": ("Вход", "done"), "out": ("Выход", "accent"), "vin": ("Сеть", "recv"),
              "hz": ("Частота", "recv"), "sun": ("Солнце", "warn"), "eta": ("Время", "accent"), "temp": ("Темп.", "p75"),
              "vout": ("AC вых.", "accent"), "amp": ("Ток", "recv")}


def strip_cells(view, pal):
    """Показатели одной станции для полоски: id -> ячейка (см. strip_render.py). view=None — данных нет."""
    none = {"txt": "—", "dim": True}
    if not view:
        return dict.fromkeys(STRIP_COLS, none)
    v = view

    def cell(x, u, d=0, **fx):
        return none if x is None else {"v": x, "d": d, "u": u, **fx}

    def power(w):
        return cell(w, "Вт", **({"fx": "flow", "p": w} if w and w > 2 else {}))

    soc, mode, mins = v["soc"], v["mode"], v["minutes"]
    gv, hz, vo = v["ac_in"]["v"] or 0, v["ac_in"]["hz"] or 0, v["ac_out"]["v"] or 0
    eta = "полная" if mode == "full" else "—" if mins is None else (
        f"{int(mins // 60)}ч {int(mins % 60):02d}м" if mins >= 60 else f"{int(mins)} мин")
    soc_c = pal["done"] if soc is None or soc >= 35 else pal["warn"] if soc >= 15 else pal["late"]
    return {
        "soc": cell(soc, "%", fx="fill", color=soc_c, dir={"charging": 1, "discharging": -1}.get(mode, 0)),
        "in": power(v["w_in"]), "out": power(v["w_out"]), "sun": power(v["solar"]["w"] or 0),
        "vin": {**cell(gv, "В", fx="wave", p=2), "grid": True} if gv > 20 else {"txt": "нет", "dim": True, "grid": False},
        "hz": cell(hz, "Гц", fx="wave", p=4) if gv > 20 and hz else none,
        "eta": {"txt": eta, "dim": eta == "—"},
        "temp": cell(v["battery"]["temp"], "°C"),
        "vout": cell(vo, "В", fx="wave", p=2) if vo > 20 else {"txt": "выкл.", "dim": True},
        "amp": cell(v["battery"]["a"], "А", 1),
    }


def strip_model(stations, named, strip_cfg, pal):
    """stations: [{"sn", "name", "online", "view"}] -> модель полоски."""
    rows = [strip_cells(st["view"], pal) for st in stations]
    cols = [{"id": i, "label": STRIP_COLS[i][0], "color": pal[STRIP_COLS[i][1]], "rows": [row[i] for row in rows]}
            for i in strip_cfg["items"] if i in STRIP_COLS]
    text = None
    if not cols:
        text = "Выберите показатели в настройках"
    elif not named and not stations[0]["view"]:
        text = "EcoFlow: подключение…"
    if text:
        cols = [{"id": "", "label": "", "color": None, "rows": [{"txt": text, "dim": True} for _ in stations]}]
    return {"stations": [{k: st[k] for k in ("sn", "name", "online")} for st in stations], "named": named,
            "labels": bool(strip_cfg["labels"]), "anim": bool(strip_cfg.get("anim", True)), "cols": cols}


def short_name(name):
    """Без хвоста серийного номера, который EcoFlow добавляет к названию: «DELTA 2-1723» -> «DELTA 2»."""
    short = re.sub(r"-\w{4}$", "", name or "") or "EcoFlow"
    return short if len(short) <= 22 else short[:21] + "…"


DEFAULT_PALETTE = {"dark": True, "text": "#e6e9f2", "accent": "#5b8def", "done": "#3fb98a", "late": "#e0697a",
                   "warn": "#d9a83c", "recv": "#9a8ce0", "p75": "#e2873a"}


class Desktop:
    """Значок в области уведомлений и полоска показателей поверх панели задач."""

    def __init__(self, api):
        self.api = api
        self.cfg = api._cfg
        self.palette = dict(DEFAULT_PALETTE)
        self._stop = threading.Event()
        self.tray = desktop.Tray(
            on_open=lambda: api.show_main(), on_quit=api.quit,
            items=[
                ("Показатели на панели задач", self.toggle_strip, lambda: bool(self.cfg["strip"]["enabled"])),
                ("Закрепить полоску на месте", self.toggle_lock, lambda: bool(self.cfg["strip"].get("locked"))),
                ("Поверх всех окон", lambda: api.set_on_top(not self.cfg.get("on_top")), lambda: bool(self.cfg.get("on_top"))),
                ("Настройки…", lambda: api.show_main(settings=True), None),
            ])
        from toast_native import Toaster
        self.toaster = Toaster(on_click=lambda: api.show_main(), palette=lambda: self.palette)
        self._grid = None            # True/False — есть ли сеть; None — ещё не знаем
        self._grid_since = time.time()
        self._grid_pending = None
        from strip_native import TaskbarStrip
        self.strip = TaskbarStrip(
            get_model=self._strip_model,
            on_click=lambda row: threading.Thread(target=self._open_station, args=(row,), daemon=True).start(),
            on_moved=self._moved,
            place=lambda: (self.cfg["strip"].get("offset"), self.cfg["strip"].get("monitor")),
            enabled=lambda: bool(self.cfg["strip"]["enabled"]),
            locked=lambda: bool(self.cfg["strip"].get("locked")),
        )

    def start(self):
        self.tray.start()
        self.strip.start()
        self.toaster.start()
        threading.Thread(target=self._loop, daemon=True).start()

    def stop(self):
        self._stop.set()
        self.strip.stop()
        self.toaster.stop()
        self.tray.stop()

    def set_palette(self, pal):
        self.palette = {**DEFAULT_PALETTE, **{k: pal[k] for k in DEFAULT_PALETTE if k in pal}}
        self.palette["dark"] = bool(pal.get("dark", True))
        self.strip.refresh()

    def _strip_model(self):
        c, st, pal = self.api._client, self.cfg["strip"], self.palette
        snaps = [c.snapshot(sn) for sn in self._strip_stations()] if c else []
        if not snaps:
            return strip_model([{"sn": "", "name": "", "online": False, "view": None}], False, st, pal), pal
        named = len(snaps) > 1 or snaps[0]["sn"] != c.sn       # только основная — имя не нужно
        names = [short_name(snap["name"]) for snap in snaps]
        stations = []
        for snap, name in zip(snaps, names):
            if names.count(name) > 1:                          # две одинаковые модели — различаем по номеру
                name += " " + snap["sn"][-4:]
            stale = named and snap["status"] == "offline"      # не в сети — прочерки вместо старых значений
            stations.append({"sn": snap["sn"], "name": name, "online": snap["status"] == "online",
                             "view": None if stale else snap_view(snap)})
        return strip_model(stations, named, st, pal), pal

    def _strip_stations(self):
        """SN станций на полоске в порядке списка; если ничего не выбрано — основная."""
        c = self.api._client
        want = self.cfg["strip"].get("devices") or []
        return [d.sn for d in c.device_list() if d.sn in want][:3] or [c.sn]

    def _open_station(self, row):
        """Щелчок по полоске открывает окно на той станции, по строке которой щёлкнули."""
        if self.api._client:
            stations = self._strip_stations()
            if len(stations) > 1 or stations[0] != self.api._client.sn:
                self.api.select_device(stations[min(row, len(stations) - 1)])
        self.api.show_main()

    def _moved(self, offset, monitor):
        self.cfg["strip"]["offset"], self.cfg["strip"]["monitor"] = offset, monitor
        save_config(self.cfg)
        logging.info("strip moved: %s, %s px from the taskbar's right edge", monitor, offset)

    def toggle_lock(self):
        self.cfg["strip"]["locked"] = not self.cfg["strip"].get("locked")
        save_config(self.cfg)
        self.tray_menu_changed()

    def strip_changed(self):
        self.strip.refresh()

    def toggle_strip(self):
        self.cfg["strip"]["enabled"] = not self.cfg["strip"]["enabled"]
        save_config(self.cfg)
        self.strip.refresh()
        self.tray_menu_changed()

    def tray_menu_changed(self):
        self.tray.refresh_menu()

    def _loop(self):
        while not self._stop.wait(3.0):
            try:
                self._update_tray()
            except Exception:
                logging.exception("tray update")

    def _update_tray(self):
        c = self.api._client
        if not c:
            self.tray.update(None, "#3fb98a", False, "EcoFlow Desk — не настроено")
            return
        snap = c.snapshot()
        if not snap["data"]:
            self.tray.update(None, "#3fb98a", False, "EcoFlow Desk — подключение…")
            return
        v = snap_view(snap)
        soc = v["soc"]
        color = "#e0697a" if soc is not None and soc < 15 else "#d9a83c" if soc is not None and soc < 35 else "#3fb98a"
        online = snap["status"] == "online"
        mode = {"charging": "заряжается", "discharging": "разряжается", "full": "заряжена", "idle": "ожидание"}[v["mode"]]
        grid = v["ac_in"]["v"] or 0
        name = snap["name"][:24]
        parts = [f"{name}: {round(soc)}%" if soc is not None else name, mode if online else "нет связи",
                 f"вход {round(v['w_in'] or 0)} Вт, выход {round(v['w_out'] or 0)} Вт",
                 (f"сеть {round(grid)} В, {round(v['ac_in']['hz'])} Гц" if v["ac_in"]["hz"] else f"сеть {round(grid)} В")
                 if grid > 20 else "сети нет"]
        self.tray.update(soc, color, online, "\n".join(parts))
        self._watch_grid(v, online)

    # ---- оповещения о сети ----
    def _watch_grid(self, v, online):
        if not online or self.api._demo:
            self._grid_pending = None
            return
        state = (v["ac_in"]["v"] or 0) > 20
        now = time.time()
        if self._grid is None:
            self._grid, self._grid_since = state, now
            return
        if state == self._grid:
            self._grid_pending = None
            return
        if self._grid_pending is None:          # ждём подтверждения, чтобы не реагировать на скачок
            self._grid_pending = now
            return
        if now - self._grid_pending < 5:
            return
        was = now - self._grid_since
        self._grid, self._grid_since, self._grid_pending = state, now, None
        self.notify_grid(state, was=was, view=v)

    def notify_grid(self, on, was=None, view=None, demo=False):
        if not demo and not self.cfg["notify"].get("grid", True):
            return
        if view is None:
            c = self.api._client
            snap = c.snapshot() if c else None
            view = snap_view(snap) if snap else None
        if demo and was is None:
            was = 2 * 3600 + 17 * 60
        soc = view["soc"] if view else None
        chips = []
        if soc is not None:
            chips.append(("Заряд", f"{round(soc)} %"))
        if on:
            title = "Свет появился"
            body = f"Сети не было {fmt_dur(was)}" if was else "Станция снова питается от сети"
            if view and (view["ac_in"]["v"] or 0) > 20:
                chips.append(("Сеть", f"{round(view['ac_in']['v'])} В"))
                if view["ac_in"]["hz"]:
                    chips.append(("Частота", f"{round(view['ac_in']['hz'])} Гц"))
            if view and soc is not None and soc < 99:
                chips.append(("Зарядка", "идёт"))
        else:
            title = "Свет отключили"
            body = "Станция перешла на батарею" + (f" · сеть была {fmt_dur(was)}" if was and was < 7 * 86400 else "")
            out = (view or {}).get("w_out") or 0
            if soc is not None and out > 5 and view["capacity_wh"]:
                chips.append(("Хватит на", fmt_dur(soc / 100 * view["capacity_wh"] / out * 3600)))
            if view:
                chips.append(("Нагрузка", f"{round(out)} Вт"))
        self.toaster.show("on" if on else "off", title, body, chips)
        if self.cfg["notify"].get("sound", True):
            try:
                import winsound
                winsound.PlaySound("SystemNotification" if on else "SystemExclamation",
                                   winsound.SND_ALIAS | winsound.SND_ASYNC | winsound.SND_NODEFAULT)
            except Exception:
                pass


def main():
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(message)s")
    if not desktop.single_instance():
        return
    demo = os.getenv("ECOFLOW_DEMO") == "1" or "--demo" in sys.argv
    api = Api(demo=demo)
    start_hidden = "--tray" in sys.argv or bool(api._cfg.get("start_hidden"))
    w, h = COMPACT_SIZE if api._cfg.get("compact") else full_size()
    window = webview.create_window(
        APP_NAME, resource("ui", "index.html"), js_api=api,
        width=w, height=h, x=api._cfg.get("x"), y=api._cfg.get("y"), hidden=start_hidden,
        frameless=True, easy_drag=False, resizable=True, min_size=COMPACT_SIZE,
        on_top=bool(api._cfg.get("on_top")), background_color="#0d1220",
    )
    api._window = window
    window.events.closing += api._on_closing
    desk = Desktop(api)
    api._desk = desk
    webview.start(desk.start, gui="edgechromium", debug="--debug" in sys.argv)
    desk.stop()
    if api._client:
        api._client.stop()


if __name__ == "__main__":
    main()
