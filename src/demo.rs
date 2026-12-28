//! Две выдуманные станции — посмотреть программу без аккаунта (`--demo`).

use crate::{
    cloud::{Conn, Snapshot},
    history::{r1, Point, POINTS, STEP},
    now, Flat,
};
use std::f64::consts::{PI, TAU};

pub const SN: &str = "R331DEMO00000001";
const SN2: &str = "D3M1DEMO00000002";

pub struct Demo {
    t0: f64,
}

impl Demo {
    pub fn new() -> Self {
        Self { t0: now() }
    }

    pub fn snapshots(&self) -> Vec<Snapshot> {
        let t = now() - self.t0;
        let snap = |sn: &str, name: &str, shared, data| Snapshot {
            sn: sn.into(),
            name: name.into(),
            shared,
            data,
            last_update: now() - 1.,
            soc: None,
            status: Conn::Online,
            error: String::new(),
        };
        vec![snap(SN, "DELTA 2", false, delta2(t)), snap(SN2, "DELTA 3 Max Plus", true, delta3(t))]
    }
}

fn flat(x: &[(&str, f64)]) -> Flat {
    x.iter().map(|(k, v)| (k.to_string(), *v)).collect()
}

fn soc(t: f64) -> f64 {
    (63. + t * 0.0075).min(100.)
}

#[rustfmt::skip]
fn delta2(t: f64) -> Flat {
    let w_in = 420. + 60. * (t / 40.).sin();
    let w_out = 165. + 25. * (t / 17.).sin();
    let (acin, sun, soc) = (w_in * 0.7, w_in * 0.3, soc(t));
    let mut d = flat(&[
        ("bms_bmsStatus.f32ShowSoc", soc), ("pd.wattsInSum", w_in.round()), ("pd.wattsOutSum", w_out.round()),
        ("inv.inputWatts", acin.round()), ("inv.outputWatts", (w_out * 0.8).round()),
        ("inv.acInVol", 228400.), ("inv.acInAmp", (acin / 0.228).round()), ("inv.acInFreq", 50.),
        ("inv.invOutVol", 229900.), ("inv.invOutAmp", (w_out * 0.8 / 0.23).round()), ("inv.invOutFreq", 50.),
        ("pd.acEnabled", 1.), ("inv.cfgAcXboost", 1.),
        ("mppt.inWatts", sun.round()), ("mppt.inVol", 38400.), ("mppt.inAmp", (sun / 0.0384).round()),
        ("pd.usb1Watts", 5.), ("pd.qcUsb1Watts", 8.), ("pd.typec1Watts", (w_out * 0.12).round()), ("pd.carWatts", 0.), ("pd.carState", 0.),
        ("bms_bmsStatus.vol", 52890.), ("bms_bmsStatus.amp", ((w_in - w_out) / 0.0529).round()),
        ("bms_bmsStatus.temp", 29.), ("bms_bmsStatus.minCellTemp", 27.), ("bms_bmsStatus.maxCellTemp", 30.), ("bms_bmsStatus.maxMosTemp", 33.),
        ("bms_bmsStatus.minCellVol", 3301.), ("bms_bmsStatus.maxCellVol", 3309.),
        ("bms_bmsStatus.cycles", 41.), ("bms_bmsStatus.soh", 100.),
        ("bms_bmsStatus.remainCap", (200. * soc).round()), ("bms_bmsStatus.fullCap", 20000.), ("bms_bmsStatus.designCap", 20000.),
        ("bms_bmsInfo.accuChgEnergy", 45210.), ("bms_bmsInfo.accuDsgEnergy", 41380.),
        ("bms_emsStatus.chgRemainTime", ((100. - soc) / 100. * 1024. / (w_in - w_out) * 60.).round()), ("bms_emsStatus.dsgRemainTime", 380.),
        ("bms_emsStatus.maxChargeSoc", 100.), ("bms_emsStatus.minDsgSoc", 5.),
        ("mppt.cfgChgWatts", 1200.), ("inv.outTemp", 41.), ("mppt.mpptTemp", 33.), ("bms_emsStatus.fanLevel", 1.),
    ]);
    for (i, mv) in [5, 4, 3, 1, 3, 7, 4, 5, 6, 4, 5, 8, 6, 7, 5, 4].iter().enumerate() {
        d.insert(format!("bms_bmsStatus.cellVol.{i}"), 3300. + f64::from(*mv));
    }
    d
}

