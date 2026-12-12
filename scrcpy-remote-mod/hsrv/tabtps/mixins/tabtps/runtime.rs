// TabTPS for Horizon: the tab line `TPS: 20.00 MSPT: 4.07` for every player of
// a server, sent once a second as the vanilla tab-list footer.
//
// A port of the tab line of TabTPS by Jason Penilla (MIT,
// https://github.com/jpenilla/TabTPS, commit e0e55e98): white labels, the
// numbers in TabTPS' colour gradients, two decimals.
//
// What the two numbers are:
// - MSPT: the mean of the tick times of the ticks that ended in the last
//   second, each one the value the server itself recorded for `/tick query`
//   (read through Horizon's `native_tick_times`).
// - TPS: the ticks of that second divided by the real time it lasted
//   (measured, not the target rate).
//
// Only std is used, so the rules are tested on their own.
use std::sync::Mutex;
use std::time::{Duration, Instant};

const UPDATE_INTERVAL: Duration = Duration::from_secs(1);
const WHITE: u32 = 0xFF_FFFF;
const GREEN: u32 = 0x55_FF55;
const DARK_GREEN: u32 = 0x00_AA00;
const GOLD: u32 = 0xFF_AA00;
const YELLOW: u32 = 0xFF_FF55;
const RED: u32 = 0xFF_5555;

// Good from 18.5, medium above 15, else low: the gradient's two colours.
fn tps_colors(tps: f64) -> (u32, u32) {
    if tps >= 18.5 {
        (GREEN, DARK_GREEN)
    } else if tps > 15.0 {
        (GOLD, YELLOW)
    } else {
        (RED, GOLD)
    }
}
// Good up to 25 ms, medium up to 40, else low.
fn mspt_colors(mspt: f64) -> (u32, u32) {
    if mspt <= 25.0 {
        (GREEN, DARK_GREEN)
    } else if mspt <= 40.0 {
        (GOLD, YELLOW)
    } else {
        (RED, GOLD)
    }
}
fn format2(value: f64) -> String {
    let v = if value.is_finite() { value } else { 0.0 };
    format!("{v:.2}")
}
fn java_round(v: f32) -> i32 {
    (v + 0.5).floor() as i32
}
// Character `i` of `n` takes `a + i/n * (b - a)` a channel.
fn gradient(text: &str, a: u32, b: u32) -> Vec<(char, u32)> {
    let n = text.chars().count();
    let step = 1.0f32 / n as f32;
    text.chars()
        .enumerate()
        .map(|(i, c)| {
            let factor = step * i as f32;
            let ch = |shift: u32| {
                let (x, y) = (((a >> shift) & 0xFF) as f32, ((b >> shift) & 0xFF) as f32);
                (java_round(x + factor * (y - x)).clamp(0, 255) as u32) << shift
            };
            (c, ch(16) | ch(8) | ch(0))
        })
        .collect()
}

// One second of the server: the ticks a second it ran and the milliseconds
// one took on average.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Reading {
    pub tps: f64,
    pub mspt: f64,
}

// The footer as runs of one colour: `TPS: 20.00 MSPT: 4.07`.
pub(crate) fn footer(r: Reading) -> Vec<(String, u32)> {
    fn push(out: &mut Vec<(String, u32)>, text: &str, color: u32) {
        match out.last_mut() {
            Some((t, c)) if *c == color => t.push_str(text),
            _ => out.push((text.to_owned(), color)),
        }
    }
    fn module(out: &mut Vec<(String, u32)>, label: &str, value: f64, colors: (u32, u32)) {
        push(out, label, WHITE);
        push(out, ":", WHITE);
        push(out, " ", WHITE);
        for (c, color) in gradient(&format2(value), colors.0, colors.1) {
            push(out, c.encode_utf8(&mut [0; 4]), color);
        }
    }
    let mut out = Vec::new();
    module(&mut out, "TPS", r.tps, tps_colors(r.tps));
    push(&mut out, " ", WHITE);
    module(&mut out, "MSPT", r.mspt, mspt_colors(r.mspt));
    out
}

