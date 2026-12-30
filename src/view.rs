//! Сырые ключи станции -> понятные значения для окна, полоски и оповещений.

use crate::Flat;
use serde::Serialize;

#[derive(Serialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Charging,
    Discharging,
    Full,
    #[default]
    Idle,
}

type N = Option<f64>;

#[derive(Serialize, Clone, Default, Debug)]
pub struct Port {
    pub w: N,
    pub v: N,
    pub a: N,
    pub hz: N,
    pub on: Option<bool>,
    pub xboost: Option<bool>,
}

#[derive(Serialize, Clone, Default, Debug)]
pub struct Battery {
    pub v: N,
    pub a: N,
    pub w: N,
    pub temp: N,
    pub mos_temp: N,
    pub cell_min_t: N,
    pub cell_max_t: N,
    pub cell_min_v: N,
    pub cell_max_v: N,
    /// напряжения отдельных ячеек, В
    pub cells: Vec<f64>,
    pub cycles: N,
    pub soh: N,
    pub remain_mah: N,
    pub full_mah: N,
    pub design_mah: N,
    /// энергия за всё время работы, Вт·ч
    pub life_in: N,
    pub life_out: N,
}

#[derive(Serialize, Clone, Default, Debug)]
pub struct Temps {
    pub inv: N,
    pub mppt: N,
    pub bat: N,
}

#[derive(Serialize, Clone, Default, Debug)]
pub struct Limits {
    pub max_soc: N,
    pub min_soc: N,
    pub ac_chg_w: N,
    pub reserve: N,
}