#[rustfmt::skip]
fn delta3(t: f64) -> Flat {
    let out = 310. + 40. * (t / 19.).sin();
    let mut d = flat(&[
        ("v3.cms_batt_soc", 81.), ("v3.pow_in_sum_w", 96.), ("v3.pow_out_sum_w", out.round()), ("v3.pow_get_ac_in", 0.), ("v3.pow_get_pv", 96.),
        ("v3.pow_get_ac_out", -(out - 34.).round()), ("v3.pow_get_typec1", -22.), ("v3.pow_get_qcusb1", -12.), ("v3.flow_info_ac_out", 14.),
        ("v3.xboost_en", 1.), ("v3.plug_in_info_ac_in_flag", 0.), ("v3.plug_in_info_ac_out_vol", 230.), ("v3.plug_in_info_ac_out_freq", 50.),
        ("v3.plug_in_info_pv_vol", 31.4), ("v3.temp_pcs_ac", 37.), ("v3.temp_pv", 34.), ("v3.pcs_fan_level", 1.),
        ("v3.cms_max_chg_soc", 100.), ("v3.cms_min_dsg_soc", 10.), ("v3.plug_in_info_ac_in_chg_pow_max", 2400.),
        ("v3bms0.vol", 52600.), ("v3bms0.amp", ((96. - out) / 0.0526).round()), ("v3bms0.temp", 26.), ("v3bms0.soh", 100.), ("v3bms0.cycles", 15.),
        ("v3bms0.full_cap", 40000.), ("v3bms0.remain_cap", 32400.), ("v3bms0.design_cap", 40000.), ("v3bms0.f32_show_soc", 81.2),
        ("v3bms0.min_cell_vol", 3288.), ("v3bms0.max_cell_vol", 3293.), ("v3bms0.min_cell_temp", 24.), ("v3bms0.max_cell_temp", 26.), ("v3bms0.max_mos_temp", 31.),
        ("v3bms0.accu_chg_energy", 34879.), ("v3bms0.accu_dsg_energy", 31301.),
    ]);
    for (i, mv) in [0, 1, 1, 2, 3, 2, 4, 3, 5, 4, 3, 2, 2, 3, 1, 2].iter().enumerate() {
        d.insert(format!("v3bms0.cell_vol.{i}"), 3288. + f64::from(*mv));
    }
    d
}

/// Сутки правдоподобных данных: отключения света по графику, зарядка от сети и солнца.
pub fn history(sn: &str, now: f64, local_hour: f64) -> Vec<Point> {
    let second = sn == SN2;
    let (cap, scale) = if second { (2048., 2.) } else { (1024., 1.) };
    let mut s = 70.;
    let mut pts: Vec<Point> = (0..POINTS)
        .map(|i| {
            let k = i as f64;
            let back = (POINTS - i) as f64 * STEP;
            let h = (local_hour - back / 3600.).rem_euclid(24.);
            let grid = !((6. ..10.).contains(&h) || (16. ..19.5).contains(&h) || (1. ..2.5).contains(&h));
            let sun = if (7. ..18.).contains(&h) { 160. * (PI * (h - 7.) / 11.).sin() * (0.75 + 0.25 * (k / 7.).sin()) } else { 0. };
            let noise = (k * 12.9898).sin() * 43758.5453;
            let noise = (noise - noise.floor()) * 2. - 1.;
            let evening = if (18.5..22.).contains(&h) { 180. } else { 0. };
            let load = scale * (70. + 35. * (k / 23.).sin() + evening + 8. * noise);
            let mut w_in = sun + if grid && s < 99. { 700. } else { 0. };
            if grid && s >= 99. {
                w_in = load;
            }
            s = (s + (w_in - load) * STEP / 3600. / cap * 100.).clamp(5., 100.);
            let v = if grid { r1(228. + 4. * (k / 90. * TAU / 8.).sin() + noise) } else { 0. };
            Point {
                t: (now - back) as i64,
                w_in: Some(r1(w_in)),
                w_out: Some(r1(load)),
                soc: Some(r1(s)),
                vin: Some(v),
                hz: Some(if grid { 50. } else { 0. }),
                sun: Some(r1(sun)),
                ac: Some(r1(load * 0.85)),
                usb: Some(r1(load * 0.12)),
                car: Some(r1(load * 0.03)),
                tb: Some(r1(26. + w_in / 200. + 0.3 * noise)),
                ti: Some(r1(38. + load / 25. + w_in / 100.)),
                vout: Some(r1(230. + noise)),
                amp: Some(r1((w_in - load) / 52.8)),
                eta: (w_in != load).then(|| ((if w_in > load { 100. - s } else { s }) / 100. * cap / (w_in - load).abs() * 60.).min(5999.).round()),
            }
        })
        .collect();
    let shift = if second { 81. } else { 63. } - pts.last().and_then(|p| p.soc).unwrap_or(0.); // стыкуем с текущим зарядом
    for p in &mut pts {
        p.soc = p.soc.map(|x| r1((x + shift).clamp(5., 100.)));
    }
    pts
}