// The ticks of the last second. It is told once a tick, as the tick starts,
// with the server's table of recorded tick times (100 slots, written in a
// ring): the one slot that changed since the tick before is the tick that
// just ended.
#[derive(Clone, Debug)]
pub(crate) struct Meter {
    // When the second being counted started, and the last tick heard.
    since: Option<Instant>,
    heard: Option<Instant>,
    ticks: u32,
    busy_nanos: u64,
    // The table as it was a tick ago, and the slot the next tick is written to.
    table: Vec<u64>,
    next: Option<usize>,
}
impl Meter {
    pub(crate) const fn new() -> Self {
        Self {
            since: None,
            heard: None,
            ticks: 0,
            busy_nanos: 0,
            table: Vec::new(),
            next: None,
        }
    }
    // The second starts over at `now`.
    fn restart(&mut self, now: Instant) {
        self.since = Some(now);
        self.ticks = 0;
        self.busy_nanos = 0;
    }
    // The time of the tick that ended since the last call, when exactly one
    // did. None after a gap (the first call, a server that was paused with
    // nobody on, several ticks recorded at once): the count starts over.
    fn ended(&mut self, now: Instant, times: &[u64]) -> Option<u64> {
        let gap = self
            .heard
            .is_none_or(|heard| now.saturating_duration_since(heard) > UPDATE_INTERVAL);
        self.heard = Some(now);
        let slots = times.len();
        if gap || slots == 0 || self.table.len() != slots {
            self.table = times.to_vec();
            self.next = None;
            return None;
        }
        let mut changed = None;
        let mut count = 0;
        for (i, (old, new)) in self.table.iter().zip(times).enumerate() {
            if old != new {
                changed = Some(i);
                count += 1;
            }
        }
        self.table.copy_from_slice(times);
        let slot = match (count, changed, self.next) {
            // The slot expected, or the first one seen.
            (1, Some(i), None) => i,
            (1, Some(i), Some(next)) if i == next => i,
            // The same time to the nanosecond as 100 ticks ago.
            (0, _, Some(next)) => next,
            _ => {
                self.next = if count == 1 { changed.map(|i| (i + 1) % slots) } else { None };
                return None;
            }
        };
        self.next = Some((slot + 1) % slots);
        Some(times[slot])
    }
    // A tick starts at `now`; `times` is the server's table of tick times in
    // nanoseconds. Once a second: a reading.
    pub(crate) fn tick(&mut self, now: Instant, times: &[u64]) -> Option<Reading> {
        let Some(took) = self.ended(now, times) else {
            self.restart(now);
            return None;
        };
        let Some(since) = self.since else {
            self.restart(now);
            return None;
        };
        self.ticks += 1;
        self.busy_nanos = self.busy_nanos.saturating_add(took);
        let span = now.saturating_duration_since(since);
        if span < UPDATE_INTERVAL {
            return None;
        }
        let reading = Reading {
            tps: f64::from(self.ticks) / span.as_secs_f64(),
            mspt: self.busy_nanos as f64 / 1_000_000.0 / f64::from(self.ticks),
        };
        self.restart(now);
        Some(reading)
    }
}

static METER: Mutex<Meter> = Mutex::new(Meter::new());