#[derive(Serialize, Clone, Default, Debug)]
pub struct View {
    pub soc: N,
    pub mode: Mode,
    pub minutes: N,
    pub energy_wh: N,
    pub capacity_wh: N,
    pub w_in: f64,
    pub w_out: f64,
    pub ac_in: Port,
    pub ac_out: Port,
    pub solar: Port,
    pub usb_a: f64,
    pub usb_c: f64,
    pub car: Port,
    pub battery: Battery,
    pub temps: Temps,
    pub limits: Limits,
    pub fan: N,
    /// ненулевые коды ошибок: (узел, код)
    pub errors: Vec<(&'static str, i64)>,
}

/// Ёмкость по модели: сначала более длинные названия.
#[rustfmt::skip]
const CAPACITIES: &[(&str, f64)] = &[
    ("DELTA 3 MAX", 2048.), ("DELTA 3 ULTRA", 3072.), ("DELTA 3 1500", 1536.), ("DELTA 3", 1024.), ("DELTA 2 MAX", 2048.), ("DELTA 2", 1024.),
    ("DELTA PRO 3", 4096.), ("DELTA PRO ULTRA", 6144.), ("DELTA PRO", 3600.), ("RIVER 2 MAX", 512.), ("RIVER 2 PRO", 768.), ("RIVER 2", 256.),
    ("RIVER 3 PLUS", 286.), ("RIVER 3", 245.),
];

pub fn capacity_of(sn: &str, name: &str) -> N {
    // первые символы SN — если станцию переименовали
    if sn.starts_with("R331") {
        return Some(1024.);
    }
    if sn.starts_with("D3M1") {
        return Some(2048.);
    }
    let name = name.to_uppercase();
    CAPACITIES.iter().find(|c| name.contains(c.0)).map(|c| c.1)
}

/// С этого числа минут (около 99 ч) станция шлёт не время, а «не знаю»: 5999, а DELTA 2 — ещё 5939 и 5938.
const UNKNOWN_MINUTES: f64 = 5900.;

pub fn build(d: &Flat, sn: &str, name: &str) -> Option<View> {
    if d.is_empty() {
        return None;
    }
    let v3 = d.keys().any(|k| k.starts_with("v3.") || k.starts_with("v3bms"));
    let mut v = if v3 { delta3(d) } else { delta2(d) };
    v.capacity_wh = capacity_of(sn, name);
    v.energy_wh = v.capacity_wh.zip(v.soc).map(|(c, s)| (c * s / 100.).round());
    v.mode = mode(&v);
    let station = match v.mode {
        Mode::Charging => v.minutes,
        Mode::Discharging => Get(d)
            .any(&["v3.cms_dsg_rem_time", "v3.bms_dsg_rem_time", "bms_emsStatus.dsgRemainTime"])
            .or_else(|| d.get("pd.remainTime").map(|m| m.abs())),
        _ => None,
    };
    // станция не прислала время или прислала «бесконечность» — считаем по энергии и мощности
    v.minutes = match v.mode {
        Mode::Charging | Mode::Discharging => station.filter(|m| *m > 0. && *m < UNKNOWN_MINUTES).or_else(|| estimate(&v)),
        _ => None,
    };
    Some(v)
}

impl View {
    /// Напряжение сети; ниже 20 В — сети нет.
    pub fn grid_v(&self) -> N {
        self.ac_in.v.filter(|v| *v > 20.)
    }
    /// Частота при включённой сети: (Гц, настоящая ли). DELTA 3 частоту сети не сообщает, тогда это частота её выхода.
    pub fn grid_hz(&self) -> Option<(f64, bool)> {
        self.grid_v()?;
        let out = self.ac_out.hz.filter(|_| self.ac_out.on != Some(false));
        self.ac_in.hz.map(|x| (x, true)).or(out.map(|x| (x, false)))
    }
}

/// Режим батареи. Когда нагрузка питается от сети, вход и выход почти равны, и разница между ними —
/// потери, а не заряд, поэтому при небольшой разнице решает ток самой батареи.
fn mode(v: &View) -> Mode {
    let net = v.w_in - v.w_out;
    let top = v.limits.max_soc.unwrap_or(100.).clamp(50., 100.);
    let full = v.soc.is_some_and(|s| s >= top - 0.5);
    let rest = if full { Mode::Full } else { Mode::Idle };
    if v.w_in <= 2. {
        return if v.w_out > 0. { Mode::Discharging } else { rest };
    }
    if net > 15. && net > v.w_in * 0.12 {
        return if v.soc.is_some_and(|s| s >= 100.) { Mode::Full } else { Mode::Charging };
    }
    if net < -15. && -net > v.w_out * 0.12 {
        return Mode::Discharging;
    }
    let bat = v.battery.w.unwrap_or(net);
    if bat > 6. && !full {
        Mode::Charging
    } else if bat < -6. {
        Mode::Discharging
    } else {
        rest
    }
}

fn estimate(v: &View) -> N {
    let (soc, cap, net) = (v.soc?, v.capacity_wh?, v.w_in - v.w_out);
    if net.abs() <= 5. {
        return None;
    }
    match v.mode {
        Mode::Charging if net > 0. => Some(cap * (v.limits.max_soc.unwrap_or(100.) - soc).max(0.) / 100. / net * 60.),
        Mode::Discharging if net < 0. => Some(cap * (soc - v.limits.min_soc.unwrap_or(0.)).max(0.) / 100. / -net * 60.),
        _ => None,
    }
}

struct Get<'a>(&'a Flat);

