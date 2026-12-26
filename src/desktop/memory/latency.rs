//! Time existing UI work only. No sampling thread, additional repaints, PDF
//! identifiers or event logs. The longest phase helps localize a slow update.
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_millis(100);

#[derive(Default, Copy, Clone)]
pub(in crate::desktop) struct Delays {
    pub count: u64,
    pub worst: Duration,
    pub stage: &'static str,
    pub portion: Duration,
}

pub(in crate::desktop) struct Frame {
    start: Instant,
    previous: Instant,
    longest: (&'static str, Duration),
}

impl Frame {
    pub fn start() -> Self {
        let start = Instant::now();
        Self {
            start,
            previous: start,
            longest: ("", Duration::ZERO),
        }
    }

    pub fn end_stage(&mut self, stage: &'static str) {
        self.record(stage, Instant::now());
    }

    fn record(&mut self, stage: &'static str, now: Instant) {
        let elapsed = now.duration_since(self.previous);
        if elapsed > self.longest.1 {
            self.longest = (stage, elapsed);
        }
        self.previous = now;
    }

    pub fn finish(self, delays: &mut Delays) {
        let elapsed = self.previous.duration_since(self.start);
        if elapsed > LIMIT {
            delays.count = delays.count.saturating_add(1);
            if elapsed > delays.worst {
                delays.worst = elapsed;
                (delays.stage, delays.portion) = self.longest;
            }
        }
    }
}

#[test]
fn records_only_slow_updates_and_retains_the_costliest_stage_of_the_worst() {
    let mut delays = Delays::default();
    for (events, paint) in [(30, 70), (105, 40), (70, 120), (99, 2)] {
        let mut frame = Frame::start();
        frame.record("Events", frame.start + Duration::from_millis(events));
        frame.record("Page", frame.previous + Duration::from_millis(paint));
        frame.finish(&mut delays);
    }
    assert_eq!(delays.count, 3);
    assert_eq!(delays.worst.as_millis(), 190);
    assert_eq!(delays.stage, "Page");
    assert_eq!(delays.portion.as_millis(), 120);
}
