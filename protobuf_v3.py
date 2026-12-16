"""Decoder for stations that talk protobuf instead of JSON (DELTA 3 family).

Only the fields the widget shows are listed, so a small wire-format reader is
enough and no generated classes or protobuf runtime are needed. Field numbers
match public projects: tolwi/hassio-ecoflow-cloud, foxthefox/ioBroker.ecoflow-mqtt
and rabits/ha-ef-ble.

Keys come out as "v3.<field>" and "v3bms<pack number>.<field>".
"""

import struct
import time

F, U, I = "float", "uint", "int"          # wire types the values are read as

DISPLAY = {     # cmdFunc 254, cmdId 21
    3: ("pow_in_sum_w", F), 4: ("pow_out_sum_w", F),
    9: ("pow_get_qcusb1", F), 10: ("pow_get_qcusb2", F),
    11: ("pow_get_typec1", F), 12: ("pow_get_typec2", F), 100: ("pow_get_typec3", F),
    25: ("xboost_en", U), 33: ("flow_info_12v", U), 37: ("pow_get_12v", F),
    53: ("pow_get_ac", F), 54: ("pow_get_ac_in", F),
    61: ("plug_in_info_ac_in_flag", U), 62: ("plug_in_info_ac_in_feq", U),
    70: ("pow_get_pv2", F), 158: ("pow_get_bms", F),
    209: ("plug_in_info_ac_in_chg_pow_max", U), 211: ("ac_out_freq", U),
    242: ("bms_batt_soc", F), 243: ("bms_batt_soh", F), 248: ("bms_design_cap", U),
    254: ("bms_dsg_rem_time", U), 255: ("bms_chg_rem_time", U),
    258: ("bms_min_cell_temp", I), 259: ("bms_max_cell_temp", I),
    262: ("cms_batt_soc", F), 268: ("cms_dsg_rem_time", U), 269: ("cms_chg_rem_time", U),
    270: ("cms_max_chg_soc", U), 271: ("cms_min_dsg_soc", U),
    361: ("pow_get_pv", F), 367: ("flow_info_ac_out", U), 368: ("pow_get_ac_out", F),
    971: ("flow_info_ac2_out", U),
}
RUNTIME = {     # cmdFunc 254, cmdId 22
    26: ("temp_pcs_dc", F), 27: ("temp_pcs_ac", F), 60: ("plug_in_info_ac_out_freq", U),
    67: ("plug_in_info_ac_out_vol", F), 68: ("plug_in_info_ac_in_vol", F),
    244: ("bms_batt_vol", F), 247: ("bms_full_cap", U), 249: ("bms_remain_cap", U),
    256: ("bms_min_cell_vol", U), 257: ("bms_max_cell_vol", U), 264: ("cms_batt_vol", F),
    379: ("temp_pv", F), 380: ("plug_in_info_pv_vol", F),
}
BMS = {         # cmdFunc 32, cmdId 50
    1: ("num", U), 7: ("vol", U), 9: ("temp", I), 11: ("design_cap", U), 12: ("remain_cap", U),
    13: ("full_cap", U), 14: ("cycles", U), 15: ("soh", U), 16: ("max_cell_vol", U), 17: ("min_cell_vol", U),
    18: ("max_cell_temp", I), 19: ("min_cell_temp", I),
}
MESSAGES = {(254, 21): DISPLAY, (254, 22): RUNTIME, (32, 50): BMS}

# header fields
PDATA, SRC, ENC_TYPE, CMD_FUNC, CMD_ID, SEQ, CODE = 1, 2, 6, 8, 9, 14, 22


class Offline(Exception):
    """The cloud answered for the station: it is not connected."""


def _varint(buf, i):
    val = shift = 0
    while True:
        b = buf[i]
        i += 1
        val |= (b & 0x7F) << shift
        if b < 0x80:
            return val, i
        shift += 7
        if shift > 63:
            raise ValueError("varint")


def fields(buf):
    """Yield (field number, wire type, value) for one protobuf message."""
    i = 0
    while i < len(buf):
        tag, i = _varint(buf, i)
        wt = tag & 7
        if wt == 0:
            val, i = _varint(buf, i)
        elif wt in (1, 5):
            size = 8 if wt == 1 else 4
            val, i = buf[i:i + size], i + size
        elif wt == 2:
            size, i = _varint(buf, i)
            val, i = buf[i:i + size], i + size
        else:
            raise ValueError(f"wire type {wt}")
        if i > len(buf):
            raise ValueError("truncated")
        yield tag >> 3, wt, val


def _parse(buf, table):
    out = {}
    for no, wt, val in fields(buf):
        if no not in table:
            continue
        name, kind = table[no]
        if kind == F and wt == 5:
            out[name] = round(struct.unpack("<f", val)[0], 3)
        elif kind != F and wt == 0:
            out[name] = val - (1 << 64) if kind == I and val >= 1 << 63 else val
    return out


def decode(payload):
    """Raw MQTT payload -> flat dict. Raises Offline on the cloud's "-2" answer."""
    flat = {}
    for no, wt, head in fields(payload):
        if no != 1 or wt != 2:
            continue
        h = {n: v for n, _, v in fields(head)}
        if h.get(CODE) == b"-2":
            raise Offline
        table = MESSAGES.get((h.get(CMD_FUNC), h.get(CMD_ID)))
        pdata = h.get(PDATA)
        if not table or not isinstance(pdata, bytes):
            continue
        if h.get(ENC_TYPE) == 1 and h.get(SRC) != 32:
            key = h.get(SEQ, 0) & 0xFF
            pdata = bytes(b ^ key for b in pdata)
        vals = _parse(pdata, table)
        prefix = f"v3bms{vals.pop('num', 0)}." if table is BMS else "v3."
        flat.update({prefix + k: v for k, v in vals.items()})
    return flat


def _enc(n):
    out = bytearray()
    while n > 0x7F:
        out.append(n & 0x7F | 0x80)
        n >>= 7
    return bytes(out) + bytes([n])


def get_all_request():
    """The phone app's "send everything" request: a header with no data."""
    head = b"\x10\x20\x18\x20\x70" + _enc(int(time.time() * 1000) & 0x7FFFFFFF) + b"\xba\x01\x07Android"
    return b"\x0a" + _enc(len(head)) + head
