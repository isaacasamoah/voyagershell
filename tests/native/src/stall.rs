use crate::native::Elapsed;
use anyhow::{Result, anyhow};
use serde::Serialize;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PERIOD: Duration = Duration::from_millis(1);
const FLOOR: Duration = Duration::from_millis(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Span {
    began: Instant,
    took: Duration,
}

impl Span {
    pub fn new(began: Instant, took: Duration) -> Self {
        Self { began, took }
    }

    pub fn took(self) -> Duration {
        self.took
    }

    fn ended(self) -> Instant {
        self.began + self.took
    }
}

#[derive(Clone, Copy, Debug)]
struct Stall {
    due: Instant,
    woke: Instant,
}

impl Stall {
    fn within(self, span: Span) -> Duration {
        self.woke
            .min(span.ended())
            .saturating_duration_since(self.due.max(span.began))
    }
}

pub struct Probe {
    began: Instant,
    wall: SystemTime,
    stop: Arc<AtomicBool>,
    worker: JoinHandle<(u64, Vec<Stall>)>,
}

impl Probe {
    pub fn start() -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let asked = Arc::clone(&stop);
        let (began, wall) = (Instant::now(), SystemTime::now());
        let worker = thread::Builder::new()
            .name("stall-probe".into())
            .spawn(move || watch(began, &asked))?;
        Ok(Self {
            began,
            wall,
            stop,
            worker,
        })
    }

    pub fn stop(self) -> Result<Stalls> {
        self.stop.store(true, Ordering::Relaxed);
        let (wakes, stalls) = self
            .worker
            .join()
            .map_err(|_| anyhow!("The stall probe thread panicked"))?;
        Ok(Stalls {
            began: self.began,
            wall: self.wall,
            ended: Instant::now(),
            wakes,
            stalls,
        })
    }
}

fn watch(began: Instant, stop: &AtomicBool) -> (u64, Vec<Stall>) {
    let mut due = began + PERIOD;
    let (mut wakes, mut stalls) = (0, Vec::new());
    while !stop.load(Ordering::Relaxed) {
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            thread::sleep(wait);
        }
        let woke = Instant::now();
        wakes += 1;
        if woke.saturating_duration_since(due) >= FLOOR {
            stalls.push(Stall { due, woke });
        }
        due = woke + PERIOD;
    }
    (wakes, stalls)
}

pub struct Stalls {
    began: Instant,
    wall: SystemTime,
    ended: Instant,
    wakes: u64,
    stalls: Vec<Stall>,
}

impl Stalls {
    pub fn at_epoch_millis(&self, start: u64, end: u64) -> Span {
        let wall = self
            .wall
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let offset = i128::from(start) - i128::try_from(wall).unwrap_or(i128::MAX);
        let shift = Duration::from_millis(u64::try_from(offset.unsigned_abs()).unwrap_or(u64::MAX));
        let began = if offset < 0 {
            self.began.checked_sub(shift).unwrap_or(self.began)
        } else {
            self.began + shift
        };
        Span::new(began, Duration::from_millis(end.saturating_sub(start)))
    }

    fn covered(&self, span: Span) -> Duration {
        self.stalls
            .iter()
            .map(|stall| stall.within(span))
            .max()
            .unwrap_or_default()
    }

    fn total(&self, span: Span) -> Duration {
        self.stalls.iter().map(|stall| stall.within(span)).sum()
    }

    fn summary(&self) -> Summary {
        let mut late: Vec<f64> = self
            .stalls
            .iter()
            .map(|stall| millis(stall.woke - stall.due))
            .collect();
        late.sort_by(f64::total_cmp);
        Summary {
            period_ms: millis(PERIOD),
            floor_ms: millis(FLOOR),
            watched_ms: millis(self.ended - self.began),
            wakes: self.wakes,
            stalls: late.len(),
            stalled_ms: late.iter().sum(),
            longest_ms: late.last().copied(),
            longest_five_ms: late.iter().rev().take(5).copied().collect(),
        }
    }