// The server's meter (one server a process).
pub(crate) fn tick(now: Instant, times: &[u64]) -> Option<Reading> {
    METER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .tick(now, times)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(runs: &[(String, u32)]) -> String {
        runs.iter().map(|(t, _)| t.as_str()).collect()
    }
    // A server's table: `record` writes the next slot of the ring.
    struct Table {
        times: Vec<u64>,
        count: usize,
    }
    impl Table {
        fn new() -> Self {
            Self { times: vec![0; 100], count: 0 }
        }
        fn record(&mut self, millis: u64) {
            let slot = self.count % 100;
            // No two ticks take the same time to the nanosecond.
            self.times[slot] = millis * 1_000_000 + self.count as u64 % 7;
            self.count += 1;
        }
    }

    #[test]
    fn the_line_reads_as_the_lan_host_line() {
        let runs = footer(Reading { tps: 20.0, mspt: 4.066 });
        assert_eq!(plain(&runs), "TPS: 20.00 MSPT: 4.07");
        assert_eq!(runs[0], ("TPS: ".to_owned(), WHITE));
        assert_eq!(runs[1], ("2".to_owned(), GREEN));
        assert!(runs.iter().any(|(t, c)| t == " MSPT: " && *c == WHITE));
    }
    #[test]
    fn colours_follow_the_thresholds() {
        assert_eq!(tps_colors(18.5), (GREEN, DARK_GREEN));
        assert_eq!(tps_colors(18.49), (GOLD, YELLOW));
        assert_eq!(tps_colors(15.0), (RED, GOLD));
        assert_eq!(mspt_colors(25.0), (GREEN, DARK_GREEN));
        assert_eq!(mspt_colors(25.01), (GOLD, YELLOW));
        assert_eq!(mspt_colors(40.0), (GOLD, YELLOW));
        assert_eq!(mspt_colors(40.01), (RED, GOLD));
    }
    #[test]
    fn gradient_starts_at_the_first_colour_and_stops_short_of_the_second() {
        let g = gradient("20.00", GREEN, DARK_GREEN);
        assert_eq!(g.len(), 5);
        assert_eq!(g[0], ('2', GREEN));
        assert_ne!(g[4].1, DARK_GREEN);
        assert_eq!(g[4].1 & 0xFF, 0x11);
    }
    #[test]
    fn a_second_of_twenty_ticks_reads_twenty_and_their_mean_time() {
        let mut m = Meter::new();
        let mut table = Table::new();
        let t0 = Instant::now();
        // The first call only starts the clock.
        table.record(9);
        assert_eq!(m.tick(t0, &table.times), None);
        let mut got = None;
        for i in 1..=20u32 {
            // 10 ticks of 2 ms and 10 of 6 ms: a mean of 4 ms.
            table.record(if i % 2 == 0 { 2 } else { 6 });
            let r = m.tick(t0 + Duration::from_millis(50) * i, &table.times);
            if i < 20 {
                assert_eq!(r, None);
            }
            got = r;
        }
        let r = got.unwrap();
        assert!((r.tps - 20.0).abs() < 1e-9, "{r:?}");
        assert!((r.mspt - 4.0).abs() < 1e-4, "{r:?}");
    }
    #[test]
    fn a_lagging_second_reads_the_real_rate() {
        let mut m = Meter::new();
        let mut table = Table::new();
        let t0 = Instant::now();
        table.record(100);
        m.tick(t0, &table.times);
        let mut got = None;
        for i in 1..=10u32 {
            table.record(100);
            got = m.tick(t0 + Duration::from_millis(100) * i, &table.times);
        }
        let r = got.unwrap();
        assert!((r.tps - 10.0).abs() < 1e-9, "{r:?}");
        assert!((r.mspt - 100.0).abs() < 1e-4, "{r:?}");
        assert_eq!(plain(&footer(r)), "TPS: 10.00 MSPT: 100.00");
    }
    #[test]
    fn readings_keep_coming_around_the_ring() {
        let mut m = Meter::new();
        let mut table = Table::new();
        let t0 = Instant::now();
        table.record(3);
        m.tick(t0, &table.times);
        let mut readings = 0;
        for i in 1..=400u32 {
            table.record(3);
            if let Some(r) = m.tick(t0 + Duration::from_millis(50) * i, &table.times) {
                readings += 1;
                assert!((r.tps - 20.0).abs() < 1e-9, "{r:?}");
                assert!((r.mspt - 3.0).abs() < 1e-4, "{r:?}");
            }
        }
        assert_eq!(readings, 20);
    }
    #[test]
    fn a_tick_as_long_as_the_one_a_hundred_before_still_counts() {
        let mut m = Meter::new();
        let mut times = vec![5_000_000u64; 100];
        let t0 = Instant::now();
        m.tick(t0, &times);
        // One changed slot sets the place in the ring.
        times[10] = 4_000_000;
        assert_eq!(m.tick(t0 + Duration::from_millis(50), &times), None);
        let mut got = None;
        for i in 2..=20u32 {
            // Slots 11.. are written with the value they already hold.
            got = m.tick(t0 + Duration::from_millis(50) * i, &times);
        }
        // 20 ticks in the second: the changed one and 19 unchanged ones.
        let r = got.unwrap();
        assert!((r.tps - 20.0).abs() < 1e-9, "{r:?}");
        assert!((r.mspt - (4.0 + 19.0 * 5.0) / 20.0).abs() < 1e-9, "{r:?}");
    }
    #[test]
    fn a_pause_starts_over() {
        let mut m = Meter::new();
        let mut table = Table::new();
        let t0 = Instant::now();
        table.record(1);
        m.tick(t0, &table.times);
        table.record(1);
        m.tick(t0 + Duration::from_millis(50), &table.times);
        // Nobody on for five seconds: the server recorded passes the mod did not hear.
        for _ in 0..100 {
            table.record(0);
        }
        let t1 = t0 + Duration::from_secs(5);
        assert_eq!(m.tick(t1, &table.times), None);
        let mut got = None;
        for i in 1..=20u32 {
            table.record(2);
            let r = m.tick(t1 + Duration::from_millis(50) * i, &table.times);
            if i < 20 {
                assert_eq!(r, None);
            }
            got = r;
        }
        let r = got.unwrap();
        assert!((r.tps - 20.0).abs() < 1e-9, "{r:?}");
        assert!((r.mspt - 2.0).abs() < 1e-4, "{r:?}");
    }
    #[test]
    fn several_ticks_recorded_at_once_start_over() {
        let mut m = Meter::new();
        let mut table = Table::new();
        let t0 = Instant::now();
        table.record(1);
        m.tick(t0, &table.times);
        table.record(1);
        table.record(1);
        assert_eq!(m.tick(t0 + Duration::from_millis(50), &table.times), None);
        table.record(1);
        assert_eq!(m.tick(t0 + Duration::from_millis(100), &table.times), None);
        assert_eq!(m.ticks, 1);
    }
}