impl Get<'_> {
    fn one(&self, k: &str) -> N {
        self.0.get(k).copied()
    }
    fn any(&self, keys: &[&str]) -> N {
        keys.iter().find_map(|k| self.one(k))
    }
    /// Станция шлёт нули в полях, которых у неё нет, — тогда берём следующий источник.
    fn pos(&self, keys: &[&str]) -> N {
        keys.iter().filter_map(|k| self.one(k)).find(|x| *x > 0.)
    }
    fn milli(&self, k: &str) -> N {
        self.one(k).map(|x| x / 1000.)
    }
    fn sum(&self, keys: &[&str]) -> f64 {
        keys.iter().filter_map(|k| self.one(k)).fold(0., |a, x| a + x.abs())
    }
    fn flag(&self, keys: &[&str]) -> Option<bool> {
        self.any(keys).map(|x| x != 0.)
    }
    /// Напряжения ячеек. Облако DELTA 2 порой отдаёт список часовой давности, а крайние значения — свежие,
    /// поэтому список, который с ними не сходится, не показываем.
    fn cells(&self, prefix: &str, lo: N, hi: N) -> Vec<f64> {
        let c: Vec<f64> = (0..64).map_while(|i| self.one(&format!("{prefix}.{i}"))).map(|x| x / 1000.).collect();
        let (min, max) = c.iter().fold((f64::MAX, 0f64), |(a, b), x| (a.min(*x), b.max(*x)));
        let near = |a: f64, b: N| b.is_none_or(|b| (a - b).abs() <= 0.03);
        if min > 0. && near(min, lo) && near(max, hi) { c } else { vec![] }
    }
    fn errors(&self, keys: &[(&'static str, &str)]) -> Vec<(&'static str, i64)> {
        keys.iter().filter_map(|(n, k)| self.one(k).filter(|x| *x != 0.).map(|x| (*n, x as i64))).collect()
    }
}

/// В разных прошивках напряжение приходит в милливольтах или вольтах.
fn volts(x: N) -> N {
    x.map(|x| if x.abs() > 1000. { x / 1000. } else { x })
}
fn ratio(w: N, v: N) -> N {
    w.zip(v).filter(|(_, v)| *v > 5.).map(|(w, v)| w / v)
}
/// Напряжение на пустом солнечном входе — наводка в пару вольт, а не панель.
fn panel(w: N, v: N) -> N {
    v.filter(|v| *v > 8. || w.unwrap_or(0.) > 0.)
}

fn delta3(d: &Flat) -> View {
    let g = Get(d);
    let mut packs: Vec<&str> = d.keys().filter(|k| k.starts_with("v3bms")).filter_map(|k| Some(k.split_once('.')?.0)).collect();
    packs.sort();
    packs.dedup();
    let main = packs.first().copied().unwrap_or("v3bms0");
    let b = |k: &str| format!("{main}.{k}");
    let total = |k: &str| {
        let s: f64 = packs.iter().filter_map(|p| g.one(&format!("{p}.{k}"))).sum();
        (s > 0.).then_some(s)
    };

    let w_in = g.one("v3.pow_in_sum_w").unwrap_or(0.);
    let w_out = g.one("v3.pow_out_sum_w").unwrap_or(0.).abs(); // мощность выходов приходит со знаком минус
    let usb_a = g.sum(&["v3.pow_get_qcusb1", "v3.pow_get_qcusb2"]);
    let usb_c = g.sum(&["v3.pow_get_typec1", "v3.pow_get_typec2", "v3.pow_get_typec3"]);
    let car = g.sum(&["v3.pow_get_12v"]);
    let ac_out = g.one("v3.pow_get_ac_out").map(f64::abs).unwrap_or((w_out - usb_a - usb_c - car).max(0.));
    let flow = |k: &str| g.one(k).map(|f| f as i64 & 2 != 0);
    let ac_on = match (flow("v3.flow_info_ac_out"), flow("v3.flow_info_ac2_out")) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(false) || b.unwrap_or(false)),
    };
    let unplugged = g.one("v3.plug_in_info_ac_in_flag") == Some(0.);
    let v_in = if unplugged { Some(0.) } else { volts(g.one("v3.plug_in_info_ac_in_vol")) };
    let v_out = volts(g.one("v3.plug_in_info_ac_out_vol"));
    let w_acin = g.one("v3.pow_get_ac_in");
    let a_in = g.one("v3.plug_in_info_ac_in_amp").map(f64::abs).or(ratio(w_acin, v_in));
    let sun = match (g.one("v3.pow_get_pv"), g.one("v3.pow_get_pv2")) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0.) + b.unwrap_or(0.)),
    };
    let v_pv = panel(sun, volts(g.one("v3.plug_in_info_pv_vol")));

    // общий заряд — целые проценты; у батареи есть точное значение, берём его, если батарея одна и они сходятся
    let whole = g.any(&["v3.cms_batt_soc", "v3.bms_batt_soc"]);
    let fine = g.one(&b("f32_show_soc")).filter(|f| packs.len() == 1 && whole.is_none_or(|w| (w - f).abs() <= 1.));
    let v_bat = volts(g.pos(&[&b("vol"), "v3.bms_batt_vol", "v3.cms_batt_vol"]));
    // pow_get_bms округляет малые мощности до нуля, поэтому ток — от самой батареи (мА, минус — разряд)
    let amp = g.one(&b("amp")).or(g.one("v3.bms_batt_amp")).map(|x| x / 1000.).or(ratio(g.one("v3.pow_get_bms"), v_bat));
    let temp = g.any(&[&b("temp"), "v3.bms_max_cell_temp"]);
    let cell_min_v = g.pos(&[&b("min_cell_vol"), "v3.bms_min_cell_vol"]).map(|x| x / 1000.);
    let cell_max_v = g.pos(&[&b("max_cell_vol"), "v3.bms_max_cell_vol"]).map(|x| x / 1000.);
    View {
        soc: fine.or(whole),
        minutes: g.any(&["v3.cms_chg_rem_time", "v3.bms_chg_rem_time"]),
        w_in,
        w_out,
        ac_in: Port {
            w: w_acin,
            v: v_in,
            a: if unplugged { Some(0.) } else { a_in },
            hz: g.pos(&["v3.plug_in_info_ac_in_feq"]),
            ..Default::default()
        },
        ac_out: Port {
            w: Some(ac_out),
            v: v_out,
            a: g.one("v3.plug_in_info_ac_out_amp").map(f64::abs).or(ratio(Some(ac_out), v_out)),
            hz: g.pos(&["v3.plug_in_info_ac_out_freq", "v3.ac_out_freq"]),
            on: ac_on,
            xboost: g.flag(&["v3.xboost_en"]),
        },
        solar: Port { w: sun, v: v_pv, a: ratio(g.one("v3.pow_get_pv"), v_pv), ..Default::default() },
        usb_a,
        usb_c,
        car: Port { w: Some(car), on: flow("v3.flow_info_12v"), ..Default::default() },
        battery: Battery {
            v: v_bat,
            a: amp,
            w: amp.zip(v_bat).map(|(a, v)| a * v),
            temp,
            mos_temp: g.pos(&[&b("max_mos_temp")]),
            cell_min_t: g.any(&[&b("min_cell_temp"), "v3.bms_min_cell_temp"]),
            cell_max_t: g.any(&[&b("max_cell_temp"), "v3.bms_max_cell_temp"]),
            cell_min_v,
            cell_max_v,
            cells: g.cells(&b("cell_vol"), cell_min_v, cell_max_v),
            cycles: g.one(&b("cycles")),
            soh: g.pos(&[&b("soh"), &b("real_soh"), "v3.bms_batt_soh"]),
            remain_mah: total("remain_cap").or(g.pos(&["v3.bms_remain_cap"])),
            full_mah: total("full_cap").or(g.pos(&["v3.bms_full_cap"])),
            design_mah: total("design_cap").or(g.pos(&["v3.bms_design_cap"])),
            life_in: total("accu_chg_energy"),
            life_out: total("accu_dsg_energy"),
        },
        temps: Temps { inv: g.any(&["v3.temp_pcs_ac", "v3.temp_pcs_dc"]), mppt: g.one("v3.temp_pv"), bat: temp },
        limits: Limits {
            max_soc: g.pos(&["v3.cms_max_chg_soc"]),
            min_soc: g.one("v3.cms_min_dsg_soc"),
            ac_chg_w: g.pos(&["v3.plug_in_info_ac_in_chg_pow_max"]),
            reserve: g.one("v3.energy_backup_start_soc").filter(|_| g.flag(&["v3.energy_backup_en"]) == Some(true)),
        },
        fan: g.one("v3.pcs_fan_level"),
        errors: g.errors(&[
            ("станция", "v3.pd_err_code"),
            ("батарея", "v3.bms_err_code"),
            ("инвертор", "v3.inv_err_code"),
            ("преобразователь", "v3.dcdc_err_code"),
        ]),
        ..Default::default()
    }
}

