use super::ChartPoint;
use chrono::{Local, TimeZone};
use omnimeter_ipc::shm::{TelemetrySample, VALID_GPU};
use omnimeter_storage::MinuteRecord;
use std::collections::VecDeque;

#[derive(Clone, Default)]
struct Bucket {
    sum: [f64; 4],
    count: [u32; 4],
}

impl Bucket {
    fn add(&mut self, values: [f64; 4]) {
        for (i, value) in values.into_iter().enumerate() {
            if value.is_finite() {
                self.sum[i] += value;
                self.count[i] += 1;
            }
        }
    }

    fn mean(&self, index: usize) -> f64 {
        if self.count[index] == 0 {
            f64::NAN
        } else {
            self.sum[index] / f64::from(self.count[index])
        }
    }
}

pub(super) fn live_series(
    samples: &[TelemetrySample],
    history: &[MinuteRecord],
    seconds: usize,
    wan: bool,
) -> VecDeque<ChartPoint> {
    let Some(last) = samples.last() else {
        return VecDeque::new();
    };
    let width: i64 = match seconds {
        0..=60 => 1000,
        61..=300 => 5000,
        301..=900 => 15000,
        _ => 60000,
    };
    let count = (seconds as i64 * 1000 / width).max(1);
    let start = last.timestamp_ms.div_euclid(width) - count + 1;
    let mut buckets = vec![Bucket::default(); count as usize];
    let index = |ts: i64| usize::try_from(ts.div_euclid(width) - start).ok();
    const MIB: f64 = 1048576.0;
    // Minute records cannot reconstruct five- or fifteen-second samples.
    if width == 60000 {
        let first_live = samples[0].timestamp_ms.div_euclid(width);
        for minute in history {
            let ts = minute.ts * 1000;
            if ts.div_euclid(width) >= first_live {
                continue;
            }
            let Some(bucket) = index(ts).and_then(|i| buckets.get_mut(i)) else {
                continue;
            };
            let (rx, tx) = if !wan {
                (minute.rx, minute.tx)
            } else if minute.sample_count > 0 && minute.wan_samples == minute.sample_count {
                (minute.wan_rx, minute.wan_tx)
            } else {
                bucket.add([f64::NAN, f64::NAN, minute.cpu_avg.into(), f64::NAN]);
                continue;
            };
            bucket.add([
                rx as f64 / (60.0 * MIB),
                tx as f64 / (60.0 * MIB),
                minute.cpu_avg.into(),
                f64::NAN,
            ]);
        }
    }
    for sample in samples {
        let Some(bucket) = index(sample.timestamp_ms).and_then(|i| buckets.get_mut(i)) else {
            continue;
        };
        let net = sample.net_speeds(wan).unwrap_or([f32::NAN; 2]);
        let gpu = if sample.valid_mask & VALID_GPU != 0 {
            sample.gpu_pct.into()
        } else {
            f64::NAN
        };
        bucket.add([
            f64::from(net[0]) / MIB,
            f64::from(net[1]) / MIB,
            sample.cpu_pct.into(),
            gpu,
        ]);
    }
    buckets
        .into_iter()
        .enumerate()
        .map(|(i, b)| {
            let ts = (start + i as i64) * width;
            let t = Local
                .timestamp_millis_opt(ts)
                .single()
                .map(|d| {
                    d.format(if width < 60000 { "%H:%M:%S" } else { "%H:%M" })
                        .to_string()
                })
                .unwrap_or_default();
            ChartPoint {
                t,
                down_mb: b.mean(0),
                up_mb: b.mean(1),
                cpu_pct: b.mean(2),
                gpu_pct: b.mean(3),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_series_preserves_missing_seconds_and_wan_scope() {
        let a = TelemetrySample {
            timestamp_ms: 1000,
            net_down_bps: 1048576.0,
            ..Default::default()
        };
        let b = TelemetrySample {
            timestamp_ms: 3000,
            ..a
        };
        let points = live_series(&[a, b], &[], 3, false);
        assert_eq!(points[0].down_mb, 1.0);
        assert!(points[1].down_mb.is_nan());
        assert!(points[2].gpu_pct.is_nan());
        assert!(live_series(&[a, b], &[], 3, true)[2].down_mb.is_nan());
    }
    #[test]
    fn historical_bandwidth_uses_measured_volume() {
        let sample = TelemetrySample {
            timestamp_ms: 120000,
            ..Default::default()
        };
        let rec = MinuteRecord {
            ts: 60,
            rx: 60 * 1048576,
            peak_rx: 60000000.0,
            ..Default::default()
        };
        let points = live_series(&[sample], &[rec], 3600, false);
        assert_eq!(points[58].down_mb, 1.0);
        assert!(points[58].gpu_pct.is_nan());
    }
}
