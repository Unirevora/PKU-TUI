use super::App;
use crate::data::DataSource;
use crate::domain::{TaskProgress, TransferSample};
use std::time::{Duration, Instant};

pub(super) struct Meter {
    base: TransferSample,
    since: Instant,
    rate: Option<f64>,
}

impl Meter {
    fn new(base: TransferSample, since: Instant) -> Self {
        Self {
            base,
            since,
            rate: None,
        }
    }

    fn sample(&mut self, sample: TransferSample, now: Instant) {
        let elapsed = now.saturating_duration_since(self.since).as_secs_f64();
        if self.base.unit != sample.unit
            || self.base.part != sample.part
            || self.base.done > sample.done
        {
            *self = Self::new(sample, now);
        } else if sample.done > self.base.done && elapsed >= 0.2 {
            let speed = (sample.done - self.base.done) as f64 / elapsed;
            // Smooth brief bursts while letting a new speed take over after a stall.
            let weight = 1.0 - (-elapsed / 1.5).exp();
            self.rate = Some(self.rate.map_or(speed, |old| old + (speed - old) * weight));
            self.since = now;
            self.base = sample;
        }
    }
    fn rate(&self, now: Instant) -> Option<f64> {
        self.rate
            .filter(|_| now.saturating_duration_since(self.since) < Duration::from_secs(5))
    }
}

impl<D: DataSource> App<D> {
    pub(super) fn update_meter(&mut self, progress: &TaskProgress) {
        if let Some(sample) = progress.transfer.filter(|_| progress.status.active()) {
            let now = Instant::now();
            self.meters
                .entry(progress.id.clone())
                .and_modify(|m| m.sample(sample, now))
                .or_insert_with(|| Meter::new(sample, now));
        } else {
            self.meters.remove(&progress.id);
        }
    }

    pub(crate) fn transfer_rate(&self, id: &str) -> Option<f64> {
        self.meters.get(id)?.rate(Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::TransferUnit;
    #[test]
    fn sampling_smooths_bursts_and_resets_for_stalls_files_and_phases() {
        let start = Instant::now();
        let mut sample = TransferSample {
            unit: TransferUnit::Bytes,
            part: 0,
            done: 0,
            total: None,
        };
        let mut meter = Meter::new(sample, start);
        sample.done = 300;
        meter.sample(sample, start + Duration::from_millis(50));
        assert!(meter.rate(start).is_none());
        let t = start + Duration::from_secs(1);
        meter.sample(sample, t);
        assert_eq!(meter.rate(t), Some(300.0));
        sample.done = 900;
        meter.sample(sample, t + Duration::from_secs(1));
        assert!((301.0..600.0).contains(&meter.rate(t + Duration::from_secs(1)).unwrap()));
        assert!(meter.rate(t + Duration::from_secs(6)).is_none());
        sample.part = 1;
        meter.sample(sample, t + Duration::from_secs(7));
        assert!(meter.rate.is_none());
        sample.done = 1000;
        meter.sample(sample, t + Duration::from_secs(8));
        assert_eq!(meter.rate, Some(100.0));
        sample.unit = TransferUnit::Segments;
        meter.sample(sample, t + Duration::from_secs(9));
        assert!(meter.rate.is_none());
    }
}