fn delta2(d: &Flat) -> View {
    let g = Get(d);
    let v_in = g.milli("inv.acInVol");
    let sun = g.any(&["mppt.inWatts", "pd.chgSunPower"]);
    let (v_bat, amp, temp) = (g.milli("bms_bmsStatus.vol"), g.milli("bms_bmsStatus.amp"), g.one("bms_bmsStatus.temp"));
    let (cell_min_v, cell_max_v) = (g.milli("bms_bmsStatus.minCellVol"), g.milli("bms_bmsStatus.maxCellVol"));
    View {
        soc: g.any(&["bms_bmsStatus.f32ShowSoc", "pd.soc", "bms_emsStatus.f32LcdShowSoc", "bms_bmsStatus.soc"]),
        minutes: g.one("bms_emsStatus.chgRemainTime").or(g.one("pd.remainTime").map(f64::abs)),
        w_in: g.any(&["pd.wattsInSum", "inv.inputWatts"]).unwrap_or(0.),
        w_out: g.any(&["pd.wattsOutSum", "inv.outputWatts"]).unwrap_or(0.),
        ac_in: Port {
            w: g.one("inv.inputWatts"),
            v: v_in,
            // без сети датчик тока показывает наводку
            a: g.milli("inv.acInAmp").map(|a| if v_in.unwrap_or(0.) > 20. { a } else { 0. }),
            hz: g.pos(&["inv.acInFreq"]),
            ..Default::default()
        },
        ac_out: Port {
            w: g.one("inv.outputWatts"),
            v: g.milli("inv.invOutVol"),
            a: g.milli("inv.invOutAmp"),
            hz: g.pos(&["inv.invOutFreq"]),
            on: g.flag(&["pd.acEnabled", "inv.cfgAcEnabled"]),
            xboost: g.flag(&["inv.cfgAcXboost"]),
        },
        solar: Port { w: sun, v: panel(sun, g.milli("mppt.inVol")), a: g.milli("mppt.inAmp"), ..Default::default() },
        usb_a: g.sum(&["pd.usb1Watts", "pd.usb2Watts", "pd.qcUsb1Watts", "pd.qcUsb2Watts"]),
        usb_c: g.sum(&["pd.typec1Watts", "pd.typec2Watts"]),
        car: Port {
            w: Some(g.any(&["pd.carWatts", "mppt.carOutWatts"]).unwrap_or(0.).abs()),
            on: g.flag(&["pd.carState", "mppt.carState"]),
            ..Default::default()
        },
        battery: Battery {
            v: v_bat,
            a: amp,
            w: amp.zip(v_bat).map(|(a, v)| a * v),
            temp,
            mos_temp: g.pos(&["bms_bmsStatus.maxMosTemp"]),
            cell_min_t: g.one("bms_bmsStatus.minCellTemp"),
            cell_max_t: g.one("bms_bmsStatus.maxCellTemp"),
            cell_min_v,
            cell_max_v,
            cells: g.cells("bms_bmsStatus.cellVol", cell_min_v, cell_max_v),
            cycles: g.any(&["bms_bmsStatus.cycles", "bms_bmsInfo.bsmCycles"]),
            soh: g.pos(&["bms_bmsStatus.soh", "bms_bmsInfo.soh"]),
            remain_mah: g.one("bms_bmsStatus.remainCap"),
            full_mah: g.one("bms_bmsStatus.fullCap"),
            design_mah: g.one("bms_bmsStatus.designCap"),
            life_in: g.pos(&["bms_bmsInfo.accuChgEnergy"]),
            life_out: g.pos(&["bms_bmsInfo.accuDsgEnergy"]),
        },
        temps: Temps { inv: g.one("inv.outTemp"), mppt: g.one("mppt.mpptTemp"), bat: temp },
        limits: Limits {
            max_soc: g.pos(&["bms_emsStatus.maxChargeSoc"]),
            min_soc: g.one("bms_emsStatus.minDsgSoc"),
            ac_chg_w: g.pos(&["mppt.cfgChgWatts"]),
            reserve: g.one("pd.bpPowerSoc").filter(|_| g.flag(&["pd.watchIsConfig"]) == Some(true)),
        },
        fan: g.any(&["bms_emsStatus.fanLevel", "inv.fanState"]),
        errors: g.errors(&[
            ("станция", "pd.errCode"),
            ("батарея", "bms_bmsStatus.bmsFault"), // errCode — код состояния: у исправной полной батареи он равен 6
            ("инвертор", "inv.errCode"),
            ("MPPT", "mppt.faultCode"),
        ]),
        ..Default::default()
    }
}

