use super::ChartPoint;
use chrono::{Local, TimeZone};
use omnimeter_ipc::shm::{TelemetrySample, VALID_CPU, VALID_GPU};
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
                self.sum[i] += value.max(0.0);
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
    use_24h: bool,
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
                bucket.add([
                    f64::NAN,
                    f64::NAN,
                    if minute.cpu_sample_count > 0 {
                        minute.cpu_avg.into()
                    } else {
                        f64::NAN
                    },
                    f64::NAN,
                ]);
                continue;
            };
            bucket.add([
                rx as f64 / (60.0 * MIB),
                tx as f64 / (60.0 * MIB),
                if minute.cpu_sample_count > 0 {
                    minute.cpu_avg.into()
                } else {
                    f64::NAN
                },
                f64::NAN,
            ]);
        }
    }
    let mut prev: Option<(usize, i64, [f64; 4])> = None;
    for sample in samples {
        let Some(b1) = index(sample.timestamp_ms).filter(|&i| i < buckets.len()) else {
            continue;
        };
        let net = sample.net_speeds(wan).unwrap_or([f32::NAN; 2]);
        let gpu = if sample.valid_mask & VALID_GPU != 0 {
            sample.gpu_pct.into()
        } else {
            f64::NAN
        };
        let vals = [
            f64::from(net[0]) / MIB,
            f64::from(net[1]) / MIB,
            if sample.valid_mask & VALID_CPU != 0 {
                sample.cpu_pct.into()
            } else {
                f64::NAN
            },
            gpu,
        ];
        if width == 1000 {
            bridge_jitter(&mut buckets, prev, b1, sample.timestamp_ms, vals);
        }
        buckets[b1].add(vals);
        prev = Some((b1, sample.timestamp_ms, vals));
    }
    let fmt = match (use_24h, width < 60000) {
        (true, true) => "%H:%M:%S",
        (true, false) => "%H:%M",
        (false, true) => "%I:%M:%S %p",
        (false, false) => "%I:%M %p",
    };
    buckets
        .into_iter()
        .enumerate()
        .map(|(i, b)| {
            let ts = (start + i as i64) * width;
            let t = Local
                .timestamp_millis_opt(ts)
                .single()
                .map(|d| {
                    let s = d.format(fmt).to_string();
                    if use_24h {
                        s
                    } else {
                        s.strip_prefix('0').unwrap_or(&s).to_string()
                    }
                })
                .unwrap_or_default();
            ChartPoint {
                ts_ms: ts,
                t,
                down_mb: b.mean(0),
                up_mb: b.mean(1),
                cpu_pct: b.mean(2),
                gpu_pct: b.mean(3),
            }
        })
        .collect()
}

fn bridge_jitter(
    buckets: &mut [Bucket],
    prev: Option<(usize, i64, [f64; 4])>,
    b1: usize,
    t1: i64,
    v1: [f64; 4],
) {
    let Some((b0, t0, v0)) = prev else { return };
    if b1 != b0 + 2 || !(1..=1450).contains(&(t1 - t0)) || buckets[b0 + 1].count != [0; 4] {
        return;
    }
    let mid = std::array::from_fn(|c| {
        if v0[c].is_finite() && v1[c].is_finite() {
            0.5 * (v0[c] + v1[c])
        } else {
            f64::NAN
        }
    });
    buckets[b0 + 1].add(mid);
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
        let points = live_series(&[a, b], &[], 3, false, false);
        assert_eq!(points[0].down_mb, 1.0);
        assert!(points[0].cpu_pct.is_nan());
        assert!(points[1].down_mb.is_nan());
        assert!(points[2].gpu_pct.is_nan());
        assert!(live_series(&[a, b], &[], 3, true, false)[2]
            .down_mb
            .is_nan());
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
        let points = live_series(&[sample], &[rec], 3600, false, false);
        assert_eq!(points[58].down_mb, 1.0);
        assert!(points[58].gpu_pct.is_nan());
    }
    #[test]
    fn bridges_1hz_phase_drift_and_uses_12h_labels() {
        let a = TelemetrySample {
            timestamp_ms: 1990,
            valid_mask: VALID_CPU,
            net_down_bps: 1048576.0,
            cpu_pct: 10.0,
            ..Default::default()
        };
        let b = TelemetrySample {
            timestamp_ms: 3010,
            valid_mask: VALID_CPU,
            net_down_bps: 3145728.0,
            cpu_pct: 30.0,
            ..Default::default()
        };
        let points = live_series(&[a, b], &[], 3, false, false);
        assert_eq!(points[0].down_mb, 1.0);
        assert_eq!(points[1].down_mb, 2.0);
        assert_eq!(points[1].cpu_pct, 20.0);
        assert_eq!(points[2].down_mb, 3.0);
        assert!(points[0].t.ends_with(" AM") || points[0].t.ends_with(" PM"));
        assert!(!points[0].t.starts_with('0'));

        let points_24 = live_series(&[a, b], &[], 3, false, true);
        assert!(!points_24[0].t.contains("AM") && !points_24[0].t.contains("PM"));
        assert_eq!(points_24[0].t.len(), 8); // HH:MM:SS
    }

    #[test]
    fn bucket_clamps_negative_values_and_preserves_gaps() {
        let s = TelemetrySample {
            timestamp_ms: 1000,
            valid_mask: VALID_CPU | VALID_GPU,
            net_down_bps: -5000.0,
            net_up_bps: 1_048_576.0,
            cpu_pct: -5.0,
            gpu_pct: f32::NAN,
            ..Default::default()
        };
        let points = live_series(&[s], &[], 2, false, true);
        assert!(points[0].down_mb.is_nan());
        assert_eq!(points[1].down_mb, 0.0);
        assert_eq!(points[1].up_mb, 1.0);
        assert_eq!(points[1].cpu_pct, 0.0);
        assert!(points[1].gpu_pct.is_nan());
    }
}
