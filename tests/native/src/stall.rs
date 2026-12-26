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

pub struct Samples {
    judged: Vec<Span>,
    baseline: Vec<Span>,
}

impl Samples {
    pub fn judged(judged: Vec<Span>) -> Self {
        Self {
            judged,
            baseline: Vec::new(),
        }
    }

    pub fn against(self, baseline: Vec<Span>) -> Self {
        Self { baseline, ..self }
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
    ours_ns: Option<u64>,
    tasks: Vec<Task>,
}

impl Reading {
    fn take(cpus: &[u32]) -> Result<Self> {
        let at = Instant::now();
        let host_busy_ns = host_busy_ns(&fs::read_to_string("/proc/stat")?, cpus)
            .context("/proc/stat has no line for the CPUs this run may use")?;
        let (mut tasks, mut ours_ns) = (Vec::new(), Some(0));
        let processes = fs::read_dir("/proc")?
            .flatten()
            .filter(|entry| entry.file_name().to_str().is_some_and(is_process));
        for process in processes {
            let own = fs::read_to_string(process.path().join("stat"))
                .ok()
                .and_then(|text| process_ns(&text));
            ours_ns = ours_ns.zip(own).map(|(sum, own)| sum + own);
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
        tasks.dedup_by_key(|task| task.id);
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

fn host_busy_ns(stat: &str, cpus: &[u32]) -> Option<u64> {
    let busy = stat
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let cpu: u32 = fields.next()?.strip_prefix("cpu")?.parse().ok()?;
            cpus.contains(&cpu).then_some(())?;
            let ticks: Vec<u64> = fields
                .map(|field| field.parse().ok())
                .collect::<Option<_>>()?;
            Some(
                [0, 1, 2, 5, 6, 7]
                    .iter()
                    .map(|index| ticks.get(*index).copied().unwrap_or_default())
                    .sum::<u64>(),
            )
        })
        .collect::<Vec<u64>>();
    (busy.len() == cpus.len() && !busy.is_empty()).then(|| busy.iter().sum::<u64>() * TICK_NS)
}

fn allowed_cpus(status: &str) -> Option<Vec<u32>> {
    let list = status
        .lines()
        .find_map(|line| line.strip_prefix("Cpus_allowed_list:"))?;
    let mut cpus = Vec::new();
    for part in list.trim().split(',') {
        let (from, to) = part.split_once('-').unwrap_or((part, part));
        cpus.extend(from.trim().parse::<u32>().ok()?..=to.trim().parse::<u32>().ok()?);
    }
    (!cpus.is_empty()).then_some(cpus)
}

fn is_process(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit())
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
    cores: u64,
    stop: Arc<AtomicBool>,
    worker: JoinHandle<Result<Vec<Reading>>>,
}

impl Probe {
    pub fn start() -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let asked = Arc::clone(&stop);
        let cpus = allowed_cpus(&fs::read_to_string("/proc/self/status")?)
            .context("/proc/self/status names no CPUs this run may use")?;
        Reading::take(&cpus).context("The stall probe cannot read the scheduler's counts")?;
        let cores = cpus.len() as u64;
        let (began, wall) = (Instant::now(), SystemTime::now());
        let worker = thread::Builder::new()
            .name("stall-probe".into())
            .spawn(move || watch(began, &asked, &cpus))?;
        Ok(Self {
            began,
            wall,
            cores,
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
            cores: self.cores,
            readings,
        })
    }
}

fn watch(began: Instant, stop: &AtomicBool, cpus: &[u32]) -> Result<Vec<Reading>> {
    let mut due = began;
    let mut readings = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            thread::sleep(wait);
        }
        readings.push(Reading::take(cpus)?);
        due += PERIOD;
    }
    readings.push(Reading::take(cpus)?);
    Ok(readings)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Held {
    waited: Duration,
    host_share: f64,
    foreign: Duration,
}

