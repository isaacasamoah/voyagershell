use crate::native::Elapsed;
use anyhow::{Context, Result, anyhow};
use serde::Serialize;
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PERIOD: Duration = Duration::from_millis(10);
const TICK_NS: u64 = 10_000_000;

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

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Task {
    id: u32,
    waited_ns: u64,
}

#[derive(Clone, Debug)]
struct Reading {
    at: Instant,
    host_busy_ns: u64,
    ours_ns: u64,
    tasks: Vec<Task>,
}

impl Reading {
    fn take() -> Result<Self> {
        let at = Instant::now();
        let host_busy_ns = host_busy_ns(&fs::read_to_string("/proc/stat")?)
            .context("/proc/stat has no cpu line")?;
        let (mut tasks, mut ours_ns) = (Vec::new(), 0);
        for process in fs::read_dir("/proc")?.flatten() {
            ours_ns += fs::read_to_string(process.path().join("stat"))
                .ok()
                .and_then(|text| process_ns(&text))
                .unwrap_or_default();
            let Ok(threads) = fs::read_dir(process.path().join("task")) else {
                continue;
            };
            for thread in threads.flatten() {
                let id = thread.file_name().to_str().and_then(|id| id.parse().ok());
                let waited = fs::read_to_string(thread.path().join("schedstat"))
                    .ok()
                    .and_then(|text| waited_ns(&text));
                if let (Some(id), Some(waited_ns)) = (id, waited) {
                    tasks.push(Task { id, waited_ns });
                }
            }
        }
        tasks.sort_unstable_by_key(|task| task.id);
        Ok(Self {
            at,
            host_busy_ns,
            ours_ns,
            tasks,
        })
    }

    fn since<'a>(&'a self, earlier: &'a Reading) -> impl Iterator<Item = (Task, Task)> + 'a {
        self.tasks.iter().filter_map(|task| {
            let before = earlier
                .tasks
                .binary_search_by_key(&task.id, |old| old.id)
                .ok()?;
            Some((earlier.tasks[before], *task))
        })
    }
}

fn host_busy_ns(stat: &str) -> Option<u64> {
    let line = stat.lines().find(|line| line.starts_with("cpu "))?;
    let ticks: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .map(|field| field.parse().ok())
        .collect::<Option<_>>()?;
    let busy = [0, 1, 2, 5, 6, 7]
        .iter()
        .map(|index| ticks.get(*index).copied().unwrap_or_default())
        .sum::<u64>();
    Some(busy * TICK_NS)
}

fn waited_ns(schedstat: &str) -> Option<u64> {
    schedstat.split_whitespace().nth(1)?.parse().ok()
}

fn process_ns(stat: &str) -> Option<u64> {
    let fields: Vec<&str> = stat
        .get(stat.rfind(')')? + 1..)?
        .split_whitespace()
        .collect();
    let ticks = fields
        .get(11..15)?
        .iter()
        .map(|field| field.parse::<u64>().ok())
        .sum::<Option<u64>>()?;
    Some(ticks * TICK_NS)
}

pub struct Probe {
    began: Instant,
    wall: SystemTime,
    stop: Arc<AtomicBool>,
    worker: JoinHandle<Result<Vec<Reading>>>,
}

impl Probe {
    pub fn start() -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let asked = Arc::clone(&stop);
        Reading::take().context("The stall probe cannot read the scheduler's counts")?;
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
        let readings = self
            .worker
            .join()
            .map_err(|_| anyhow!("The stall probe thread panicked"))??;
        Ok(Stalls {
            began: self.began,
            wall: self.wall,
            ended: Instant::now(),
            cores: cores(),
            readings,
        })
    }
}

fn cores() -> u64 {
    thread::available_parallelism().map_or(1, |cores| cores.get() as u64)
}

fn watch(began: Instant, stop: &AtomicBool) -> Result<Vec<Reading>> {
    let mut due = began;
    let mut readings = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            thread::sleep(wait);
        }
        readings.push(Reading::take()?);
        due += PERIOD;
    }
    readings.push(Reading::take()?);
    Ok(readings)
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Held {
    waited: Duration,
    foreign: Duration,
}

impl Held {
    fn excused(self) -> Duration {
        self.waited.min(self.foreign)
    }
}

pub struct Stalls {
    began: Instant,
    wall: SystemTime,
    ended: Instant,
    cores: u64,
    readings: Vec<Reading>,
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