    fn offset(&self, at: Instant) -> f64 {
        millis(at.saturating_duration_since(self.began))
    }
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1e3
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Held,
    Missed,
    HostStalled,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    period_ms: f64,
    floor_ms: f64,
    watched_ms: f64,
    wakes: u64,
    stalls: usize,
    stalled_ms: f64,
    longest_ms: Option<f64>,
    longest_five_ms: Vec<f64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Overlap {
    sample: usize,
    at_ms: f64,
    took_ms: f64,
    longest_stall_ms: f64,
    total_stall_ms: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timed {
    outcome: Outcome,
    rule: &'static str,
    probe: Summary,
    overlapping: Vec<Overlap>,
}

impl Timed {
    pub fn outcome(&self) -> Outcome {
        self.outcome
    }
}

pub fn judge(stalls: &Stalls, spans: &[Span], holds: impl Fn(&[Elapsed]) -> bool) -> Timed {
    let took: Vec<Elapsed> = spans.iter().map(|span| span.took.into()).collect();
    let excused: Vec<Elapsed> = spans
        .iter()
        .map(|span| span.took.saturating_sub(stalls.covered(*span)).into())
        .collect();
    let outcome = if holds(&took) {
        Outcome::Held
    } else if holds(&excused) {
        Outcome::HostStalled
    } else {
        Outcome::Missed
    };
    Timed {
        outcome,
        rule: "A missed limit is blamed on the host only when it holds once each sample is shortened by the longest probe stall inside it",
        probe: stalls.summary(),
        overlapping: spans
            .iter()
            .enumerate()
            .filter_map(|(sample, span)| {
                let total = stalls.total(*span);
                (total > Duration::ZERO).then(|| Overlap {
                    sample,
                    at_ms: stalls.offset(span.began),
                    took_ms: millis(span.took),
                    longest_stall_ms: millis(stalls.covered(*span)),
                    total_stall_ms: millis(total),
                })
            })
            .collect(),
    }
}

#[cfg(test)]
pub fn probed(began: Instant, stalls: &[(u64, u64)]) -> Stalls {
    let ms = Duration::from_millis;
    Stalls {
        began,
        wall: UNIX_EPOCH + ms(1_000_000),
        ended: began + ms(10_000),
        wakes: 10_000,
        stalls: stalls
            .iter()
            .map(|(from, to)| Stall {
                due: began + ms(*from),
                woke: began + ms(*to),
            })
            .collect(),
    }
}

#[cfg(test)]
pub fn sampled(stalls: &[(u64, u64)], samples: &[(u64, u64)]) -> (Stalls, Vec<Span>) {
    let began = Instant::now();
    let ms = Duration::from_millis;
    let spans = samples
        .iter()
        .map(|(from, to)| Span::new(began + ms(*from), ms(to - from)))
        .collect();
    (probed(began, stalls), spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::native::ECHO_CEILING;

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    fn under_limit(took: &[Elapsed]) -> bool {
        took.iter().all(|took| took.within(ECHO_CEILING))
    }

    fn late_key(began: Instant) -> Vec<Span> {
        vec![
            Span::new(began + ms(100), ms(40)),
            Span::new(began + ms(1_000), ms(127)),
            Span::new(began + ms(2_000), ms(45)),
        ]
    }

    #[test]
    fn a_stall_inside_the_late_sample_that_covers_the_miss_blames_the_host() {
        let began = Instant::now();
        let stalls = probed(began, &[(1_050, 1_080)]);
        let timed = judge(&stalls, &late_key(began), under_limit);
        assert_eq!(timed.outcome(), Outcome::HostStalled);
        let value = serde_json::to_value(&timed).unwrap();
        assert_eq!(value["outcome"], "host-stalled");
        assert_eq!(value["overlapping"][0]["sample"], 1);
        assert_eq!(value["overlapping"][0]["longestStallMs"], 30.0);
    }

    #[test]
    fn a_stall_inside_the_late_sample_shorter_than_the_miss_blames_the_product() {
        let began = Instant::now();
        let stalls = probed(began, &[(1_050, 1_070)]);
        assert_eq!(
            judge(&stalls, &late_key(began), under_limit).outcome(),
            Outcome::Missed
        );
    }

    #[test]
    fn a_long_stall_outside_the_late_sample_blames_the_product() {
        let began = Instant::now();
        let stalls = probed(began, &[(500, 900), (1_127, 1_400)]);
        assert_eq!(
            judge(&stalls, &late_key(began), under_limit).outcome(),
            Outcome::Missed
        );
    }

    #[test]
    fn only_the_part_of_a_stall_inside_the_sample_counts() {
        let began = Instant::now();
        let stalls = probed(began, &[(950, 1_020)]);
        assert_eq!(
            judge(&stalls, &late_key(began), under_limit).outcome(),
            Outcome::Missed
        );
        let stalls = probed(began, &[(950, 1_030)]);
        assert_eq!(
            judge(&stalls, &late_key(began), under_limit).outcome(),
            Outcome::HostStalled
        );
    }

    #[test]
    fn a_held_limit_holds_whatever_the_probe_saw() {
        let began = Instant::now();
        let quick = [Span::new(began, ms(40))];
        let stalls = probed(began, &[(0, 40)]);
        assert_eq!(judge(&stalls, &quick, under_limit).outcome(), Outcome::Held);
    }

    #[test]
    fn a_printer_s_epoch_times_line_up_with_the_probe() {
        let began = Instant::now();
        let stalls = probed(began, &[(2_000, 2_600)]);
        let run = stalls.at_epoch_millis(1_001_900, 1_003_100);
        assert_eq!(run.took(), ms(1_200));
        assert_eq!(stalls.covered(run), ms(600));
        assert_eq!(
            stalls.at_epoch_millis(999_000, 999_500).began,
            began - ms(1_000)
        );
    }

    #[test]
    fn the_probe_records_a_stall_when_its_thread_cannot_run() -> Result<()> {
        let probe = Probe::start()?;
        thread::sleep(ms(30));
        let stalls = probe.stop()?;
        let summary = stalls.summary();
        assert!(summary.wakes > 5, "{summary:?}");
        assert!(summary.watched_ms >= 30.0, "{summary:?}");
        Ok(())
    }
}