impl Held {
    fn excused(self) -> Duration {
        self.waited.mul_f64(self.host_share).min(self.foreign)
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
        let waits: Vec<u64> = last
            .since(first)
            .map(|(before, after)| after.waited_ns.saturating_sub(before.waited_ns))
            .collect();
        let (longest, waited) = (
            waits.iter().copied().max().unwrap_or_default(),
            waits.iter().sum::<u64>(),
        );
        let (Some(before), Some(after)) = (first.ours_ns, last.ours_ns) else {
            return Held::default();
        };
        let Some(ours) = after.checked_sub(before) else {
            return Held::default();
        };
        let cores = self.cores.max(1);
        let window = u64::try_from((last.at - first.at).as_nanos()).unwrap_or(u64::MAX);
        let foreign = last
            .host_busy_ns
            .saturating_sub(first.host_busy_ns)
            .saturating_sub(ours);
        let overflow = (ours + waited).saturating_sub(window.saturating_mul(cores));
        let unexplained = waited.saturating_sub(overflow) as f64 / waited.max(1) as f64;
        let outside = foreign as f64 / (foreign + ours).max(1) as f64;
        Held {
            waited: Duration::from_nanos(longest),
            host_share: unexplained * outside,
            foreign: Duration::from_nanos(foreign / cores),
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
    host_share: f64,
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

pub fn judge(
    stalls: &Stalls,
    samples: &Samples,
    holds: impl Fn(&[Elapsed], &[Elapsed]) -> bool,
) -> Timed {
    let spans = &samples.judged;
    let held: Vec<Held> = spans.iter().map(|span| stalls.held(*span)).collect();
    let took: Vec<Elapsed> = spans.iter().map(|span| span.took.into()).collect();
    let baseline: Vec<Elapsed> = samples
        .baseline
        .iter()
        .map(|span| span.took.into())
        .collect();
    let excused: Vec<Elapsed> = spans
        .iter()
        .zip(&held)
        .map(|(span, held)| span.took.saturating_sub(held.excused()).into())
        .collect();
    let outcome = if holds(&took, &baseline) {
        Outcome::Held
    } else if holds(&excused, &baseline) {
        Outcome::HostStalled
    } else {
        Outcome::Missed
    };
    Timed {
        outcome,
        rule: "A missed limit is blamed on the host only when it holds once each judged sample, never a baseline sample, is shortened by its excused time. That is the longest any task in the run waited for a CPU inside the sample, times the share of the waiting the run's own demand cannot explain, times the share of the machine's busy time used by processes outside the run, capped by that outside time per CPU the run may use",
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
                host_share: held.host_share,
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
                ours_ns: Some(if foreign { 0 } else { busy }),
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

    fn under_limit(took: &[Elapsed], _: &[Elapsed]) -> bool {
        took.iter().all(|took| took.within(ECHO_CEILING))
    }

    fn late_key(began: Instant) -> Samples {
        Samples::judged(vec![
            Span::new(began + ms(100), ms(40)),
            Span::new(began + ms(1_000), ms(130)),
            Span::new(began + ms(2_000), ms(45)),
        ])
    }

    fn outcome(stalls: &[(u64, u64)]) -> Outcome {
        let began = Instant::now();
        judge(&probed(began, stalls), &late_key(began), under_limit).outcome()
    }

    fn layout(
        began: Instant,
        cores: u64,
        (from, to): (u64, u64),
        (ours_ms, foreign_ms, wait_ms): (u64, u64, u64),
    ) -> Stalls {
        let (mut ours, mut waited, mut busy) = (0, 0, 0);
        let readings = (0..1_000u64)
            .map(|step| {
                let at = step * 10;
                if (from..to).contains(&at) {
                    ours += ours_ms * 1_000_000;
                    waited += wait_ms * 1_000_000;
                    busy += (ours_ms + foreign_ms) * 1_000_000;
                }
                Reading {
                    at: began + ms(at + 10),
                    host_busy_ns: busy,
                    ours_ns: Some(ours),
                    tasks: vec![Task {
                        id: 7,
                        waited_ns: waited,
                    }],
                }
            })
            .collect();
        Stalls {
            began,
            wall: UNIX_EPOCH + ms(1_000_000),
            ended: began + ms(10_000),
            cores,
            readings,
        }
    }

    #[test]
    fn a_run_that_keeps_most_of_the_machine_busy_itself_is_not_excused_by_light_outside_work() {
        let began = Instant::now();
        let quiet = layout(began, 4, (1_000, 1_130), (40, 0, 5));
        let shared = layout(began, 4, (1_000, 1_130), (30, 10, 5));
        assert_eq!(
            judge(&quiet, &late_key(began), under_limit).outcome(),
            Outcome::Missed
        );
        assert_eq!(
            judge(&shared, &late_key(began), under_limit).outcome(),
            Outcome::Missed
        );
    }

    #[test]
    fn a_run_that_asks_for_more_cpu_than_the_machine_has_is_not_excused() {
        let began = Instant::now();
        let flooded = layout(began, 4, (1_000, 1_130), (35, 5, 10));
        assert_eq!(
            judge(&flooded, &late_key(began), under_limit).outcome(),
            Outcome::Missed
        );
    }

    #[test]
    fn outside_work_that_fills_the_machine_excuses_a_light_run() {
        let began = Instant::now();
        let burst = layout(began, 4, (1_000, 1_130), (2, 38, 5));
        assert_eq!(
            judge(&burst, &late_key(began), under_limit).outcome(),
            Outcome::HostStalled
        );
    }

    #[test]
    fn a_stall_in_a_baseline_sample_never_shortens_it() {
        let began = Instant::now();
        let stalls = probed(began, &[(50, 250)]);
        let spans = |from: u64, took: &[u64]| -> Vec<Span> {
            took.iter()
                .enumerate()
                .map(|(index, took)| Span::new(began + ms(from + index as u64 * 2_000), ms(*took)))
                .collect()
        };
        let samples =
            Samples::judged(spans(1_000, &[400; 4])).against(spans(0, &[300, 320, 330, 340]));
        let within_band = |drag: &[Elapsed], rest: &[Elapsed]| {
            let fastest = rest
                .iter()
                .map(|took| took.micros())
                .min()
                .unwrap_or_default();
            let slowest = rest
                .iter()
                .map(|took| took.micros())
                .max()
                .unwrap_or_default();
            let mut drag: Vec<u64> = drag.iter().map(|took| took.micros()).collect();
            drag.sort_unstable();
            drag[drag.len() / 2] <= 2 * slowest - fastest
        };
        assert_eq!(
            judge(&stalls, &samples, within_band).outcome(),
            Outcome::Missed
        );
    }

    #[test]
    fn the_machine_s_busy_time_counts_only_the_cpus_this_run_may_use() {
        let stat = "cpu  99 99 99 0 0 0 0 0 0 0\ncpu0 1 0 0 9 0 0 0 0 0 0\ncpu1 2 0 0 9 0 0 0 0 0 0\ncpu2 4 0 0 9 0 0 0 0 0 0\n";
        assert_eq!(host_busy_ns(stat, &[0, 2]), Some(5 * TICK_NS));
        assert_eq!(host_busy_ns(stat, &[0, 3]), None);
        assert_eq!(
            allowed_cpus("Name:\tx\nCpus_allowed_list:\t0-2,5\n"),
            Some(vec![0, 1, 2, 5])
        );
        assert_eq!(allowed_cpus("Name:\tx\n"), None);
    }

    #[test]
    fn only_numbered_process_folders_are_read_so_this_process_counts_once() {
        assert!(is_process("4127"));
        assert!(!is_process("self"));
        assert!(!is_process("thread-self"));
        assert!(!is_process(""));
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
            ours_ns: Some(ours_ms * 1_000_000),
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
            judge(
                &stalls,
                &Samples::judged(vec![Span::new(began, ms(200))]),
                under_limit
            )
            .outcome(),
            Outcome::Missed
        );
    }

    #[test]
    fn a_reading_that_could_not_count_every_run_process_excuses_nothing() {
        let began = Instant::now();
        let reading = |at, busy_ms: u64, ours_ms: Option<u64>, waited_ms: u64| Reading {
            at: began + ms(at),
            host_busy_ns: busy_ms * 1_000_000,
            ours_ns: ours_ms.map(|ours| ours * 1_000_000),
            tasks: vec![Task {
                id: 7,
                waited_ns: waited_ms * 1_000_000,
            }],
        };
        let stalls = |last| Stalls {
            began,
            wall: UNIX_EPOCH,
            ended: began + ms(400),
            cores: 4,
            readings: vec![reading(0, 1_000, Some(1_000), 0), last],
        };
        let span = Span::new(began, ms(200));
        let counted = stalls(reading(200, 1_600, Some(1_600), 80));
        assert_eq!(counted.held(span).excused(), Duration::ZERO);
        let missed = stalls(reading(200, 1_600, None, 80));
        assert_eq!(missed.held(span), Held::default());
        let shrank = stalls(reading(200, 1_600, Some(900), 80));
        assert_eq!(shrank.held(span), Held::default());
    }

    #[test]
    fn a_sample_with_fewer_than_two_readings_inside_it_excuses_nothing() {
        let began = Instant::now();
        let stalls = probed(began, &[(0, 10_000)]);
        assert_eq!(
            stalls.held(Span::new(began + ms(12), ms(9))),
            Held::default()
        );
        let none = Stalls {
            began,
            wall: UNIX_EPOCH,
            ended: began,
            cores: 4,
            readings: Vec::new(),
        };
        assert_eq!(none.held(Span::new(began, ms(500))), Held::default());
        assert_eq!(none.summary().longest_excused_ms, None);
    }

    #[test]
    fn with_no_outside_work_no_sample_is_ever_excused_whatever_the_run_waits() {
        let began = Instant::now();
        for cores in [1, 4, 24] {
            for ours_ms in [0, 5, 10, 40, 240] {
                for wait_ms in [0, 1, 5, 10, 100, 1_000] {
                    let quiet = layout(began, cores, (1_000, 1_130), (ours_ms, 0, wait_ms));
                    let held = quiet.held(Span::new(began + ms(1_000), ms(130)));
                    assert_eq!(
                        held.excused(),
                        Duration::ZERO,
                        "{cores} {ours_ms} {wait_ms}"
                    );
                    assert_ne!(
                        judge(&quiet, &late_key(began), under_limit).outcome(),
                        Outcome::HostStalled
                    );
                }
            }
        }
    }

    #[test]
    fn known_limit_an_unrelated_run_thread_waiting_under_outside_load_excuses_a_slow_sleep() {
        let began = Instant::now();
        let loaded = layout(began, 4, (1_000, 1_085), (2, 38, 5));
        let slept = Samples::judged(vec![Span::new(began + ms(1_000), ms(85))]);
        let under = |took: &[Elapsed], _: &[Elapsed]| {
            took.iter()
                .all(|took| took.under(crate::native::ECHO_LIMIT))
        };
        assert_eq!(
            judge(&loaded, &slept, under).outcome(),
            Outcome::HostStalled
        );
    }

    #[test]
    fn known_limit_run_threads_stacked_on_one_cpu_beside_outside_work_on_another_are_excused() {
        let began = Instant::now();
        let stacked = layout(began, 4, (1_000, 1_130), (10, 10, 5));
        assert_eq!(
            judge(&stacked, &late_key(began), under_limit).outcome(),
            Outcome::HostStalled
        );
    }

    #[test]
    fn a_held_limit_holds_whatever_the_probe_saw() {
        let began = Instant::now();
        let quick = Samples::judged(vec![Span::new(began, ms(40))]);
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
        let stat = "cpu  10 2 3 400 5 6 7 8 0 0\ncpu0 10 2 3 400 5 6 7 8 0 0\n";
        assert_eq!(
            host_busy_ns(stat, &[0]),
            Some((10 + 2 + 3 + 6 + 7 + 8) * TICK_NS)
        );
        assert_eq!(host_busy_ns("intr 1 2\n", &[0]), None);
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