    fn between(&self, first: &Reading, last: &Reading) -> Held {
        let waited = last
            .since(first)
            .map(|(before, after)| after.waited_ns.saturating_sub(before.waited_ns))
            .max()
            .unwrap_or_default();
        let ours = last.ours_ns.saturating_sub(first.ours_ns);
        let foreign = last
            .host_busy_ns
            .saturating_sub(first.host_busy_ns)
            .saturating_sub(ours)
            / self.cores.max(1);
        Held {
            waited: Duration::from_nanos(waited),
            foreign: Duration::from_nanos(foreign),
        }
    }

    fn held(&self, span: Span) -> Held {
        let first = self
            .readings
            .iter()
            .find(|reading| reading.at >= span.began);
        let last = self
            .readings
            .iter()
            .rev()
            .find(|reading| reading.at <= span.ended());
        match (first, last) {
            (Some(first), Some(last)) if first.at < last.at => self.between(first, last),
            _ => Held::default(),
        }
    }

    fn summary(&self) -> Summary {
        let held: Vec<Held> = self
            .readings
            .windows(2)
            .map(|pair| self.between(&pair[0], &pair[1]))
            .collect();
        let longest = |pick: fn(&Held) -> Duration| held.iter().map(pick).max().map(millis);
        Summary {
            period_ms: millis(PERIOD),
            readings: self.readings.len(),
            cores: self.cores,
            watched_ms: millis(self.ended - self.began),
            foreign_ms: millis(held.iter().map(|held| held.foreign).sum()),
            longest_wait_ms: longest(|held| held.waited),
            longest_foreign_ms: longest(|held| held.foreign),
            longest_excused_ms: longest(|held| held.excused()),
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
    readings: usize,
    cores: u64,
    watched_ms: f64,
    foreign_ms: f64,
    longest_wait_ms: Option<f64>,
    longest_foreign_ms: Option<f64>,
    longest_excused_ms: Option<f64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Overlap {
    sample: usize,
    at_ms: f64,
    took_ms: f64,
    waited_ms: f64,
    foreign_ms: f64,
    excused_ms: f64,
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
    let held: Vec<Held> = spans.iter().map(|span| stalls.held(*span)).collect();
    let took: Vec<Elapsed> = spans.iter().map(|span| span.took.into()).collect();
    let excused: Vec<Elapsed> = spans
        .iter()
        .zip(&held)
        .map(|(span, held)| span.took.saturating_sub(held.excused()).into())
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
        rule: "A missed limit is blamed on the host only when it holds once each sample is shortened by the time it was excused: the longest any task in the run waited for a CPU inside the sample, capped by the CPU time other processes on the machine used inside it, per core",
        probe: stalls.summary(),
        overlapping: spans
            .iter()
            .zip(&held)
            .enumerate()
            .filter(|(_, (_, held))| held.excused() > Duration::ZERO)
            .map(|(sample, (span, held))| Overlap {
                sample,
                at_ms: stalls.offset(span.began),
                took_ms: millis(span.took),
                waited_ms: millis(held.waited),
                foreign_ms: millis(held.foreign),
                excused_ms: millis(held.excused()),
            })
            .collect(),
    }
}

#[cfg(test)]
pub fn probed(began: Instant, stalls: &[(u64, u64)]) -> Stalls {
    contended(began, stalls, true)
}

#[cfg(test)]
fn contended(began: Instant, stalls: &[(u64, u64)], foreign: bool) -> Stalls {
    let tick = PERIOD.as_millis() as u64;
    let cores = 4;
    let (mut waited, mut busy) = (0, 0);
    let readings = (0..1_000)
        .map(|step| {
            let at = step * tick;
            if stalls.iter().any(|(from, to)| (*from..*to).contains(&at)) {
                waited += tick * 1_000_000;
                busy += cores * tick * 1_000_000;
            }
            Reading {
                at: began + Duration::from_millis(at + tick),
                host_busy_ns: busy,
                ours_ns: if foreign { 0 } else { busy },
                tasks: vec![Task {
                    id: 7,
                    waited_ns: waited,
                }],
            }
        })
        .collect();
    Stalls {
        began,
        wall: UNIX_EPOCH + Duration::from_millis(1_000_000),
        ended: began + Duration::from_millis(10_000),
        cores,
        readings,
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
            Span::new(began + ms(1_000), ms(130)),
            Span::new(began + ms(2_000), ms(45)),
        ]
    }

    fn outcome(stalls: &[(u64, u64)]) -> Outcome {
        let began = Instant::now();
        judge(&probed(began, stalls), &late_key(began), under_limit).outcome()
    }

    #[test]
    fn a_stall_inside_the_late_sample_that_covers_the_miss_blames_the_host() {
        let began = Instant::now();
        let timed = judge(
            &probed(began, &[(1_040, 1_080)]),
            &late_key(began),
            under_limit,
        );
        assert_eq!(timed.outcome(), Outcome::HostStalled);
        let value = serde_json::to_value(&timed).unwrap();
        assert_eq!(value["outcome"], "host-stalled");
        assert_eq!(value["overlapping"][0]["sample"], 1);
        assert_eq!(value["overlapping"][0]["excusedMs"], 40.0);
    }

    #[test]
    fn a_stall_inside_the_late_sample_shorter_than_the_miss_blames_the_product() {
        assert_eq!(outcome(&[(1_040, 1_060)]), Outcome::Missed);
    }

    #[test]
    fn a_long_stall_outside_the_late_sample_blames_the_product() {
        assert_eq!(outcome(&[(500, 900), (1_200, 1_600)]), Outcome::Missed);
    }

    #[test]
    fn only_the_part_of_a_stall_inside_the_sample_counts() {
        assert_eq!(outcome(&[(950, 1_020)]), Outcome::Missed);
        assert_eq!(outcome(&[(950, 1_050)]), Outcome::HostStalled);
    }

    #[test]
    fn waiting_for_a_cpu_the_run_itself_keeps_busy_blames_the_product() {
        let began = Instant::now();
        let own = contended(began, &[(1_000, 1_130)], false);
        assert_eq!(
            judge(&own, &late_key(began), under_limit).outcome(),
            Outcome::Missed
        );
    }

    #[test]
    fn a_thread_that_exits_inside_the_sample_is_not_outside_work() {
        let began = Instant::now();
        let task = |id, waited_ns| Task { id, waited_ns };
        let reading = |at, busy_ms: u64, ours_ms: u64, tasks| Reading {
            at: began + ms(at),
            host_busy_ns: busy_ms * 1_000_000,
            ours_ns: ours_ms * 1_000_000,
            tasks,
        };
        let stalls = Stalls {
            began,
            wall: UNIX_EPOCH,
            ended: began + ms(400),
            cores: 4,
            readings: vec![
                reading(0, 0, 0, vec![task(7, 0), task(8, 0)]),
                reading(200, 480, 480, vec![task(7, 60_000_000)]),
            ],
        };
        let held = stalls.held(Span::new(began, ms(200)));
        assert_eq!(held.waited, ms(60));
        assert_eq!(held.foreign, Duration::ZERO);
        assert_eq!(
            judge(&stalls, &[Span::new(began, ms(200))], under_limit).outcome(),
            Outcome::Missed
        );
    }

    #[test]
    fn a_held_limit_holds_whatever_the_probe_saw() {
        let began = Instant::now();
        let quick = [Span::new(began, ms(40))];
        assert_eq!(
            judge(&probed(began, &[(0, 40)]), &quick, under_limit).outcome(),
            Outcome::Held
        );
    }

    #[test]
    fn a_printer_s_epoch_times_line_up_with_the_probe() {
        let began = Instant::now();
        let stalls = probed(began, &[(2_000, 2_600)]);
        let run = stalls.at_epoch_millis(1_001_900, 1_003_100);
        assert_eq!(run.took(), ms(1_200));
        assert_eq!(stalls.held(run).excused(), ms(600));
        assert_eq!(
            stalls.at_epoch_millis(999_000, 999_500).began,
            began - ms(1_000)
        );
    }

    #[test]
    fn the_counts_parse_from_the_kernel_s_text() {
        let stat = "cpu  10 2 3 400 5 6 7 8 0 0\ncpu0 1 1 1 1 1 1 1 1 0 0\n";
        assert_eq!(host_busy_ns(stat), Some((10 + 2 + 3 + 6 + 7 + 8) * TICK_NS));
        assert_eq!(host_busy_ns("intr 1 2\n"), None);
        assert_eq!(waited_ns("123 456 7\n"), Some(456));
        assert_eq!(waited_ns("garbled"), None);
        let stat = "42 (a (b) c) S 1 42 42 0 -1 4194304 10 0 0 0 7 3 20 5 20 0 1 0 100 0 0";
        assert_eq!(process_ns(stat), Some((7 + 3 + 20 + 5) * TICK_NS));
        let own = fs::read_to_string("/proc/self/stat").unwrap();
        assert!(process_ns(&own).is_some(), "{own}");
    }

    #[test]
    fn the_probe_reads_this_process_and_the_machine() -> Result<()> {
        let probe = Probe::start()?;
        thread::sleep(ms(60));
        let stalls = probe.stop()?;
        let summary = stalls.summary();
        assert!(summary.readings >= 3, "{summary:?}");
        assert!(
            stalls.readings[0]
                .tasks
                .iter()
                .any(|task| task.id == std::process::id()),
            "{summary:?}"
        );
        Ok(())
    }
}
