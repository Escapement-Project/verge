//! Wake-ups in a recorded current: where a board that sleeps wakes, works and goes back to sleep.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_egui::Viewer;
use escapement_tickwave_egui::view::{Error, Recording};

/// The wake-ups that start and end in an interval, on average.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WakeUps {
    pub count: u64,
    /// Ticks from one's start to the next one's, where two starts follow each other.
    pub every: Option<f64>,
    /// Ticks awake.
    pub awake: f64,
    /// Amps times ticks, while awake.
    pub charge: f64,
}

/// How far a board's current awake stands over its current asleep, at least, in standard deviations
/// of the latter. Noise, or a ripple, that crosses both levels stays under it.
const CLEAR: f64 = 5.0;

/// Samples read between two looks at whether the reading is still wanted.
const PIECE: u64 = 1 << 18;

enum State {
    /// Before the first sample asleep, so a wake-up under way isn't taken for a whole one.
    Unknown,
    Asleep,
    Awake {
        since: i64,
        charge: f64,
    },
}

/// Takes a current's samples in time order. A wake-up starts where the current passes `mean`, the
/// interval's average, and ends where it falls under `low`, halfway from there to what the board
/// draws in between.
struct Finder {
    mean: f64,
    low: f64,
    period: f64,
    state: State,
    /// Where the last wake-up started, with nothing lost since.
    started: Option<i64>,
    /// Starts that follow another, and the ticks between them.
    cycles: (u64, i64),
    count: u64,
    awake: i64,
    charge: f64,
    /// The samples asleep, their sum and the sum of their squares.
    asleep: (u64, f64, f64),
}

impl Finder {
    /// `floor` is the average of the samples under `mean`, which a few stray ones don't move.
    fn new(mean: f64, floor: f64, period: f64) -> Self {
        Self {
            mean,
            low: f64::midpoint(floor, mean),
            period,
            state: State::Unknown,
            started: None,
            cycles: (0, 0),
            count: 0,
            awake: 0,
            charge: 0.0,
            asleep: (0, 0.0, 0.0),
        }
    }

    fn sample(&mut self, tick: i64, amps: f64) {
        match &mut self.state {
            State::Unknown if amps >= self.low => return,
            State::Unknown => {}
            State::Asleep if amps > self.mean => {
                if let Some(before) = self.started.replace(tick) {
                    self.cycles.0 += 1;
                    self.cycles.1 += tick - before;
                }
                self.state = State::Awake {
                    since: tick,
                    charge: amps * self.period,
                };
                return;
            }
            State::Asleep => {}
            State::Awake { charge, .. } if amps >= self.low => {
                *charge += amps * self.period;
                return;
            }
            State::Awake { since, charge } => {
                self.count += 1;
                self.awake += tick - *since;
                self.charge += *charge;
            }
        }
        self.state = State::Asleep;
        self.asleep.0 += 1;
        self.asleep.1 += amps;
        self.asleep.2 += amps * amps;
    }

    /// Samples are missing here, and whatever happened meanwhile with them.
    fn gap(&mut self) {
        self.state = State::Unknown;
        self.started = None;
    }

    /// None without a whole wake-up, or where awake and asleep are too alike.
    fn found(&self) -> Option<WakeUps> {
        if self.count == 0 {
            return None;
        }
        let awake = self.charge / self.awake as f64;
        let n = self.asleep.0.max(1) as f64;
        let asleep = self.asleep.1 / n;
        let wobble = (self.asleep.2 / n - asleep * asleep).max(0.0).sqrt();
        (awake - asleep > CLEAR * wobble).then(|| WakeUps {
            count: self.count,
            every: (self.cycles.0 > 0).then_some(self.cycles.1 as f64 / self.cycles.0 as f64),
            awake: self.awake as f64 / self.count as f64,
            charge: self.charge / self.count as f64,
        })
    }
}

/// The wake-ups in `interval` of `channel`, a current whose average there is `mean`. It reads every
/// sample twice, so it belongs on a thread of its own.
pub fn over(
    viewer: &Viewer,
    channel: usize,
    interval: &Range<i64>,
    mean: f64,
    cancel: &AtomicBool,
) -> Result<Option<WakeUps>, Error> {
    let (samples, period) = viewer.recording(|r| {
        let grid = r.runs(channel)?.grid;
        let samples = r.index_at(channel, interval.start)?..r.index_at(channel, interval.end)?;
        Ok::<_, Error>((samples, grid.step() as f64 / grid.d() as f64))
    })?;
    let (mut under, mut sum) = (0u64, 0.0);
    in_pieces(viewer, &samples, |r, piece| {
        r.each_sample(channel, piece.start, piece.end, cancel, |_, amps, _| {
            if amps < mean {
                under += 1;
                sum += amps;
            }
            Ok(())
        })
    })?;
    if under == 0 {
        return Ok(None);
    }
    let mut finder = Finder::new(mean, sum / under as f64, period);
    let mut last: Option<i64> = None;
    in_pieces(viewer, &samples, |r, piece| {
        let runs = r.runs(channel)?;
        let first = runs.tick(piece.start);
        let evenly = |i: u64| first + ((i - piece.start) as f64 * period).round() as i64;
        let whole = runs.tick(piece.end - 1) == evenly(piece.end - 1);
        r.each_sample(channel, piece.start, piece.end, cancel, |i, amps, _| {
            let tick = if whole { evenly(i) } else { runs.tick(i) };
            if last.is_some_and(|last| (tick - last) as f64 > 1.5 * period) {
                finder.gap();
            }
            last = Some(tick);
            finder.sample(tick, amps);
            Ok(())
        })
    })?;
    Ok(finder.found())
}

