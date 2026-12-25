//! `verge energy show`: a recording in a few figures, and a limit a script can hold it to.

use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow, bail};
use escapement_verge_probe::stream::{AnalogInput, EndReason};
use escapement_verge_probe::tickwave::{Cycle, Energy, Error, Pin, Summary, UNPOWERED_VOLTS};
use escapement_verge_probe::{Cancel, dio};

use super::si;
use crate::output::outputln;
use crate::progress::Spinner;
use crate::question::{EXIT_OVER_LIMIT, Ended};

#[derive(clap::Args)]
pub struct ShowArgs {
    /// A tickwave recording, as `verge energy record` and verge-gui write.
    file: PathBuf,
    /// Say how long a battery of this capacity lasts at the average current, as 220mAh or 2.5Ah.
    #[arg(long, value_name = "CAPACITY", value_parser = parse_battery)]
    battery: Option<f64>,
    /// End with exit status 4 if the average current is over this, as 250uA or 1.5mA.
    #[arg(long, value_name = "CURRENT", value_parser = parse_current)]
    max_mean: Option<f64>,
}

/// Amps, from a number and its unit: 250uA, 250 µA, 1.5mA.
fn parse_current(text: &str) -> Result<f64, String> {
    quantity(text, "A").ok_or_else(|| "takes a current with its unit, as 250uA or 1.5mA".to_owned())
}

/// Amp hours, from a number and its unit: 220mAh, 2.5Ah.
fn parse_battery(text: &str) -> Result<f64, String> {
    quantity(text, "Ah")
        .ok_or_else(|| "takes a capacity with its unit, as 220mAh or 2.5Ah".to_owned())
}

fn quantity(text: &str, unit: &str) -> Option<f64> {
    let text = text.trim().strip_suffix(unit)?;
    let (number, scale) = match text.char_indices().last()? {
        (at, 'n') => (&text[..at], 1e-9),
        (at, 'u' | 'µ' | 'μ') => (&text[..at], 1e-6),
        (at, 'm') => (&text[..at], 1e-3),
        _ => (text, 1.0),
    };
    let value: f64 = number.trim().parse().ok()?;
    (value.is_finite() && value > 0.0).then_some(value * scale)
}

/// The part of a recording read under range, from 0 to 1, past which its average is no answer. A
/// recording that switches ranges has a few such samples after each wake-up.
const UNDER_RANGE_LIMIT: f64 = 0.1;

pub fn show(args: &ShowArgs, cancel: &Cancel) -> Result<()> {
    let summary = read(&args.file, cancel)?;
    if let Some(why) = ended_early(summary.end) {
        tracing::warn!("{why}");
    }
    let Some(energy) = &summary.energy else {
        if args.max_mean.is_some() || args.battery.is_some() {
            bail!("{} recorded no current", args.file.display());
        }
        outputln!("{}: {}.", args.file.display(), si(summary.seconds, "s"));
        for line in pins(&summary.pins) {
            outputln!("{line}");
        }
        return Ok(());
    };
    outputln!(
        "{}: {}, {} samples, {} ({}).",
        args.file.display(),
        si(summary.seconds, "s"),
        energy.samples,
        si(energy.joules, "J"),
        si(energy.coulombs, "C")
    );
    for line in figures(&summary, energy)
        .into_iter()
        .chain(summary.analog.as_ref().map(input))
        .chain(pins(&summary.pins))
    {
        outputln!("{line}");
    }
    if let Some(why) = untrusted(energy) {
        if args.battery.is_some() || args.max_mean.is_some() {
            bail!("{why}");
        }
        tracing::warn!("{why}");
    }
    if let Some(capacity) = args.battery {
        outputln!(
            "  battery    {} on {}, at this average",
            lasts(capacity, energy.amps),
            si(capacity, "Ah")
        );
    }
    if let Some(limit) = args.max_mean
        && energy.amps > limit
    {
        tracing::error!(
            "the average, {}, is over {}",
            si(energy.amps, "A"),
            si(limit, "A")
        );
        return Err(Ended::quietly(EXIT_OVER_LIMIT).into());
    }
    Ok(())
}

/// What to say of a stream that ended before anybody asked it to.
fn ended_early(end: Option<EndReason>) -> Option<&'static str> {
    match end {
        Some(EndReason::Asked | EndReason::Stopped) => None,
        Some(EndReason::Failed) => {
            Some("the capture failed: the recording holds only what came before")
        }
        Some(EndReason::Restarted) => {
            Some("another program started a capture, which ended this recording")
        }
        Some(EndReason::Other(_)) | None => {
            Some("the recording broke off, as when the probe is unplugged")
        }
    }
}

/// Why a recording's average says nothing about the target, if it doesn't.
fn untrusted(energy: &Energy) -> Option<String> {
    if energy.peak_volts < UNPOWERED_VOLTS {
        return Some(
            "it read 0 V throughout: nothing fed the target, so its current says nothing"
                .to_owned(),
        );
    }
    (energy.under_range > UNDER_RANGE_LIMIT).then(|| {
        format!(
            "{:.0} % of it was read on the high range, too near that range's floor to trust. Record it again with the range on auto",
            energy.under_range * 100.0
        )
    })
}

fn read(path: &Path, cancel: &Cancel) -> Result<Summary> {
    Summary::read(path, cancel.flag()).map_err(|error| match error {
        Error::CutOff(_) => anyhow!("{error}. Open it in verge-gui, which repairs it"),
        Error::BeingWritten(_) => anyhow!("{error}: show it once that recording has ended"),
        // It says no more than its message.
        Error::View(_) => anyhow!(
            "{} is no recording this can show. It takes a .tickwave file, which `verge energy record` writes by default: {error}",
            path.display()
        ),
        error => anyhow::Error::new(error).context(format!("reading {}", path.display())),
    })
}

