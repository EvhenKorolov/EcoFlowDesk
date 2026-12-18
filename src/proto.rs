//! Разбор protobuf-сообщений станций семейства DELTA 3.
//!
//! Берутся только поля, которые показывает виджет, поэтому хватает небольшого чтения
//! формата без сгенерированных классов. Номера полей — из открытых проектов
//! tolwi/hassio-ecoflow-cloud, foxthefox/ioBroker.ecoflow-mqtt и rabits/ha-ef-ble,
//! сверены с сообщениями живой DELTA 3 Max Plus.
//!
//! Ключи на выходе: "v3.<поле>" и "v3bms<номер батареи>.<поле>".

use crate::Flat;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Float,
    Int,
    List,
}
use Kind::*;

type Table = &'static [(u64, &'static str, Kind)];

/// cmdFunc 254, cmdId 21
#[rustfmt::skip]
const DISPLAY: Table = &[
    (3, "pow_in_sum_w", Float), (4, "pow_out_sum_w", Float), (7, "energy_backup_en", Int), (8, "energy_backup_start_soc", Int),
    (9, "pow_get_qcusb1", Float), (10, "pow_get_qcusb2", Float),
    (11, "pow_get_typec1", Float), (12, "pow_get_typec2", Float), (100, "pow_get_typec3", Float),
    (25, "xboost_en", Int), (30, "pcs_fan_level", Int), (33, "flow_info_12v", Int), (37, "pow_get_12v", Float),
    (54, "pow_get_ac_in", Float), (61, "plug_in_info_ac_in_flag", Int), (62, "plug_in_info_ac_in_feq", Int),
    (70, "pow_get_pv2", Float), (140, "bms_err_code", Int), (158, "pow_get_bms", Float),
    (209, "plug_in_info_ac_in_chg_pow_max", Int), (211, "ac_out_freq", Int), (213, "pd_err_code", Int),
    (242, "bms_batt_soc", Float), (243, "bms_batt_soh", Float), (248, "bms_design_cap", Int),
    (254, "bms_dsg_rem_time", Int), (255, "bms_chg_rem_time", Int), (258, "bms_min_cell_temp", Int), (259, "bms_max_cell_temp", Int),
    (262, "cms_batt_soc", Float), (268, "cms_dsg_rem_time", Int), (269, "cms_chg_rem_time", Int),
    (270, "cms_max_chg_soc", Int), (271, "cms_min_dsg_soc", Int),
    (361, "pow_get_pv", Float), (367, "flow_info_ac_out", Int), (368, "pow_get_ac_out", Float),
    (437, "dcdc_err_code", Int), (450, "inv_err_code", Int), (971, "flow_info_ac2_out", Int),
];
/// cmdFunc 254, cmdId 22
#[rustfmt::skip]
const RUNTIME: Table = &[
    (26, "temp_pcs_dc", Float), (27, "temp_pcs_ac", Float), (60, "plug_in_info_ac_out_freq", Int),
    (67, "plug_in_info_ac_out_vol", Float), (68, "plug_in_info_ac_in_vol", Float),
    (223, "plug_in_info_ac_in_amp", Float), (224, "plug_in_info_ac_out_amp", Float),
    (244, "bms_batt_vol", Float), (245, "bms_batt_amp", Float), (247, "bms_full_cap", Int), (249, "bms_remain_cap", Int),
    (256, "bms_min_cell_vol", Int), (257, "bms_max_cell_vol", Int), (264, "cms_batt_vol", Float),
    (379, "temp_pv", Float), (380, "plug_in_info_pv_vol", Float),
];
/// cmdFunc 32, cmdId 50 — сообщение одной батареи
#[rustfmt::skip]
const BMS: Table = &[
    (1, "num", Int), (7, "vol", Int), (8, "amp", Int), (9, "temp", Int), (11, "design_cap", Int), (12, "remain_cap", Int),
    (13, "full_cap", Int), (14, "cycles", Int), (15, "soh", Int), (16, "max_cell_vol", Int), (17, "min_cell_vol", Int),
    (18, "max_cell_temp", Int), (19, "min_cell_temp", Int), (20, "max_mos_temp", Int), (25, "f32_show_soc", Float),
    (33, "cell_vol", List), (52, "real_soh", Float), (79, "accu_chg_energy", Int), (80, "accu_dsg_energy", Int),
];

#[derive(Debug, PartialEq)]
pub enum Error {
    Offline,
    Bad,
}

enum Val<'a> {
    Int(u64),
    F32(f32),
    Bytes(&'a [u8]),
    Other,
}

struct Reader<'a> {
    buf: &'a [u8],
    i: usize,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, i: 0 }
    }
    fn varint(&mut self) -> Result<u64, Error> {
        let (mut val, mut shift) = (0u64, 0);
        loop {
            let b = *self.buf.get(self.i).ok_or(Error::Bad)?;
            self.i += 1;
            val |= u64::from(b & 0x7f) << shift;
            if b < 0x80 {
                return Ok(val);
            }
            shift += 7;
            if shift > 63 {
                return Err(Error::Bad);
            }
        }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let end = self.i.checked_add(n).ok_or(Error::Bad)?;
        let s = self.buf.get(self.i..end).ok_or(Error::Bad)?;
        self.i = end;
        Ok(s)
    }
    /// Следующее поле: (номер, значение); None — сообщение кончилось.
    fn field(&mut self) -> Result<Option<(u64, Val<'a>)>, Error> {
        if self.i >= self.buf.len() {
            return Ok(None);
        }
        let tag = self.varint()?;
        let val = match tag & 7 {
            0 => Val::Int(self.varint()?),
            1 => {
                self.take(8)?;
                Val::Other
            }
            2 => {
                let n = self.varint()?;
                Val::Bytes(self.take(usize::try_from(n).map_err(|_| Error::Bad)?)?)
            }
            5 => Val::F32(f32::from_le_bytes(self.take(4)?.try_into().unwrap())),
            _ => return Err(Error::Bad),
        };
        Ok(Some((tag >> 3, val)))
    }
}

