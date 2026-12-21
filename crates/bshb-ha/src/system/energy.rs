//! Hourly long-term statistics from counter histories.
//!
//! A history page (`measurementsPage` in the schema) has `times` (milliseconds since the
//! epoch) and `history` (`{measurement: [values]}`); without `times` the samples are spaced by
//! `interval` from `referenceTime`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::states::as_number;

const HOUR_MS: i64 = 3_600_000;

/// One reading of a counter.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    /// Milliseconds since the epoch.
    pub time_ms: i64,
    pub value: f64,
}

/// One hourly statistic point (Home Assistant long-term statistics with `has_sum`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StatisticPoint {
    /// Start of the hour, milliseconds since the epoch (UTC hour boundary).
    pub start_ms: i64,
    /// Counter reading at the end of the hour.
    pub state: f64,
    /// Total increase since the first sample (counter resets do not decrease it).
    pub sum: f64,
}

/// Samples of `measurement` from a history page; entries without a number are skipped.
pub fn history_samples(page: &Value, measurement: &str) -> Vec<Sample> {
    let Some(values) = page
        .get("history")
        .and_then(|h| h.get(measurement))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let times = page.get("times").and_then(Value::as_array);
    let reference = page.get("referenceTime").and_then(as_number);
    let interval = page.get("interval").and_then(as_number);
    values
        .iter()
        .enumerate()
        .filter_map(|(i, value)| {
            #[expect(clippy::cast_precision_loss, reason = "page indices are small")]
            let offset = i as f64;
            let time = match times {
                Some(times) => times.get(i).and_then(as_number)?,
                None => reference? + interval? * offset,
            };
            #[expect(clippy::cast_possible_truncation, reason = "epoch milliseconds")]
            let time_ms = time as i64;
            Some(Sample {
                time_ms,
                value: as_number(value)?,
            })
        })
        .collect()
}

/// Hourly points of a cumulative counter (e.g. a power meter's energy in Wh). Samples are
/// sorted by time; a decreasing reading counts as a counter reset (the new reading is the
/// increase since the reset).
pub fn energy_statistics(samples: &[Sample]) -> Vec<StatisticPoint> {
    let mut sorted: Vec<Sample> = samples
        .iter()
        .copied()
        .filter(|s| s.value.is_finite())
        .collect();
    sorted.sort_by_key(|s| s.time_ms);
    let mut out: Vec<StatisticPoint> = Vec::new();
    let mut sum = 0.0;
    let mut previous: Option<f64> = None;
    for sample in sorted {
        if let Some(previous) = previous {
            sum += if sample.value >= previous {
                sample.value - previous
            } else {
                sample.value
            };
        }
        previous = Some(sample.value);
        let start_ms = sample.time_ms.div_euclid(HOUR_MS) * HOUR_MS;
        let point = StatisticPoint {
            start_ms,
            state: sample.value,
            sum,
        };
        match out.last_mut() {
            Some(last) if last.start_ms == start_ms => *last = point,
            _ => out.push(point),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const H: i64 = HOUR_MS;

    fn s(time_ms: i64, value: f64) -> Sample {
        Sample { time_ms, value }
    }

    #[test]
    fn samples_from_times_or_interval() {
        let page =
            json!({"times": [1000, 2000, 3000], "history": {"TEMPERATURE": [20.5, null, "21"]}});
        assert_eq!(
            history_samples(&page, "TEMPERATURE"),
            [s(1000, 20.5), s(3000, 21.0)]
        );
        let spaced = json!({"referenceTime": 1000, "interval": 500, "history": {"PURITY": [1, 2]}});
        assert_eq!(
            history_samples(&spaced, "PURITY"),
            [s(1000, 1.0), s(1500, 2.0)]
        );
        assert!(history_samples(&page, "HUMIDITY").is_empty());
        assert!(history_samples(&json!({"history": {"X": [1]}}), "X").is_empty());
    }

    #[test]
    fn hourly_sums() {
        let points = energy_statistics(&[
            s(H + 10, 100.0),
            s(3 * H + 5, 175.0),
            s(H + 1000, 110.0),
            s(2 * H, 150.0),
        ]);
        assert_eq!(
            points,
            [
                StatisticPoint {
                    start_ms: H,
                    state: 110.0,
                    sum: 10.0
                },
                StatisticPoint {
                    start_ms: 2 * H,
                    state: 150.0,
                    sum: 50.0
                },
                StatisticPoint {
                    start_ms: 3 * H,
                    state: 175.0,
                    sum: 75.0
                },
            ]
        );
    }

    #[test]
    fn counter_resets_keep_the_sum_increasing() {
        let points = energy_statistics(&[s(0, 500.0), s(H, 520.0), s(2 * H, 5.0), s(3 * H, 15.0)]);
        let sums: Vec<f64> = points.iter().map(|p| p.sum).collect();
        assert_eq!(sums, [0.0, 20.0, 25.0, 35.0]);
        assert!(energy_statistics(&[]).is_empty());
        assert!(energy_statistics(&[s(0, f64::NAN)]).is_empty());
    }
}
