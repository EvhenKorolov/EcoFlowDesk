//! Точки за сутки одной станции, шаг 30 секунд.

use crate::view::View;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub const STEP: f64 = 30.;
pub const POINTS: usize = 2880;

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Point {
    pub t: i64,
    #[serde(rename = "in")]
    pub w_in: Option<f64>,
    #[serde(rename = "out")]
    pub w_out: Option<f64>,
    pub soc: Option<f64>,
    pub vin: Option<f64>,
    pub hz: Option<f64>,
    pub sun: Option<f64>,
    pub ac: Option<f64>,
    pub usb: Option<f64>,
    pub car: Option<f64>,
    pub tb: Option<f64>,
    pub ti: Option<f64>,
    /// напряжение розеток, ток батареи и минуты до полной или до разряда — для графиков на полоске
    pub vout: Option<f64>,
    pub amp: Option<f64>,
    pub eta: Option<f64>,
}

pub fn r1(x: f64) -> f64 {
    (x * 10.).round() / 10.
}

#[derive(Default)]
pub struct History {
    pub points: VecDeque<Point>,
    pub rev: u64,
    acc: Vec<View>,
    t: f64,
}

impl History {
    pub fn load(&mut self, pts: impl IntoIterator<Item = Point>) {
        self.points.extend(pts);
        while self.points.len() > POINTS {
            self.points.pop_front();
        }
        self.rev += 1;
    }

    /// Средние мощности за шаг и последние значения состояния.
    pub fn add(&mut self, view: View, now: f64) {
        self.acc.push(view);
        if now - self.t < STEP {
            return;
        }
        let acc = std::mem::take(&mut self.acc);
        let avg = |f: &dyn Fn(&View) -> Option<f64>| {
            let x: Vec<f64> = acc.iter().filter_map(f).collect();
            (!x.is_empty()).then(|| r1(x.iter().sum::<f64>() / x.len() as f64))
        };
        let last = acc.last().unwrap();
        let p = Point {
            t: now as i64,
            w_in: avg(&|v| Some(v.w_in)),
            w_out: avg(&|v| Some(v.w_out)),
            soc: last.soc.map(|x| (x * 100.).round() / 100.),
            vin: avg(&|v| v.ac_in.v),
            hz: avg(&|v| v.grid_hz().map(|x| x.0)),
            sun: avg(&|v| v.solar.w),
            ac: avg(&|v| v.ac_out.w),
            usb: avg(&|v| Some(v.usb_a + v.usb_c)),
            car: avg(&|v| v.car.w),
            tb: last.battery.temp,
            ti: last.temps.inv.map(r1),
            vout: avg(&|v| v.ac_out.v),
            amp: avg(&|v| v.battery.a),
            eta: last.minutes.map(f64::round),
        };
        self.load([p]);
        self.t = now;
    }
}