fn round3(x: f32) -> f64 {
    (f64::from(x) * 1000.).round() / 1000.
}

fn parse(buf: &[u8], table: Table) -> Result<Vec<(String, f64)>, Error> {
    let (mut r, mut out) = (Reader::new(buf), vec![]);
    while let Some((no, val)) = r.field()? {
        let Some(&(_, name, kind)) = table.iter().find(|t| t.0 == no) else { continue };
        match (kind, val) {
            (Float, Val::F32(x)) if x.is_finite() => out.push((name.into(), round3(x))),
            // отрицательные числа приходят как 64 бита
            (Int, Val::Int(x)) => out.push((name.into(), x as i64 as f64)),
            (List, Val::Bytes(b)) => {
                let mut l = Reader::new(b);
                let mut n = 0;
                while l.i < b.len() && n < 64 {
                    out.push((format!("{name}.{n}"), l.varint()? as f64));
                    n += 1;
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

/// Сообщение MQTT -> плоский набор значений. Offline — облако ответило за станцию, что её нет на связи.
pub fn decode(payload: &[u8]) -> Result<Flat, Error> {
    let (mut flat, mut r) = (Flat::new(), Reader::new(payload));
    while let Some((no, val)) = r.field()? {
        let (1, Val::Bytes(head)) = (no, val) else { continue };
        let (mut pdata, mut h) = (None, Reader::new(head));
        let (mut src, mut enc, mut func, mut id, mut seq) = (0, 0, 0, 0, 0);
        while let Some(f) = h.field()? {
            match f {
                (1, Val::Bytes(b)) => pdata = Some(b),
                (2, Val::Int(x)) => src = x,
                (6, Val::Int(x)) => enc = x,
                (8, Val::Int(x)) => func = x,
                (9, Val::Int(x)) => id = x,
                (14, Val::Int(x)) => seq = x,
                (22, Val::Bytes(b"-2")) => return Err(Error::Offline),
                _ => {}
            }
        }
        let table = match (func, id) {
            (254, 21) => DISPLAY,
            (254, 22) => RUNTIME,
            (32, 50) => BMS,
            _ => continue,
        };
        let Some(pdata) = pdata else { continue };
        let key = if enc == 1 && src != 32 { seq as u8 } else { 0 };
        let vals = parse(&pdata.iter().map(|b| b ^ key).collect::<Vec<_>>(), table)?;
        let prefix = if id == 50 {
            format!("v3bms{}.", vals.iter().find(|v| v.0 == "num").map_or(0, |v| v.1 as i64))
        } else {
            "v3.".into()
        };
        flat.extend(vals.into_iter().filter(|v| v.0 != "num").map(|(k, v)| (format!("{prefix}{k}"), v)));
    }
    Ok(flat)
}

fn enc(mut n: u64, out: &mut Vec<u8>) {
    while n > 0x7f {
        out.push(n as u8 & 0x7f | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

/// Запрос «пришли всё», как у мобильного приложения: заголовок без данных.
pub fn get_all_request(now_ms: u64) -> Vec<u8> {
    let mut head = b"\x10\x20\x18\x20\x70".to_vec();
    enc(now_ms & 0x7fff_ffff, &mut head);
    head.extend(b"\xba\x01\x07Android");
    let mut out = vec![0x0a];
    enc(head.len() as u64, &mut out);
    out.extend(head);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(func: u64, id: u64, seq: u64, encrypted: bool, body: &[u8]) -> Vec<u8> {
        let mut h = vec![0x0a];
        enc(body.len() as u64, &mut h);
        h.extend(body.iter().map(|b| if encrypted { b ^ seq as u8 } else { *b }));
        for (tag, v) in [(2u64, 2u64), (6, encrypted as u64), (8, func), (9, id), (14, seq)] {
            enc(tag << 3, &mut h);
            enc(v, &mut h);
        }
        let mut out = vec![0x0a];
        enc(h.len() as u64, &mut out);
        out.extend(h);
        out
    }

    #[test]
    fn bms_negative_current_and_cells() {
        let mut body = vec![8, 0, 8 << 3];
        enc(-66i64 as u64, &mut body);
        body.extend([0x8a, 0x02, 4]); // поле 33, список
        enc(3339, &mut body);
        enc(3338, &mut body);
        for e in [false, true] {
            let f = decode(&msg(32, 50, 0x1234, e, &body)).unwrap();
            assert_eq!(f["v3bms0.amp"], -66.);
            assert_eq!((f["v3bms0.cell_vol.0"], f["v3bms0.cell_vol.1"]), (3339., 3338.));
        }
    }

    #[test]
    fn broken_input_is_an_error_not_a_panic() {
        let good = msg(254, 21, 7, true, &[0x1d, 0, 0, 0xae, 0x42]);
        assert_eq!(decode(&good).unwrap()["v3.pow_in_sum_w"], 87.);
        for n in 1..good.len() {
            let _ = decode(&good[..n]);
        }
        assert_eq!(decode(&[0x0a, 5, 0xb2, 0x01, 2, b'-', b'2']), Err(Error::Offline));
        let _ = decode(&[0xff; 40]);
        let _ = decode(&[0x0a, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f]);
    }
}