/// Calls `read` with a piece of `samples` at a time, since the view waits for a reader before it
/// opens its file again.
fn in_pieces(
    viewer: &Viewer,
    samples: &Range<u64>,
    mut read: impl FnMut(&Recording, Range<u64>) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut at = samples.start;
    while at < samples.end {
        let to = samples.end.min(at + PIECE);
        viewer.recording(|r| read(r, at..to))?;
        at = to;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a finder makes of `amps`, one a tick, with samples missing before each of `gaps`.
    fn found(amps: &[f64], gaps: &[usize]) -> Option<WakeUps> {
        let mean = amps.iter().sum::<f64>() / amps.len() as f64;
        let under: Vec<f64> = amps.iter().copied().filter(|&a| a < mean).collect();
        if under.is_empty() {
            return None;
        }
        let floor = under.iter().sum::<f64>() / under.len() as f64;
        let mut finder = Finder::new(mean, floor, 1.0);
        for (i, &a) in amps.iter().enumerate() {
            if gaps.contains(&i) {
                finder.gap();
            }
            finder.sample(i as i64, a);
        }
        finder.found()
    }

    /// Asleep at 20 µA, and awake for 10 ticks in every 100, from tick 50 on.
    fn node(ticks: usize, awake: impl Fn(usize) -> f64) -> Vec<f64> {
        (0..ticks)
            .map(|i| match (i + 50) % 100 {
                k @ 0..10 => awake(k),
                _ => 20e-6,
            })
            .collect()
    }

    #[test]
    fn a_board_that_wakes_every_hundred_ticks() {
        let w = found(&node(1000, |_| 5e-3), &[]).unwrap();
        assert_eq!((w.count, w.every, w.awake), (10, Some(100.0), 10.0));
        assert!((w.charge - 50e-3).abs() < 1e-9, "{w:?}");
    }

    /// The radio's bursts on top of the processor's current are one wake-up, not several.
    #[test]
    fn bursts_while_awake_are_one_wake_up() {
        // The second one drops under the average, 230 µA, between bursts, but not halfway to 20.
        for (burst, between) in [(16e-3, 4e-3), (5e-3, 200e-6)] {
            let amps = node(1000, |k| if k % 3 == 0 { burst } else { between });
            let w = found(&amps, &[]).unwrap();
            assert_eq!((w.count, w.every, w.awake), (10, Some(100.0), 10.0));
        }
    }

    /// The first and last are cut short by the interval's ends: they give no length or charge.
    #[test]
    fn a_wake_up_the_interval_cuts_is_not_counted() {
        let whole = node(1000, |_| 5e-3);
        // From inside one to inside another.
        let w = found(&whole[55..955], &[]).unwrap();
        assert_eq!((w.count, w.every, w.awake), (8, Some(100.0), 10.0));
    }

    /// Two wake-ups were lost: the time across them is no period, and the one under way when the
    /// samples stopped has no length.
    #[test]
    fn lost_samples_end_a_period() {
        let mut amps = node(1000, |_| 5e-3);
        amps.drain(355..620);
        let w = found(&amps, &[355]).unwrap();
        assert_eq!((w.every, w.awake), (Some(100.0), 10.0));
        assert_eq!(w.count, 7);
    }

    /// A board that idles instead of sleeping, at over half its average current, with a stray
    /// reading of 0 now and then.
    #[test]
    fn a_high_current_in_between_still_shows_the_wake_ups() {
        let mut amps = node(1000, |_| 16e-3);
        for (i, a) in amps.iter_mut().enumerate() {
            if *a < 1e-3 {
                *a = if i % 90 == 0 { 0.0 } else { 1.86e-3 };
            }
        }
        let w = found(&amps, &[]).unwrap();
        assert_eq!((w.count, w.every, w.awake), (10, Some(100.0), 10.0));
        // Awake at under twice what it draws in between.
        for a in &mut amps {
            *a = if *a > 10e-3 { 3e-3 } else { a.max(1.86e-3) };
        }
        assert_eq!(found(&amps, &[]).unwrap().count, 10);
    }

    #[test]
    fn a_board_that_never_sleeps_has_no_wake_ups() {
        // Noise from nothing to twice the average.
        let noisy: Vec<f64> = (0..1000).map(|i| (i * 7919 % 101) as f64 * 1e-5).collect();
        assert_eq!(found(&noisy, &[]), None);
        let ripple: Vec<f64> = (0..1000)
            .map(|i| 5e-3 + 1e-3 * (f64::from(i) * 0.1).sin())
            .collect();
        assert_eq!(found(&ripple, &[]), None);
        assert_eq!(found(&[5e-3; 1000], &[]), None);
    }

    #[test]
    fn one_wake_up_has_a_length_and_a_charge_but_no_period() {
        let w = found(&node(100, |_| 5e-3), &[]).unwrap();
        assert_eq!((w.count, w.every, w.awake), (1, None, 10.0));
        assert!((w.charge - 50e-3).abs() < 1e-9, "{w:?}");
    }
}