pub fn fmt_dur(sec: f64) -> String {
    let m = (sec / 60.).round() as i64;
    if m < 60 {
        return format!("{} мин", m.max(1));
    }
    let (h, m) = (m / 60, m % 60);
    if h >= 24 {
        format!("{} д {} ч", h / 24, h % 24)
    } else if m > 0 {
        format!("{h} ч {m} мин")
    } else {
        format!("{h} ч")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(x: &[(&str, f64)]) -> Flat {
        x.iter().map(|(k, v)| (k.to_string(), *v)).collect()
    }

    /// Значения живой DELTA 3 Max Plus, питающей нагрузку от сети.
    #[rustfmt::skip]
    fn live() -> Flat {
        flat(&[("v3.pow_in_sum_w", 87.), ("v3.pow_out_sum_w", 85.), ("v3.pow_get_ac_in", 87.), ("v3.pow_get_ac_out", -85.), ("v3.pow_get_bms", 0.),
            ("v3.cms_batt_soc", 99.), ("v3.cms_max_chg_soc", 99.), ("v3.cms_min_dsg_soc", 4.), ("v3.cms_dsg_rem_time", 7905.),
            ("v3.bms_batt_soh", 0.), ("v3.bms_design_cap", 0.), ("v3.plug_in_info_ac_in_flag", 1.), ("v3.plug_in_info_ac_in_feq", 0.),
            ("v3.plug_in_info_ac_in_vol", 221.5), ("v3.plug_in_info_ac_in_amp", 0.805), ("v3.plug_in_info_pv_vol", 3.96), ("v3.pow_get_pv", 0.),
            ("v3.flow_info_ac_out", 14.), ("v3.flow_info_12v", 4.),
            ("v3bms0.vol", 53260.), ("v3bms0.amp", -66.), ("v3bms0.soh", 100.), ("v3bms0.design_cap", 40000.), ("v3bms0.f32_show_soc", 98.95),
            ("v3bms0.cell_vol.0", 3339.), ("v3bms0.cell_vol.1", 3343.)])
    }

    #[test]
    fn full_battery_is_not_an_error() {
        let errors = |fault| {
            let d = flat(&[("pd.soc", 100.), ("bms_bmsStatus.errCode", 6.), ("bms_bmsStatus.allErrCode", 8388672.), ("bms_bmsStatus.bmsFault", fault)]);
            build(&d, "R331X", "").unwrap().errors
        };
        assert!(errors(0.).is_empty());
        assert_eq!(errors(3.), [("батарея", 3)]);
    }

    #[test]
    fn delta3_on_grid() {
        let v = build(&live(), "D3M1X", "").unwrap();
        assert_eq!((v.mode, v.minutes), (Mode::Full, None)); // раньше показывалось «разряжается»
        assert_eq!((v.battery.soh, v.battery.design_mah, v.battery.a), (Some(100.), Some(40000.), Some(-0.066)));
        assert_eq!(v.battery.cells.len(), 2);
        assert_eq!((v.soc, v.ac_in.a, v.ac_in.hz, v.solar.v), (Some(98.95), Some(0.805), None, None));
        assert_eq!((v.ac_out.on, v.car.on), (Some(true), Some(false)));
        assert_eq!(v.grid_hz(), None);
        let mut d = live();
        d.insert("v3.plug_in_info_ac_out_freq".into(), 50.);
        assert_eq!(build(&d, "D3M1X", "").unwrap().grid_hz(), Some((50., false)));
        d.insert("v3.plug_in_info_ac_in_vol".into(), 0.);
        assert_eq!(build(&d, "D3M1X", "").unwrap().grid_hz(), None); // без сети частоту не показываем
    }

    #[test]
    fn delta3_grid_lost_and_back() {
        let mut d = live();
        for (k, x) in [("v3.pow_in_sum_w", 0.), ("v3.pow_get_ac_in", 0.), ("v3.plug_in_info_ac_in_flag", 0.)] {
            d.insert(k.into(), x);
        }
        let v = build(&d, "D3M1X", "").unwrap();
        assert_eq!((v.mode, v.grid_v()), (Mode::Discharging, None)); // сообщение батареи ещё старое
        assert!(v.minutes.unwrap() > 1000.);
        for (k, x) in [("v3.pow_in_sum_w", 900.), ("v3.cms_batt_soc", 60.), ("v3bms0.f32_show_soc", 60.2), ("v3.cms_chg_rem_time", 48.)] {
            d.insert(k.into(), x);
        }
        let v = build(&d, "D3M1X", "").unwrap();
        assert_eq!((v.mode, v.minutes), (Mode::Charging, Some(48.)));
    }

    #[test]
    #[rustfmt::skip]
    fn delta2_on_battery() {
        let v = build(&flat(&[("bms_bmsStatus.f32ShowSoc", 76.29), ("pd.wattsInSum", 0.), ("pd.wattsOutSum", 61.), ("inv.acInVol", 0.), ("inv.acInAmp", 239.),
            ("bms_emsStatus.chgRemainTime", 5939.), ("bms_emsStatus.dsgRemainTime", 562.), ("pd.remainTime", -562.), ("bms_bmsStatus.vol", 52662.),
            ("bms_bmsStatus.amp", -1010.), ("mppt.inVol", 1994.), ("mppt.inWatts", 0.)]), "R331X", "").unwrap();
        assert_eq!((v.mode, v.minutes, v.energy_wh), (Mode::Discharging, Some(562.), Some(781.)));
        assert_eq!((v.ac_in.a, v.solar.v, v.battery.a), (Some(0.), None, Some(-1.01)));
    }

    /// Живая DELTA 2 при 31 % и 77 Вт присылала 5938 минут, и окно показывало четверо суток.
    #[test]
    #[rustfmt::skip]
    fn delta2_unknown_time_is_estimated() {
        let mut d = flat(&[("bms_bmsStatus.f32ShowSoc", 31.17), ("pd.wattsInSum", 0.), ("pd.wattsOutSum", 77.), ("bms_emsStatus.minDsgSoc", 4.),
            ("bms_emsStatus.chgRemainTime", 5939.), ("bms_emsStatus.dsgRemainTime", 5938.), ("pd.remainTime", -5938.)]);
        let v = build(&d, "R331X", "").unwrap();
        assert_eq!((v.mode, v.minutes.map(f64::round)), (Mode::Discharging, Some(217.)));
        d.insert("bms_emsStatus.dsgRemainTime".into(), 210.); // настоящее время станции важнее расчёта
        assert_eq!(build(&d, "R331X", "").unwrap().minutes, Some(210.));
    }

    #[test]
    fn stale_cells_are_hidden() {
        let mut d = live();
        assert_eq!(build(&d, "D3M1X", "").unwrap().battery.cells, [3.339, 3.343]);
        d.insert("v3bms0.min_cell_vol".into(), 3374.);
        assert!(build(&d, "D3M1X", "").unwrap().battery.cells.is_empty());
    }
}
