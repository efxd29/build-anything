//! The tab line `TPS: 20.00 MSPT: 4.07` for every player of this dedicated
//! server, sent once a second as the vanilla tab-list footer
//! (`ClientboundTabListPacket`), in the same text and colours a ZaRust LAN
//! host sends. Nothing here needs operator rights or a command.
//!
//! What the two numbers are:
//! - MSPT: the mean of the tick times of the ticks that ended in the last
//!   second, each tick time being the very value the server records for
//!   `/tick query` (`ServerTickClock::record`).
//! - TPS: the ticks that ended in that second divided by the real time it
//!   lasted (measured, not the target rate).
//!
//! Only std is used, so the rules are tested on their own
//! (`rustc --edition 2024 --test zarust_tabtps.rs`).
use std::time::{Duration, Instant};

const UPDATE_INTERVAL: Duration = Duration::from_secs(1);
const WHITE: u32 = 0xFF_FFFF;
const GREEN: u32 = 0x55_FF55;
const DARK_GREEN: u32 = 0x00_AA00;
const GOLD: u32 = 0xFF_AA00;
const YELLOW: u32 = 0xFF_FF55;
const RED: u32 = 0xFF_5555;

/// Good from 18.5, medium above 15, else low: the gradient's two colours.
fn tps_colors(tps: f64) -> (u32, u32) {
    if tps >= 18.5 {
        (GREEN, DARK_GREEN)
    } else if tps > 15.0 {
        (GOLD, YELLOW)
    } else {
        (RED, GOLD)
    }
}
/// Good up to 25 ms, medium up to 40, else low.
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
/// Character `i` of `n` takes `a + i/n * (b - a)` a channel.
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

/// One second of the server: the ticks a second it ran and the milliseconds
/// one took on average.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Reading {
    pub tps: f64,
    pub mspt: f64,
}

/// The footer as runs of one colour: `TPS: 20.00 MSPT: 4.07`.
pub(super) fn footer(r: Reading) -> Vec<(String, u32)> {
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

/// The ticks of the last second.
#[derive(Clone, Debug, Default)]
pub(super) struct SecondMeter {
    since: Option<Instant>,
    ticks: u32,
    busy: Duration,
}
impl SecondMeter {
    /// A tick ended at `now` after `took` of work. Once a second: a reading.
    pub(super) fn tick(&mut self, now: Instant, took: Duration) -> Option<Reading> {
        let Some(since) = self.since else {
            // The first tick only starts the clock.
            self.since = Some(now);
            return None;
        };
        self.ticks += 1;
        self.busy += took;
        let span = now.saturating_duration_since(since);
        if span < UPDATE_INTERVAL {
            return None;
        }
        let reading = Reading {
            tps: f64::from(self.ticks) / span.as_secs_f64(),
            mspt: self.busy.as_secs_f64() * 1000.0 / f64::from(self.ticks),
        };
        self.since = Some(now);
        self.ticks = 0;
        self.busy = Duration::ZERO;
        Some(reading)
    }
    /// The server paused (nobody on): the next tick starts over.
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(runs: &[(String, u32)]) -> String {
        runs.iter().map(|(t, _)| t.as_str()).collect()
    }

    #[test]
    fn the_line_reads_as_the_lan_host_line() {
        let runs = footer(Reading { tps: 20.0, mspt: 4.066 });
        assert_eq!(plain(&runs), "TPS: 20.00 MSPT: 4.07");
        // Labels, colons and spaces are white and the first digit is the gradient's start.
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
        assert_eq!(g[4].1 & 0xFF, 0x11); // 0x55 + 0.8 * (0x00 - 0x55) = 17
    }
    #[test]
    fn a_second_of_twenty_ticks_reads_twenty_and_their_mean_time() {
        let mut m = SecondMeter::default();
        let t0 = Instant::now();
        assert_eq!(m.tick(t0, Duration::from_millis(9)), None);
        let mut got = None;
        for i in 1..=20u32 {
            // 10 ticks of 2 ms and 10 of 6 ms: a mean of 4 ms.
            let took = Duration::from_millis(if i % 2 == 0 { 2 } else { 6 });
            let r = m.tick(t0 + Duration::from_millis(50) * i, took);
            if i < 20 {
                assert_eq!(r, None);
            }
            got = r;
        }
        let r = got.unwrap();
        assert!((r.tps - 20.0).abs() < 1e-9, "{r:?}");
        assert!((r.mspt - 4.0).abs() < 1e-9, "{r:?}");
    }
    #[test]
    fn a_lagging_second_reads_the_real_rate() {
        let mut m = SecondMeter::default();
        let t0 = Instant::now();
        m.tick(t0, Duration::ZERO);
        let mut got = None;
        for i in 1..=10u32 {
            got = m.tick(t0 + Duration::from_millis(100) * i, Duration::from_millis(100));
        }
        let r = got.unwrap();
        assert!((r.tps - 10.0).abs() < 1e-9, "{r:?}");
        assert!((r.mspt - 100.0).abs() < 1e-9, "{r:?}");
        assert_eq!(plain(&footer(r)), "TPS: 10.00 MSPT: 100.00");
    }
    #[test]
    fn a_reset_starts_over() {
        let mut m = SecondMeter::default();
        let t0 = Instant::now();
        m.tick(t0, Duration::ZERO);
        m.tick(t0 + Duration::from_millis(500), Duration::from_millis(1));
        m.reset();
        assert_eq!(m.tick(t0 + Duration::from_secs(5), Duration::from_millis(1)), None);
        assert_eq!(m.tick(t0 + Duration::from_millis(5500), Duration::from_millis(1)), None);
    }
}