/// What a recording just made drew, a line each. The recording is good either way.
pub fn after_recording(path: &Path) -> Vec<String> {
    let _reading = Spinner::new("reading the recording");
    match Summary::read(path, Cancel::new().flag()) {
        Ok(summary) => summary
            .energy
            .as_ref()
            .map(|energy| figures(&summary, energy))
            .unwrap_or_default(),
        Err(error) => {
            tracing::warn!("could not read the recording back: {error}");
            Vec::new()
        }
    }
}

/// What a target drew, a line each.
fn figures(summary: &Summary, energy: &Energy) -> Vec<String> {
    let mut lines = vec![
        format!(
            "  average    {}, {} at {}",
            si(energy.amps, "A"),
            si(energy.watts, "W"),
            si(energy.volts, "V")
        ),
        format!("  peak       {}", si(energy.peak_amps, "A")),
    ];
    // A sample or two at the ends always is.
    if energy.unmeasured > 1e-3 * summary.seconds {
        lines.push(format!("  unmeasured {}", si(energy.unmeasured, "s")));
    }
    if let Some(cycle) = &energy.cycle {
        lines.extend(wake_ups(cycle));
    }
    lines
}

fn wake_ups(cycle: &Cycle) -> Vec<String> {
    let every = cycle
        .every
        .map_or_else(String::new, |every| format!(", every {}", si(every, "s")));
    let mut lines = vec![
        format!("  asleep     {}", si(cycle.asleep_amps, "A")),
        format!(
            "  awake      {} for {}, {} each time",
            si(cycle.awake_amps(), "A"),
            si(cycle.awake, "s"),
            si(cycle.coulombs, "C")
        ),
        format!("  wake-ups   {}{every}", cycle.wake_ups),
    ];
    // One like the others needs no line.
    if cycle.longest > 1.5 * cycle.awake {
        lines.push(format!(
            "  longest    {} at {:.2} s, {}",
            si(cycle.longest, "s"),
            cycle.longest_at,
            si(cycle.longest_coulombs, "C")
        ));
    }
    lines
}

fn input(input: &AnalogInput) -> String {
    format!("  AIN        {}", volts(input))
}

/// What the analog input read, as "0.00 to 1.24 V, 0.41 V on average".
pub fn volts(input: &AnalogInput) -> String {
    format!(
        "{:.2} to {:.2} V, {:.2} V on average",
        input.lowest, input.highest, input.mean
    )
}

/// A line for each pin that changed or may have, and one for all that stayed high or low.
fn pins(pins: &[Pin]) -> Vec<String> {
    let still = |pin: &&Pin| pin.edges == 0 && pin.unknown == 0.0;
    let mut lines: Vec<String> = pins.iter().filter(|pin| !still(pin)).map(pin).collect();
    for (high, word) in [(true, "high"), (false, "low")] {
        let still = pins
            .iter()
            .filter(still)
            .filter(|pin| (pin.high > 0.5) == high)
            .fold(0, |mask, pin| mask | 1 << pin.pin);
        if still != 0 {
            lines.push(format!("  {} stayed {word}", dio::names(still)));
        }
    }
    lines
}

fn pin(pin: &Pin) -> String {
    let mut line = format!(
        "  DIO{}       {}",
        pin.pin,
        crate::count(usize::try_from(pin.edges).unwrap_or(usize::MAX), "edge")
    );
    if let Some(period) = &pin.period {
        line += &format!(
            ", rising every {} ({})",
            si(period.mean, "s"),
            hertz(1.0 / period.mean)
        );
        let (shortest, longest) = (si(period.shortest, "s"), si(period.longest, "s"));
        if shortest != longest {
            line += &format!(", {shortest} at the shortest and {longest} at the longest");
        } else if pin.edges > 4 {
            line += ", always the same";
        }
    }
    line += &format!(", high {:.1} % of the time", pin.high * 100.0);
    if pin.unknown > 0.0 {
        line += &format!(", unknown for {}", si(pin.unknown, "s"));
    }
    line
}

/// A rate in Hz, kHz or MHz.
fn hertz(rate: f64) -> String {
    match rate {
        _ if rate >= 1e6 => si(rate / 1e6, "MHz"),
        _ if rate >= 1e3 => si(rate / 1e3, "kHz"),
        _ if rate >= 1.0 => si(rate, "Hz"),
        _ => format!("{rate:.3} Hz"),
    }
}

/// How long `amp_hours` last at `amps`, in the unit that suits it.
fn lasts(amp_hours: f64, amps: f64) -> String {
    if amps <= 0.0 {
        return "no end".to_owned();
    }
    let hours = amp_hours / amps;
    if hours < 48.0 {
        format!("{hours:.1} hours")
    } else if hours < 24.0 * 730.0 {
        format!("{:.1} days", hours / 24.0)
    } else {
        format!("{:.1} years", hours / (24.0 * 365.25))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_needs_its_unit() {
        for (text, amps) in [
            ("250uA", 250e-6),
            ("250 µA", 250e-6),
            ("1.5mA", 1.5e-3),
            ("2A", 2.0),
            ("80nA", 80e-9),
        ] {
            let parsed = parse_current(text).unwrap();
            assert!((parsed - amps).abs() < 1e-12, "{text}: {parsed}");
        }
        for text in ["250", "250u", "mA", "-1mA", "0A", "250mAh", ""] {
            assert!(parse_current(text).is_err(), "{text}");
        }
        assert!((parse_battery("220mAh").unwrap() - 0.22).abs() < 1e-12);
        assert!(parse_battery("220mA").is_err());
    }
}
