//! Bench view: a Pro's supply, energy and DIO pins, or a standalone MCU-Link's DIO pins.
//! Acquisition, and the recording's queries and drawing through tickwave, continue independently
//! of frames.

use crate::app::{
    Fill, answers, board_label, choice, choice_button, edged, firmware_label, label, outline,
    sentence, sentence_case,
};
use crate::bench_worker::{Command, DioChange, Refusal, Status, group_name};
use crate::style::{self, Role, space, text};
use crate::worker::{Backend, Request};
use egui::{CornerRadius, Frame, Margin, ScrollArea, Stroke, Ui, vec2};
use escapement_tickwave_desktop::rfd::AsyncFileDialog;
use escapement_tickwave_desktop::{Pending, motion};
use escapement_tickwave_egui::view::spans::ChannelPlace;
use escapement_tickwave_egui::view::{
    Answer, Cache, ChannelStatistics, MarkerCursor, Recording, Statistics,
};
use escapement_tickwave_egui::{
    Cursors, Extras, Flag, Graph, Notes, Palette, Shown, Strip, ViewState, Viewer, Window, Y,
};
use escapement_verge_probe::detect::{Jumpered, State};
use escapement_verge_probe::tickwave::wakeups::WakeUps;
use escapement_verge_probe::tickwave::{self as recordings, Cycle, Snapshots, UNPOWERED_VOLTS};
use escapement_verge_probe::{
    BoardKind, CalibrationRange, EnergyCalibration, EnergyRanges, EnergyTotal, Unit, pro,
};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use std::time::{Duration, Instant, SystemTime};

mod page;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quantity {
    Current,
    Voltage,
    Power,
}
impl Quantity {
    fn word(self) -> &'static str {
        match self {
            Self::Current => "Current",
            Self::Voltage => "Voltage",
            Self::Power => "Power",
        }
    }
}
/// What to do with the file a dialog gives.
enum FileAction {
    Open,
    /// Copy the recording at this path to it.
    Save(PathBuf),
    /// Export the recording at `from` to it, over `interval` or whole, as CSV or else as sigrok.
    Export {
        from: PathBuf,
        csv: bool,
        interval: Option<Range<i64>>,
    },
}
impl FileAction {
    /// The ending a file it writes has.
    fn ending(&self) -> Option<&'static str> {
        match self {
            Self::Open => None,
            Self::Save(_) => Some("tickwave"),
            Self::Export { csv: true, .. } => Some("csv"),
            Self::Export { csv: false, .. } => Some("sr"),
        }
    }
    /// The name its dialog starts with: the recording's, and which part of it.
    fn suggested(&self, seconds: impl Fn(i64) -> f64) -> Option<String> {
        let (from, part) = match self {
            Self::Open => return None,
            Self::Save(from) => (from, None),
            Self::Export { from, interval, .. } => (from, interval.as_ref()),
        };
        let mut name = from.file_stem()?.to_string_lossy().into_owned();
        if let Some(part) = part {
            name += &format!("-{:.3}s-{:.3}s", seconds(part.start), seconds(part.end));
        }
        Some(format!("{name}.{}", self.ending()?))
    }
}

/// Where to write what the user named `chosen` in a dialog: with `ending`, added unless it is there.
/// Not every system's dialog adds it, and Open lists no recording without it. The dialog asked
/// before it gave a file that exists, but not about one it didn't know of.
pub(crate) fn destination(chosen: PathBuf, ending: &str) -> Result<PathBuf, String> {
    let file = ended(chosen.clone(), ending);
    if file != chosen && file.exists() {
        return Err(format!(
            "{} exists already. Save under another name, or pick that file to replace it.",
            file.display()
        ));
    }
    Ok(file)
}

fn ended(file: PathBuf, ending: &str) -> PathBuf {
    if file
        .extension()
        .is_some_and(|has| has.eq_ignore_ascii_case(ending))
    {
        return file;
    }
    let mut name = file.into_os_string();
    name.push(".");
    name.push(ending);
    name.into()
}

/// What the panel does with files, one thing at a time.
enum Io {
    /// A file dialog is open.
    Dialog(FileAction, Pending<Option<PathBuf>>),
    /// The file thread is at work.
    Thread(Receiver<Result<FileResult, String>>),
}
enum FileResult {
    Done(String),
    Recovery(Vec<PathBuf>),
    Discarded(PathBuf),
    /// The recording was compacted in place; its view reads the copy.
    Compacted,
    /// A recording a crash cut off, finished by compacting it, to open.
    Repaired(PathBuf),
}

/// What the panel reads from a recording once: its channels, and how fast its ticks run.
struct Channels {
    /// The trace for each quantity, where the recording has it.
    i: Option<usize>,
    v: Option<usize>,
    p: Option<usize>,
    low: Option<usize>,
    under: Option<usize>,
    lanes: Vec<usize>,
    /// Each lane's pin, in the same order.
    pins: Vec<String>,
    /// Ticks a second.
    rate: f64,
    timebase: escapement_tickwave_egui::view::format::model::Ratio,
    /// The capture held the high range.
    high_range_only: bool,
    /// The range jumper's setting, in mA, where the probe could read it.
    setting: Option<u16>,
}
impl Channels {
    fn read(r: &Recording) -> Self {
        let timebase = r.timebase();
        let header = r
            .sources()
            .first()
            .and_then(|source| recordings::header_from(&source.extra));
        Self {
            i: r.channel("I"),
            v: r.channel("V"),
            p: r.channel("P"),
            low: r.channel("low_range"),
            under: r.channel("under_range"),
            lanes: (0..4)
                .filter_map(|k| r.channel(&format!("DIO{k}")))
                .collect(),
            pins: (0..4)
                .map(|k| format!("DIO{k}"))
                .filter(|name| r.channel(name).is_some())
                .collect(),
            rate: timebase.num() as f64 / timebase.den() as f64,
            timebase,
            high_range_only: header.as_ref().is_some_and(|h| h.high_range_only),
            setting: header.and_then(|h| h.setting_ma),
        }
    }
    fn trace(&self, quantity: Quantity) -> Option<usize> {
        match quantity {
            Quantity::Current => self.i,
            Quantity::Voltage => self.v,
            Quantity::Power => self.p,
        }
    }
    fn seconds(&self, ticks: i64) -> f64 {
        ticks as f64 / self.rate
    }
    fn ticks(&self, seconds: f64) -> i64 {
        (seconds * self.rate).round() as i64
    }
}

/// The current range that read an interval.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ReadOn {
    Low,
    High,
    Both,
}
impl ReadOn {
    fn word(self) -> &'static str {
        match self {
            Self::Low => "Low range",
            Self::High => "High range",
            Self::Both => "Both ranges",
        }
    }
    /// From `low`, the recording's channel that is high while the low range reads. Its level can
    /// change inside a gap without an edge, so both ends are looked at.
    fn over(r: &Recording, low: usize, interval: &Range<i64>) -> Option<Self> {
        let extent = r.extent()?;
        let (start, end) = (
            interval.start.max(extent.start),
            interval.end.min(extent.end),
        );
        if start >= end {
            return None;
        }
        let cancel = AtomicBool::new(false);
        let level = |at: i64| {
            let (before, edges) = r.edges(low, at, at + 1, &cancel).ok()?;
            Some(before ^ (edges.len() % 2 == 1))
        };
        let (first, last) = (level(start)?, level(end - 1)?);
        let switches = r.edge_count(low, start + 1, end, &cancel).ok()?;
        Some(match (first, last) {
            _ if switches > 0 => Self::Both,
            (true, true) => Self::Low,
            (false, false) => Self::High,
            _ => Self::Both,
        })
    }
}

/// The readings the line over the graph has, the interval's length first.
const MAIN: [&str; 4] = ["duration", "mean", "peak", "energy"];
const HOW: &str = "The current range these samples were read on, and what J16 to J18 were set to.";

/// One interval's main figures, as the line over the graph shows them.
struct Figures {
    whose: &'static str,
    values: [String; MAIN.len()],
    mean: Option<f64>,
    /// The range that read it and the jumpers' setting.
    how: String,
    /// Which part of which recording it is.
    about: String,
}
impl Figures {
    fn line(&self, ui: &mut Ui, whose: &str, note: &str, hover: &str) {
        let face = style::face(ui.ctx());
        ui.horizontal_wrapped(|ui| {
            // The four figures keep to one line in the smallest window.
            let narrow = ui.available_width() < 540.0;
            ui.spacing_mut().item_spacing.x = if narrow { space::S } else { space::M };
            for (name, value) in MAIN.into_iter().zip(&self.values) {
                let words = if name == MAIN[0] {
                    whose.to_owned()
                } else {
                    sentence_case(name)
                };
                // One piece, so the line breaks between figures and never inside one.
                let mut piece = egui::text::LayoutJob::default();
                for part in [
                    text(Role::Label, words + "  ").color(face.ink_2),
                    text(Role::Figures, value).color(face.ink),
                ] {
                    part.append_to(
                        &mut piece,
                        ui.style(),
                        egui::FontSelection::Default,
                        egui::Align::Center,
                    );
                }
                ui.add(egui::Label::new(piece).extend())
                    .on_hover_text(&self.about);
            }
            if !note.is_empty() {
                let note = text(Role::Label, note).color(face.ink_2);
                ui.add(egui::Label::new(note).extend()).on_hover_text(hover);
            }
        });
    }
}

/// The open recording's own figures, whatever part of it the graph shows. While it is written they
/// grow with it.
#[derive(Clone, Default)]
struct Whole {
    /// The ticks they cover.
    ticks: Range<i64>,
    /// The seconds the samples cover, and their integrals over them.
    measured: f64,
    volt_seconds: f64,
    coulombs: f64,
    joules: f64,
    least: Option<f64>,
    peak: Option<f64>,
    read_on: Option<ReadOn>,
    peak_volts: Option<f64>,
    /// The current on average over whole wake-up periods, once they are found.
    steady: Option<f64>,
    /// Looked for once the recording has ended. The inner one is empty for a board that never
    /// slept, or never woke.
    wake_ups: Option<Option<Arc<WakeUps>>>,
}
impl Whole {
    /// Adds what `r` holds past these figures, at most `most` ticks of it. What an interval's
    /// samples weigh is their time inside it, so parts add up to the whole.
    fn add(&mut self, r: &Recording, c: Traces, most: i64, stop: &AtomicBool) -> Option<()> {
        let extent = r.extent()?;
        if self.ticks.is_empty() {
            self.ticks = extent.start..extent.start;
        }
        let from = self.ticks.end;
        let to = extent.end.min(from.saturating_add(most));
        if to <= from {
            return None;
        }
        let part = r.statistics(from..to, stop).ok()?;
        let of = |c: Option<usize>| part.channels.get(c?)?.as_ref();
        let timebase = r.timebase();
        let i = of(Some(c.i))?;
        self.measured += i.measured.as_f64() * timebase.den() as f64 / timebase.num() as f64;
        self.coulombs += i.integral(timebase);
        self.volt_seconds += of(c.v).map_or(0.0, |v| v.integral(timebase));
        self.joules += of(c.p).map_or(0.0, |p| p.integral(timebase));
        self.peak = self.peak.into_iter().chain(i.max).reduce(f64::max);
        self.least = self.least.into_iter().chain(i.min).reduce(f64::min);
        let volts = of(c.v).and_then(|v| v.max);
        self.peak_volts = self.peak_volts.into_iter().chain(volts).reduce(f64::max);
        self.ticks.end = to;
        Some(())
    }
    fn mean(&self) -> Option<f64> {
        let plain = || (self.measured > 0.0).then_some(self.coulombs / self.measured);
        self.steady.or_else(plain)
    }
    /// Nothing fed the target so far: its current says nothing.
    fn unpowered(&self) -> bool {
        self.peak_volts.is_some_and(|volts| volts < UNPOWERED_VOLTS)
    }
}

/// The channels the whole recording's figures come from.
#[derive(Clone, Copy)]
struct Traces {
    i: usize,
    v: Option<usize>,
    p: Option<usize>,
    low: Option<usize>,
}

/// The thread that reads a recording's own figures. Dropping it stops the thread at its next look.
struct WholeRead {
    cancel: Arc<AtomicBool>,
    results: Receiver<Whole>,
    /// Of a recording still being written: there will be more.
    live: bool,
    started: Instant,
    done: bool,
}
impl Drop for WholeRead {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
/// How often a recording being written has its figures brought up to date.
const WHOLE_EVERY: Duration = Duration::from_millis(500);
/// How much of it is read at a time, in seconds.
const LIVE_PART: f64 = 5.0;

/// What the panel says of how a board sleeps and wakes, over a whole recording or part of it.
#[derive(Clone, Copy)]
struct Rhythm {
    /// The current a battery's life follows from.
    mean: Option<f64>,
    /// None until the wake-ups are found.
    cycle: Option<Option<Cycle>>,
}

/// A recording's figures, kept to compare others with.
struct Kept {
    figures: Figures,
    rhythm: Rhythm,
}

/// The recording under way, while it is the one open.
struct Live {
    slot: Snapshots,
    /// Where the last snapshot's data ends, and when it was published.
    end: Option<(i64, Instant)>,
}

/// A recording to compact, and the view that reads it meanwhile.
struct Compaction {
    path: PathBuf,
    viewer: Option<Arc<Viewer>>,
}

/// How far a followed window may run ahead of the data, so a stalled stream doesn't scroll on into
/// blank time.
const AHEAD: Duration = Duration::from_millis(50);
/// Markers listed a page at a time.
const MARKER_PAGE: usize = 50;
/// The strip's height under the graph.
const STRIP: f32 = 64.0;
/// The panel's column of names, at most what lets two columns of "25.1 years" fit beside it.
const NAMES: f32 = 72.0;
/// What the trace keeps over the least height the graph can draw it at: the strip under the graph
/// goes first.
const TRACE_ROOM: f32 = 60.0;

/// A question the panel asks itself, before it acts. The worker asks the others: driving pins, and
/// turning the supply off under a capture.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Question {
    Restart,
    /// Deleting the recording at this path.
    Discard(PathBuf),
}

pub struct Bench {
    pub status: Option<Status>,
    connection: Option<String>,
    rate: u32,
    /// The current ranges for a capture the panel starts.
    ranges: EnergyRanges,
    path: Option<PathBuf>,
    /// A recording to open on the next frame, which has the context a view needs.
    to_open: Option<PathBuf>,
    directory: PathBuf,
    recovered: Vec<PathBuf>,
    /// The open recording's view. The file thread holds it too, to let go of the file for a
    /// compaction's rename.
    viewer: Option<Arc<Viewer>>,
    channels: Option<Channels>,
    live: Option<Live>,
    state: ViewState,
    /// The selection's ends.
    cursors: Cursors,
    /// Any drag on the graph selects, where it otherwise pans.
    select_mode: bool,
    quantity: Quantity,
    marker_after: Option<MarkerCursor>,
    marker_selected: Option<MarkerCursor>,
    /// The window and value range the graph drew last frame.
    shown: Option<Shown>,
    io: Option<Io>,
    failed: bool,
    notice: Option<String>,
    asking: Option<Question>,
    off_confirm: bool,
    /// The USB worker has stopped, so nothing connects.
    stopped: bool,
    /// The user asked for the Units view, to update the unit.
    to_units: bool,
    /// A restart the user confirmed, for the window to send; then the unit restarting.
    restart: Option<Unit>,
    restarting: Option<String>,
    /// The height under the graph, measured on the frame before.
    footer: f32,
    /// Compactions waiting for the file thread, and the one it runs.
    compactions: Vec<Compaction>,
    compacting: Option<PathBuf>,
    /// The worker's latest recording, as its statuses name it, whichever file is shown; whether
    /// it is still being written; and its snapshots.
    recorded: Option<PathBuf>,
    writing: bool,
    recorded_slot: Option<Snapshots>,
    /// The followed window's width, in seconds, which carries over to the next file opened.
    span_seconds: f64,
    /// Edges counted in a recording of DIO edges alone, by interval.
    edges: Vec<(Range<i64>, Vec<u64>)>,
    /// The range that read an interval of the open recording, for the last one asked.
    read_on: Option<(Range<i64>, Option<ReadOn>)>,
    whole: Option<Whole>,
    whole_read: Option<WholeRead>,
    /// The losses of DIO changes in the open recording, and what the line under the graph says
    /// of them.
    dio_lost: Option<(u64, String)>,
    /// Figures kept to compare with, whichever recording is open since.
    compared: Option<Kept>,
    /// The battery whose life the panel works out, in mAh.
    battery: f64,
    page: page::Page,
}

impl Bench {
    pub fn new(directory: &Path) -> Self {
        let directory = directory.join("captures");
        let recovery = directory.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(
                recordings::recordings(&recovery)
                    .map(FileResult::Recovery)
                    .map_err(|e| e.to_string()),
            );
        });
        Self {
            status: None,
            connection: None,
            rate: 25_000,
            ranges: EnergyRanges::Auto,
            path: None,
            to_open: None,
            directory,
            recovered: Vec::new(),
            viewer: None,
            channels: None,
            live: None,
            state: following(0),
            cursors: Cursors::default(),
            select_mode: false,
            quantity: Quantity::Current,
            marker_after: None,
            marker_selected: None,
            shown: None,
            io: Some(Io::Thread(rx)),
            failed: false,
            notice: None,
            asking: None,
            off_confirm: false,
            stopped: false,
            to_units: false,
            restart: None,
            restarting: None,
            footer: 120.0,
            compactions: Vec::new(),
            compacting: None,
            recorded: None,
            writing: false,
            recorded_slot: None,
            span_seconds: 10.0,
            edges: Vec::new(),
            read_on: None,
            whole: None,
            whole_read: None,
            dio_lost: None,
            compared: None,
            battery: 220.0,
            page: page::Page::default(),
        }
    }
    pub fn recording(&self) -> bool {
        self.status.as_ref().is_some_and(|s| s.recording)
    }
    /// The recording's stream has ended and its file is still being written.
    pub fn finishing(&self) -> bool {
        self.status.as_ref().is_some_and(|s| s.finishing)
    }
    pub fn busy(&self) -> bool {
        self.recording() || self.io.is_some() || !self.compactions.is_empty()
    }
    pub fn take_failure(&mut self) -> bool {
        std::mem::take(&mut self.failed)
    }
    /// Whether a file dialog is open, which a pending close waits for.
    pub fn dialog_open(&self) -> bool {
        matches!(self.io, Some(Io::Dialog(..)))
    }
    /// Whether a finished recording waits to be compacted, which a pending close waits for.
    pub fn compacting(&self) -> bool {
        !self.compactions.is_empty() || self.compacting.is_some()
    }
    /// Whether the user asked to update the unit, which the Units view does.
    pub fn take_units_request(&mut self) -> bool {
        std::mem::take(&mut self.to_units)
    }
    /// A restart the user confirmed, for the window to send to the worker.
    pub fn take_restart(&mut self) -> Option<Unit> {
        let unit = self.restart.take()?;
        self.restarting = unit.serial().map(str::to_owned).or(Some(String::new()));
        Some(unit)
    }
    /// The restart's result. The worker looks at the bus again after it.
    pub fn restarted(&mut self, result: Result<(), String>) {
        self.notice = result
            .err()
            .map(|error| format!("{} Press Rescan to look again.", sentence(&error)));
    }
    /// The units the window lists changed: a restart's unit is back, or gone for good, and the
    /// panel connects to what is selected.
    pub fn units_changed(&mut self) {
        self.restarting = None;
    }
    /// The USB worker stopped: nothing connects again, and the strip says why.
    pub fn worker_failed(&mut self) {
        self.stopped = true;
        self.connection = None;
        self.status = None;
        self.asking = None;
        self.off_confirm = false;
        self.restarting = None;
        // The worker closed the recording as it failed: finish it as a stop would.
        if self.writing
            && let Some(path) = self.recorded.clone()
        {
            self.ended(path);
        }
    }
    /// Holds the panel's files for good, with a file dialog open or the file thread at work, and
    /// a recording waiting to be compacted.
    #[cfg(test)]
    pub(crate) fn hold(&mut self, dialog: bool, compaction: Option<PathBuf>) {
        self.io = Some(if dialog {
            let never = || -> Option<PathBuf> {
                loop {
                    std::thread::park();
                }
            };
            let answer = Pending::spawn(&egui::Context::default(), "held dialog", never).unwrap();
            Io::Dialog(FileAction::Open, answer)
        } else {
            let (send, receive) = mpsc::channel();
            std::mem::forget(send);
            Io::Thread(receive)
        });
        if let Some(path) = compaction {
            self.compact(path, None);
        }
    }
    #[cfg(test)]
    pub(crate) fn answer(&self) -> Option<Arc<Answer>> {
        self.viewer.as_ref()?.answer()
    }
    #[cfg(test)]
    pub(crate) fn ticks_per_second(&self) -> Option<f64> {
        Some(self.channels.as_ref()?.rate)
    }
    pub(crate) fn select(&mut self, selection: Range<i64>) {
        place(&mut self.cursors, selection);
    }
    fn selection(&self) -> Option<Range<i64>> {
        self.cursors.stretch()
    }
    /// The selection's readings, once the answer is for the selection on screen.
    #[cfg(test)]
    pub(crate) fn selection_statistics(&self) -> Option<Statistics> {
        let selection = self.selection()?;
        self.answer()?
            .statistics
            .get(1)
            .filter(|s| s.interval == selection)
            .cloned()
    }
    pub fn receive(&mut self, status: Status) {
        if self.connection.as_deref() != Some(status.instance.as_str()) {
            return;
        }
        self.off_confirm = status.confirm_off;
        if let Some(path) = status.path.clone()
            && self.recorded.as_ref() != Some(&path)
        {
            // A recording began: the panel follows it. One that began and ended between two
            // statuses is finished at once.
            if path.parent() == Some(self.directory.as_path()) && !self.recovered.contains(&path) {
                self.recovered.push(path.clone());
                self.recovered.sort();
            }
            self.recorded = Some(path.clone());
            self.recorded_slot = status.snapshots.clone();
            self.writing = status.recording;
            if status.recording {
                self.follow_recording();
            } else {
                self.close();
                self.path = Some(path.clone());
                self.ended(path);
            }
        } else if self.writing
            && !status.recording
            && let Some(path) = self.recorded.clone()
        {
            self.ended(path);
        }
        if let Some(error) = &status.error {
            if self.status.as_ref().and_then(|old| old.error.as_ref()) != Some(error) {
                self.failed = true;
                tracing::error!("bench: {error}");
            }
            self.notice = Some(sentence(error));
        }
        self.status = Some(status);
    }
    /// Shows the recording under way, as it is written.
    fn follow_recording(&mut self) {
        let Some(path) = self.recorded.clone() else {
            return;
        };
        self.close();
        self.path = Some(path);
        self.live = self
            .recorded_slot
            .clone()
            .map(|slot| Live { slot, end: None });
    }
    /// The recording at `path` was finished by its writer. Shown, its view reads the finished
    /// file at once, then a compacted copy; shown without a view, the copy opens once made; not
    /// shown, it is compacted without a word. A recording whose header never came left no file.
    fn ended(&mut self, path: PathBuf) {
        self.writing = false;
        self.recorded_slot = None;
        let shown = self.path.as_ref() == Some(&path);
        if shown {
            self.live = None;
        }
        if !path.exists() {
            self.recovered.retain(|p| p != &path);
            if shown {
                self.close();
            }
            return;
        }
        let viewer = self.viewer.clone().filter(|_| shown);
        if let Some(viewer) = &viewer
            && let Err(error) = viewer.reopen()
        {
            // The compaction's own reopen tries again once its copy is in place.
            self.notice = Some(format!("Reading the finished recording: {error}"));
        }
        // The window that followed one shorter than itself would stay part empty. The view may
        // still read the snapshot before the end, so the file says how long it is.
        if viewer.is_some()
            && let Window::Follow { span } = self.state.window
            && let Some(extent) = extent_of(&path)
            && extent.end - extent.start < span
        {
            if let Some(channels) = &self.channels {
                self.span_seconds = channels.seconds(span);
            }
            self.state.window = Window::At(extent);
        }
        self.compact(path, viewer);
    }
    /// Lets go of the view of the open recording.
    fn close(&mut self) {
        self.viewer = None;
        self.live = None;
        self.path = None;
        self.shown = None;
        self.marker_after = None;
        self.marker_selected = None;
        if let (Window::Follow { span }, Some(channels)) = (&self.state.window, &self.channels) {
            self.span_seconds = channels.seconds(*span);
        }
        self.channels = None;
        self.edges.clear();
        self.read_on = None;
        self.whole = None;
        self.whole_read = None;
        self.dio_lost = None;
        self.state = following(0);
        self.cursors.clear();
        self.select_mode = false;
    }
    fn open(&mut self, path: PathBuf) {
        // The recording under way opens as it is written: repairing it would cut it short.
        if self.writing && self.recorded.as_ref() == Some(&path) {
            if self.live.is_none() {
                self.follow_recording();
            }
            return;
        }
        self.close();
        self.path = Some(path.clone());
        self.to_open = Some(path);
    }
    /// Opens `to_open`: a finished recording at once; one a crash cut off once compacting has
    /// finished it. One another program is recording stays as it is.
    fn open_now(&mut self, ctx: &egui::Context) {
        let Some(path) = self.to_open.clone() else {
            return;
        };
        // A second reader would hold the file at the compaction's rename, which Windows refuses:
        // it opens once the copy is in place.
        if self.compacting.as_ref() == Some(&path)
            || self.compactions.iter().any(|c| c.path == path)
        {
            return;
        }
        self.to_open = None;
        match recordings::finished(&path) {
            Ok(true) => match Viewer::open(ctx, &path) {
                Ok(viewer) => self.show_viewer(Arc::new(viewer)),
                Err(error) => self.notice = Some(format!("Opening {}: {error}", path.display())),
            },
            Ok(false) => match recordings::being_written(&path) {
                Ok(false) => {
                    self.notice = Some("Repairing the recording a crash cut off…".into());
                    self.compact(path, None);
                }
                Ok(true) => {
                    self.close();
                    self.notice = Some(
                        "Another program is still recording to this file. Open it once that \
                         recording has ended."
                            .into(),
                    );
                }
                Err(error) => {
                    self.notice = Some(format!("Opening {}: {error}", path.display()));
                }
            },
            Err(error) => self.notice = Some(format!("Opening {}: {error}", path.display())),
        }
    }
    fn show_viewer(&mut self, viewer: Arc<Viewer>) {
        let channels = viewer.recording(Channels::read);
        if let Window::Follow { span } = &mut self.state.window
            && *span <= 0
        {
            *span = channels.ticks(self.span_seconds);
            // A finished recording opens whole.
            if self.live.is_none()
                && let Some(extent) = viewer.recording(Recording::extent)
            {
                self.state.window = Window::At(extent);
            }
        }
        self.channels = Some(channels);
        self.viewer = Some(viewer);
    }
    /// Compacts the recording at `path` on the file thread once it is free, `viewer` reading the
    /// original until the copy takes its place, then the copy. Without a view, the copy opens if
    /// it is still the file asked for.
    fn compact(&mut self, path: PathBuf, viewer: Option<Arc<Viewer>>) {
        self.compactions.push(Compaction { path, viewer });
    }
    fn start_compaction(&mut self) {
        if self.io.is_some() || self.compactions.is_empty() {
            return;
        }
        let Compaction { path, viewer } = self.compactions.remove(0);
        self.compacting = Some(path.clone());
        self.work(move || {
            compact_beside(&path, viewer.as_deref())?;
            Ok(match viewer {
                Some(_) => FileResult::Compacted,
                None => FileResult::Repaired(path),
            })
        });
    }
    /// Runs `job` on the file thread.
    fn work(&mut self, job: impl FnOnce() -> anyhow::Result<FileResult> + Send + 'static) {
        let (send, receive) = mpsc::channel();
        self.io = Some(Io::Thread(receive));
        std::thread::spawn(move || {
            let _ = send.send(job().map_err(|error| format!("{error:#}")));
        });
    }
    pub fn disconnect(&mut self, backend: &mut dyn Backend) {
        self.unit_questions();
        self.off_confirm = false;
        if self.connection.take().is_some() {
            backend.send(Request::Bench(Command::Disconnect));
        }
        self.status = None;
    }
    /// Withdraws a question about the unit, which no longer stands once it is another or none. A
    /// question about the open recording stands.
    fn unit_questions(&mut self) {
        if self.asking == Some(Question::Restart) {
            self.asking = None;
        }
    }

    fn connect(&mut self, unit: &Unit, backend: &mut dyn Backend) {
        if self.connection.as_deref() == Some(&unit.device.instance) || self.stopped {
            return;
        }
        self.unit_questions();
        self.off_confirm = false;
        self.status = None;
        self.connection = Some(unit.device.instance.clone());
        backend.send(Request::Bench(Command::Connect(Box::new(unit.clone()))));
    }
    fn start(&mut self, backend: &mut dyn Backend) {
        // UTC to the millisecond, without the colons Windows refuses in a file name.
        let now = humantime::format_rfc3339_millis(SystemTime::now())
            .to_string()
            .replace(':', "-");
        let path = self.directory.join(format!("capture-{now}.tickwave"));
        let dio_only = self.status.as_ref().is_some_and(|s| !s.energy);
        backend.send(Request::Bench(if dio_only {
            Command::StartDio { path }
        } else {
            Command::Start {
                rate: self.rate,
                ranges: self.ranges,
                path,
            }
        }));
        self.asking = None;
    }
    pub fn tick(&mut self) {
        match self.io.take() {
            None => {}
            Some(Io::Dialog(action, answer)) => match answer.poll() {
                None => self.io = Some(Io::Dialog(action, answer)),
                Some(Ok(Some(chosen))) => self.chosen(action, chosen),
                Some(Ok(None)) => {}
                Some(Err(stopped)) => self.file_failed(format!("Asking for a file: {stopped}.")),
            },
            Some(Io::Thread(results)) => match results.try_recv() {
                Err(TryRecvError::Empty) => self.io = Some(Io::Thread(results)),
                Ok(result) => self.finished(result),
                Err(TryRecvError::Disconnected) => {
                    self.finished(Err("File worker stopped before finishing.".into()));
                }
            },
        }
    }
    /// Does `action` with the file the user chose for it.
    fn chosen(&mut self, action: FileAction, file: PathBuf) {
        let saved = |file: &Path| FileResult::Done(format!("Saved {}", file.display()));
        let file = match action
            .ending()
            .map(|ending| destination(file.clone(), ending))
        {
            None => file,
            Some(Ok(file)) => file,
            Some(Err(taken)) => {
                self.file_failed(taken);
                return;
            }
        };
        match action {
            FileAction::Open => self.open(file),
            FileAction::Save(from) => self.work(move || {
                // Opening the copy to write it would empty the recording.
                if file.exists() && same_file::is_same_file(&from, &file)? {
                    anyhow::bail!(
                        "{} is the open recording. Save it under another name.",
                        file.display()
                    );
                }
                std::fs::copy(&from, &file)?;
                Ok(saved(&file))
            }),
            FileAction::Export {
                from,
                csv,
                interval,
            } => self.work(move || {
                if file.exists() {
                    let new = ended(file.clone(), "new");
                    export(&from, &new, csv, interval)?;
                    std::fs::rename(&new, &file)?;
                } else {
                    export(&from, &file, csv, interval)?;
                }
                Ok(saved(&file))
            }),
        }
    }
    /// Takes in what the file thread did.
    fn finished(&mut self, result: Result<FileResult, String>) {
        self.compacting = None;
        match result {
            Ok(FileResult::Repaired(path)) => {
                if self.path.as_ref() == Some(&path) {
                    self.notice = None;
                    self.open(path);
                }
            }
            Ok(FileResult::Done(message)) => {
                self.notice = Some(message);
            }
            // A reading the rename cut short starts again on the copy.
            Ok(FileResult::Compacted) => {
                if self.whole.as_ref().is_none_or(|w| w.wake_ups.is_none()) {
                    self.whole_read = None;
                }
            }
            Ok(FileResult::Recovery(paths)) => self.recovered = paths,
            Ok(FileResult::Discarded(path)) => {
                self.recovered.retain(|p| p != &path);
                if self.path.as_ref() == Some(&path) {
                    self.close();
                }
                self.notice = Some("Recording discarded.".into());
            }
            Err(error) => self.file_failed(error),
        }
    }
    fn file_failed(&mut self, error: String) {
        tracing::error!("file operation: {error}");
        self.notice = Some(error);
        self.failed = true;
    }
    /// Takes in what came since the last frame: file results, a recording to open, and the
    /// recording under way's latest snapshot.
    fn poll(&mut self, ui: &Ui) {
        self.tick();
        self.start_compaction();
        self.open_now(ui.ctx());
        if let Some(live) = &mut self.live {
            let published = live.slot.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(published) = published {
                // The recorder publishes again when its clock flushes a stalled stream: the same
                // end keeps its first publish time, or the followed window would step back.
                live.end = match (live.end, published.end) {
                    (Some((end, at)), Some(next)) if next == end => Some((end, at)),
                    (_, next) => next.map(|end| (end, published.at)),
                };
                match &self.viewer {
                    Some(viewer) => viewer.update(published.snapshot),
                    None => match self
                        .path
                        .as_deref()
                        .map(|path| Viewer::live(ui.ctx(), path, published.snapshot))
                    {
                        Some(Ok(viewer)) => self.show_viewer(Arc::new(viewer)),
                        Some(Err(error)) => {
                            self.notice = Some(format!("Showing the recording: {error}"));
                            self.live = None;
                        }
                        None => {}
                    },
                }
            }
        }
        if let Some(failure) = self.viewer.as_ref().and_then(|v| v.failure()) {
            self.notice = Some(failure);
        }
    }
    /// The host's now for the graph, while a recording is written: the last snapshot's end and the
    /// time since, at most `AHEAD` past it.
    fn now(&self) -> Option<i64> {
        let (end, at) = self.live.as_ref()?.end?;
        let rate = self.channels.as_ref()?.rate;
        Some(end + (at.elapsed().min(AHEAD).as_secs_f64() * rate).round() as i64)
    }

    /// The view: its controls and readings in a left panel, the graph in the rest.
    #[expect(dead_code, reason = "the page before; goes once the new one is chosen")]
    pub fn show_before(
        &mut self,
        ui: &mut Ui,
        units: &[Unit],
        selected: &mut Option<String>,
        backend: &mut dyn Backend,
    ) {
        let face = style::face(ui.ctx());
        egui::Panel::left("bench")
            .resizable(false)
            .exact_size(SIDE)
            .frame(
                Frame::new()
                    .fill(face.surface)
                    .inner_margin(Margin::same(space::M as i8)),
            )
            .show(ui, |ui| {
                ScrollArea::vertical().show(ui, |ui| self.side(ui, units, selected, backend));
            });
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(face.page)
                    .inner_margin(Margin::same(space::L as i8)),
            )
            .show(ui, |ui| {
                self.poll(ui);
                self.read_whole(ui.ctx());
                self.graph(ui);
            });
    }

    fn side(
        &mut self,
        ui: &mut Ui,
        units: &[Unit],
        selected: &mut Option<String>,
        backend: &mut dyn Backend,
    ) {
        let face = style::face(ui.ctx());
        // While a question is open, the rest of the panel waits for its answer.
        let asking = self.asking.is_some()
            || self.off_confirm
            || self
                .status
                .as_ref()
                .is_some_and(|s| s.confirm_dio.is_some());
        let recording = self.recording();
        let name = label(ui, "Probe");
        let chosen = units
            .iter()
            .find(|u| Some(&u.device.instance) == selected.as_ref());
        ui.add_enabled_ui(!asking, |ui| {
            egui::ComboBox::from_id_salt("bench-unit")
                .width(ui.available_width())
                .selected_text(text(
                    Role::Code,
                    chosen.map_or_else(|| "Select a probe".to_owned(), who),
                ))
                .show_ui(ui, |ui| {
                    for unit in units {
                        let refused = refusal(unit).map(|(why, _)| why);
                        let response = ui
                            .add_enabled_ui(!recording && refused.is_none(), |ui| {
                                ui.selectable_value(
                                    selected,
                                    Some(unit.device.instance.clone()),
                                    text(Role::Code, entry(unit)),
                                )
                            })
                            .inner;
                        response.on_disabled_hover_text(
                            refused.unwrap_or_else(|| "Stop recording first.".to_owned()),
                        );
                    }
                })
                .response
                .labelled_by(name.id);
        });
        let refused = chosen.and_then(refusal);
        match chosen {
            Some(unit) if refused.is_none() && self.restarting.is_none() => {
                self.connect(unit, backend);
            }
            _ => self.disconnect(backend),
        }
        if let Some(unit) = chosen {
            let restarts = unit.takes_restart() && !self.stopped;
            let question = restarts && self.asking == Some(Question::Restart);
            let line = vec2(ui.available_width(), ui.spacing().interact_size.y);
            let ends = egui::Layout::right_to_left(egui::Align::Center);
            ui.allocate_ui_with_layout(line, ends, |ui| {
                if restarts && !question {
                    let free = !recording && !asking && self.restarting.is_none();
                    let response = outline(ui, "Restart", free)
                        .on_hover_text("Restarts the probe, as unplugging it would.");
                    if response.clicked() {
                        self.asking = Some(Question::Restart);
                    }
                    if recording {
                        response.on_disabled_hover_text("Stop recording first.");
                    }
                }
                let what = text(Role::Label, what(unit)).color(face.ink_2);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add_enabled(!asking, egui::Label::new(what).wrap());
                });
            });
            if question {
                ui.add_space(space::S);
                edged(
                    ui,
                    style::Status::Attention,
                    &format!(
                        "Restart {}? Its DIO pins go back to inputs, a Pro's target supply turns off and a capture ends.",
                        who(unit)
                    ),
                );
                ui.add_space(space::S);
                match answers(ui, "Restart", Fill::ink(face), true) {
                    Some(true) => {
                        self.asking = None;
                        self.restart = Some(unit.clone());
                    }
                    Some(false) => self.asking = None,
                    None => {}
                }
            }
        }
        // Whether the notice is drawn already, beside what it is about.
        let mut shown = false;
        if self.stopped {
            ui.add_space(space::S);
            ui.label(text(Role::Body, "Not connected: the USB worker stopped.").color(face.ink_2));
        } else if self.restarting.is_some() {
            ui.add_space(space::S);
            ui.label(text(Role::Body, "Restarting…").color(face.ink_2));
        } else if let Some((why, update)) = &refused {
            ui.add_space(space::S);
            edged(ui, style::Status::Attention, why);
            if *update {
                self.update_offer(ui);
            }
        } else {
            match (&self.status, chosen) {
                (Some(status), _) if status.connected => {
                    let status = status.clone();
                    if status.target_power {
                        self.supply(ui, &status, asking, backend);
                    }
                    if status.energy {
                        self.acquisition(ui, &status, asking, backend);
                    } else {
                        let note = if status.board == Some(BoardKind::Pro) {
                            "This Pro has no energy measurement circuit fitted, so it measures no \
                             energy."
                        } else {
                            "A standalone MCU-Link has DIO pins. Supply control and energy \
                             measurement need a Pro."
                        };
                        ui.add_space(space::S);
                        ui.add(egui::Label::new(text(Role::Body, note).color(face.ink_2)).wrap());
                        self.dio_recording(ui, &status, asking, backend);
                    }
                }
                // Refused for what the unit runs or is: an update, or a jumper, changes it.
                (Some(status), Some(_)) if status.refused.is_some() => {
                    if let Some(why) = self.notice.take() {
                        ui.add_space(space::S);
                        edged(ui, style::Status::Attention, &why);
                        self.notice = Some(why);
                        shown = true;
                    }
                    if status.refused == Some(Refusal::Update) {
                        ui.add_space(space::S);
                        self.update_offer(ui);
                    }
                }
                // The worker dropped the session, after a failure: the notice below says why.
                (Some(_), Some(unit)) => {
                    ui.add_space(space::S);
                    if outline(ui, "Reconnect", !asking).clicked() {
                        self.connection = None;
                        self.connect(unit, backend);
                    }
                }
                (None, Some(_)) if self.connection.is_some() => {
                    ui.add_space(space::S);
                    ui.label(text(Role::Body, "Connecting…").color(face.ink_2));
                }
                _ => {}
            }
        }
        if let Some(notice) = self.notice.clone()
            && !shown
        {
            ui.add_space(space::S);
            edged(ui, style::Status::Attention, &notice);
        }
        ui.add_enabled_ui(!asking, |ui| {
            self.measurements(ui);
            self.markers(ui);
        });
        let refused_session = self.status.as_ref().is_some_and(|s| s.refused.is_some());
        if refused.is_none() && !refused_session && !self.stopped {
            self.dio(ui, chosen, asking, backend);
            if let Some(status) = self
                .status
                .as_ref()
                .filter(|s| s.connected && s.energy && self.restarting.is_none())
            {
                ui.add_enabled_ui(!asking, |ui| calibration(ui, status));
            }
        }
    }

    /// The way to an update, for a unit Bench refuses for what it runs.
    fn update_offer(&mut self, ui: &mut Ui) {
        if outline(ui, "Update under Probes", true).clicked() {
            self.to_units = true;
        }
    }

    /// Recording the DIO pins alone, on a board without energy capture.
    fn dio_recording(
        &mut self,
        ui: &mut Ui,
        status: &Status,
        asking: bool,
        backend: &mut dyn Backend,
    ) {
        let face = style::face(ui.ctx());
        ui.add_space(space::L);
        label(ui, "Recording");
        if status.finishing {
            ui.label(text(Role::Body, "Finishing the file…").color(face.ink_2));
            return;
        }
        if status.recording {
            ui.label(text(Role::Body, "Recording the DIO pins").color(face.ink));
            if outline(ui, "Stop recording", true).clicked() {
                backend.send(Request::Bench(Command::Stop));
            }
            return;
        }
        let pins = status.dio.as_ref().map_or(0, |dio| dio.pins);
        let why = if !status.dio_stream {
            Some("This build of Verge predates DIO recording: update it under Probes.")
        } else if status.dio_reason.is_some() || pins == 0 {
            Some("No DIO pins to record: the DIO section says why.")
        } else {
            None
        };
        let response = outline(ui, "Start recording", !asking && why.is_none());
        if response.clicked() {
            self.start(backend);
        }
        if let Some(why) = why {
            response.on_disabled_hover_text(why);
        }
    }

    fn dio(&mut self, ui: &mut Ui, chosen: Option<&Unit>, asking: bool, backend: &mut dyn Backend) {
        let face = style::face(ui.ctx());
        ui.add_space(space::L);
        label(ui, "DIO");
        let status = self.status.clone();
        let state = status
            .as_ref()
            .filter(|s| s.connected)
            .and_then(|s| s.dio.clone());
        let Some(state) = state else {
            let reason = match &status {
                Some(status) => status.dio_reason.as_ref().map(ToString::to_string),
                None if self.connection.is_some() => Some("Connecting…".to_owned()),
                None => None,
            }
            .unwrap_or_else(|| {
                "Select a Pro or standalone MCU-Link running Verge to use DIO.".into()
            });
            ui.add_enabled(false, egui::Label::new(text(Role::Body, reason)));
            return;
        };
        ui.add_enabled_ui(!asking, |ui| self.dio_pins(ui, &state, backend));
        let place = match chosen.and_then(Unit::verge).and_then(|ours| ours.board) {
            Some(BoardKind::Plain) => {
                "DIO0 to DIO3 are J8's pads, left to right with the USB connector on the left. \
                 They work at 3.3 V only. "
            }
            Some(BoardKind::Pro) => "DIO0 to DIO3 are J19 pins 2 to 5. ",
            _ => "",
        };
        ui.add(
            egui::Label::new(
                text(
                    Role::Body,
                    format!("{place}Inputs have pull-downs. Outputs read their drive."),
                )
                .color(face.ink_2),
            )
            .wrap(),
        );
        if let Some(status) = &status
            && let Some(change) = status.confirm_dio
        {
            let group = group_name(change.mask);
            let pins = if change.mask.count_ones() == 1 {
                "this pin"
            } else {
                "these pins"
            };
            let voltage = if status.board == Some(BoardKind::Plain) {
                " J8 drives 3.3 V, which can damage a target that runs at a lower voltage."
            } else {
                ""
            };
            ui.add_space(space::S);
            edged(
                ui,
                style::Status::Attention,
                &format!(
                    "Drive {group}? Check that the target is not driving {pins}. The probe cannot \
                     detect contention.{voltage}"
                ),
            );
            ui.add_space(space::S);
            match answers(ui, &format!("Drive {group}"), Fill::ink(face), true) {
                Some(true) => backend.send(Request::Bench(Command::Dio {
                    change,
                    confirmed: true,
                })),
                Some(false) => backend.send(Request::Bench(Command::CancelDio)),
                None => {}
            }
        }
    }

    /// The pins' directions and levels, and the controls that change them.
    fn dio_pins(
        &mut self,
        ui: &mut Ui,
        state: &escapement_verge_probe::DioState,
        backend: &mut dyn Backend,
    ) {
        let face = style::face(ui.ctx());
        // On the standalone MCU-Link each pin is a group.
        for group in state
            .groups
            .iter()
            .filter(|&&group| group & state.pins != 0)
        {
            let name = group_name(*group);
            ui.horizontal(|ui| {
                ui.label(text(Role::Code, &name));
                for output in [false, true] {
                    let selected = (state.outputs & group != 0) == output;
                    let words = format!("{name} {}", if output { "output" } else { "input" });
                    let response = choice(ui, if output { "Output" } else { "Input" }, selected);
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &words)
                    });
                    if response.clicked() && !selected {
                        backend.send(Request::Bench(Command::Dio {
                            change: DioChange {
                                mask: *group,
                                outputs: if output { *group } else { 0 },
                                levels: state.levels,
                            },
                            confirmed: false,
                        }));
                    }
                }
            });
        }
        egui::Grid::new("dio-levels")
            .num_columns(4)
            .spacing([space::S, space::XS])
            .show(ui, |ui| {
                for pin in 0..4 {
                    let bit = 1 << pin;
                    if state.pins & bit == 0 {
                        continue;
                    }
                    let output = state.outputs & bit != 0;
                    ui.label(text(Role::Code, format!("DIO{pin}")));
                    ui.label(text(Role::Code, if output { "out" } else { "in" }).color(face.ink_2));
                    let high = state.read & bit != 0;
                    ui.label(
                        text(Role::Figures, if high { "high" } else { "low" }).color(if high {
                            face.ink
                        } else {
                            face.ink_2
                        }),
                    );
                    if output
                        && ui
                            .small_button(text(
                                Role::Label,
                                if state.levels & bit == 0 {
                                    "Set high"
                                } else {
                                    "Set low"
                                },
                            ))
                            .clicked()
                    {
                        backend.send(Request::Bench(Command::Dio {
                            change: DioChange {
                                mask: bit,
                                outputs: bit,
                                levels: state.levels ^ bit,
                            },
                            confirmed: false,
                        }));
                    }
                    ui.end_row();
                }
            });
    }

    fn markers(&mut self, ui: &mut Ui) {
        let (Some(answer), Some(channels)) = (self.answer_now(), self.channels.as_ref()) else {
            return;
        };
        let Some(page) = answer.markers.list.as_ref() else {
            return;
        };
        let losses = self.marker_losses();
        if page.total == 0 && losses == 0 {
            return;
        }
        let face = style::face(ui.ctx());
        ui.add_space(space::L);
        label(ui, "Markers");
        ui.label(text(Role::Figures, format!("{} received", page.total)).color(face.ink));
        if losses > 0 {
            ui.label(
                text(
                    Role::Body,
                    format!(
                        "{losses} marker-loss {}. Some markers are missing.",
                        if losses == 1 { "report" } else { "reports" }
                    ),
                )
                .color(face.attention_ink),
            );
        }
        let mut picked = None;
        ScrollArea::vertical()
            .id_salt("marker-list")
            .max_height(150.0)
            .show(ui, |ui| {
                for marker in &page.entries {
                    let a = &marker.annotation;
                    let number = a.values.as_ref().and_then(|v| v.get("number"));
                    let words = [
                        Some(marker_time(channels.seconds(marker.cursor.tick))),
                        number.cloned(),
                        a.label.clone(),
                    ]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                    // The probe lost markers just before this one.
                    if a.kind.as_deref() == Some("marker-after-loss") {
                        ui.label(text(Role::Body, "Markers lost here").color(face.attention_ink));
                    }
                    let response = ui.add(
                        egui::Button::new(text(Role::Code, words))
                            .selected(self.marker_selected == Some(marker.cursor))
                            .wrap(),
                    );
                    if response.clicked() {
                        picked = Some((marker.cursor, a.id.clone()));
                    }
                }
            });
        if let Some((cursor, id)) = picked {
            self.pick_marker(cursor, id, self.window_width());
        }
        let next = page.next;
        ui.horizontal(|ui| {
            if outline(ui, "First", self.marker_after.is_some()).clicked() {
                self.marker_after = None;
            }
            if outline(ui, "Next", next.is_some()).clicked() {
                self.marker_after = next;
            }
        });
        let successor = answer
            .markers
            .successor
            .as_ref()
            .filter(|(of, _)| Some(*of) == self.marker_selected)
            .and_then(|(_, next)| next.as_ref());
        if outline(
            ui,
            "Select to next marker",
            self.marker_selected.is_some() && successor.is_some(),
        )
        .clicked()
            && let (Some(start), Some(end)) = (self.marker_selected, successor)
        {
            self.select(start.tick..end.cursor.tick);
        }
    }

    /// Selects a marker and centres the view on it, `width` wide. A view of the whole recording
    /// shows it already.
    fn pick_marker(&mut self, cursor: MarkerCursor, id: String, width: i64) {
        self.marker_selected = Some(cursor);
        self.state.note = Some(id);
        let whole = self.answer_now().and_then(|a| a.extent.clone());
        if whole.is_some_and(|whole| self.state.window == Window::At(whole)) {
            return;
        }
        let width = width.max(1);
        let start = cursor.tick - width / 2;
        self.state.window = Window::At(start..start + width);
    }

    /// Marker-loss reports: counted by the worker while the recording is written, from the
    /// recording once it is finished.
    fn marker_losses(&self) -> u64 {
        if self.live.is_some() {
            return self.status.as_ref().map_or(0, |s| s.marker_losses);
        }
        self.viewer.as_ref().map_or(0, |viewer| {
            viewer.recording(|r| {
                r.sources()
                    .first()
                    .and_then(|s| s.extra.get("marker_losses"))
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(0)
            })
        })
    }

    /// The latest answer, for the panel's text.
    fn answer_now(&self) -> Option<Arc<Answer>> {
        self.viewer.as_ref()?.answer()
    }

    /// The window's width on screen, in ticks.
    fn window_width(&self) -> i64 {
        match &self.shown {
            Some(shown) => shown.window.end - shown.window.start,
            None => span(&self.state.window),
        }
    }

    fn supply(&mut self, ui: &mut Ui, status: &Status, asking: bool, backend: &mut dyn Backend) {
        let face = style::face(ui.ctx());
        ui.add_space(space::L);
        label(ui, "Target supply");
        ui.add_enabled_ui(!asking, |ui| {
            ui.horizontal(|ui| {
                // The question takes the button's place.
                if !self.off_confirm
                    && outline(ui, if status.supply { "Turn off" } else { "Turn on" }, true)
                        .clicked()
                {
                    backend.send(Request::Bench(Command::Supply {
                        on: !status.supply,
                        confirmed: false,
                    }));
                }
                ui.label(
                    text(Role::Figures, if status.supply { "on" } else { "off" })
                        .color(if status.supply { face.ink } else { face.ink_2 }),
                );
                if let Some(mv) = status.millivolts.filter(|_| status.energy) {
                    let volts = si(f64::from(mv) * 1e-3, "V");
                    ui.label(text(Role::Figures, volts).color(face.ink_2))
                        .on_hover_text("Measured at the target.");
                }
            });
        });
        if self.off_confirm {
            ui.add_space(space::S);
            edged(
                ui,
                style::Status::Attention,
                "Turn off the target supply? A capture is running, and turning the supply off \
                 removes the target's power.",
            );
            ui.add_space(space::S);
            match answers(ui, "Turn off", Fill::ink(face), true) {
                Some(true) => {
                    backend.send(Request::Bench(Command::Supply {
                        on: false,
                        confirmed: true,
                    }));
                    self.off_confirm = false;
                }
                Some(false) => {
                    self.off_confirm = false;
                    backend.send(Request::Bench(Command::CancelSupply));
                }
                None => {}
            }
        }
        // Without an energy circuit there is nothing to measure it with.
        if !status.energy {
            return;
        }
        if status.millivolts.is_none() {
            ui.label(text(Role::Body, "No reading without a capture").color(face.ink_2));
        }
        let total = match status.total {
            Some(EnergyTotal::Total(total)) => Some(format!(
                "total {} over {} samples since the start",
                si(total.energy_nanojoules as f64 * 1e-9, "J"),
                total.integrated_pairs
            )),
            Some(EnergyTotal::NoSample) => Some("total: no calibrated sample yet".to_owned()),
            _ => None,
        };
        if let Some(total) = total {
            ui.label(text(Role::Figures, total).color(face.ink_2))
                .on_hover_text("The probe's energy total, which a capture's start clears.");
        }
    }

    fn acquisition(
        &mut self,
        ui: &mut Ui,
        status: &Status,
        asking: bool,
        backend: &mut dyn Backend,
    ) {
        let face = style::face(ui.ctx());
        ui.add_space(space::L);
        label(ui, "Acquisition");
        if status.finishing {
            ui.label(text(Role::Body, "Finishing the file…").color(face.ink_2));
            return;
        }
        if status.recording {
            ui.label(
                match status.rate {
                    None => text(Role::Body, "Waiting for the stream"),
                    Some(rate) => text(Role::Figures, format!("{rate} samples/s · recording")),
                }
                .color(face.ink),
            );
            if outline(ui, "Stop recording", !asking).clicked() {
                backend.send(Request::Bench(Command::Stop));
            }
            return;
        }
        if let Some(EnergyTotal::Failed(total)) = status.total {
            ui.add(
                egui::Label::new(
                    text(
                        Role::Body,
                        format!(
                            "The last capture failed after {} over {} samples: the ADC overran, its \
                             DMA failed or the probe fell behind reading it. Starting a capture \
                             clears it.",
                            si(total.energy_nanojoules as f64 * 1e-9, "J"),
                            total.integrated_pairs
                        ),
                    )
                    .color(face.attention_ink),
                )
                .wrap(),
            );
        }
        ui.add_enabled_ui(!asking, |ui| {
            if status.capturing {
                // Recording a running capture keeps its rate and ranges.
                ui.add(
                    egui::Label::new(
                        text(
                            Role::Body,
                            match status.running_rate {
                                Some(rate) => {
                                    format!("Started elsewhere, at {rate} samples/s")
                                }
                                None => "Started elsewhere, at its own rate".to_owned(),
                            },
                        )
                        .color(face.ink),
                    )
                    .wrap(),
                );
            } else {
                ui.add(
                    egui::DragValue::new(&mut self.rate)
                        .range(1..=100_000)
                        .suffix(" samples/s"),
                );
                ui.horizontal_wrapped(|ui| {
                    for rate in [1_000, 25_000, 65_000, 100_000] {
                        if choice(ui, &format!("{}k", rate / 1000), self.rate == rate).clicked() {
                            self.rate = rate;
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    for (ranges, words) in [
                        (EnergyRanges::Auto, "Auto range"),
                        (EnergyRanges::High, "High range"),
                    ] {
                        if choice(ui, words, self.ranges == ranges).clicked() {
                            self.ranges = ranges;
                        }
                    }
                });
                ui.add(
                    egui::Label::new(
                        text(
                            Role::Body,
                            match self.ranges {
                                EnergyRanges::Auto => {
                                    "Reads currents down to tens of nA. Each switch to the low \
                                     range dips the reading for about a millisecond."
                                }
                                EnergyRanges::High => {
                                    "Reads the target undisturbed, but currents under about 0.65 \
                                     mA read unreliably and are marked under range."
                                }
                            },
                        )
                        .color(face.ink_2),
                    )
                    .wrap(),
                );
            }
            let words = if status.capturing {
                "Record running capture"
            } else {
                "Start recording"
            };
            if outline(ui, words, true).clicked() {
                self.start(backend);
            }
            if !status.capturing {
                ui.add(
                    egui::Label::new(
                        text(
                            Role::Body,
                            "Starting clears the probe's energy total. It can also cut the \
                             target's power for about 0.2 s, while the probe calibrates.",
                        )
                        .color(face.ink_2),
                    )
                    .wrap(),
                );
            }
            if status.dio_reason.is_some() {
                ui.add(
                    egui::Label::new(
                        text(
                            Role::Body,
                            "DIO is unavailable, so a recording holds no DIO pins.",
                        )
                        .color(face.ink_2),
                    )
                    .wrap(),
                );
            }
        });
    }

    /// The visible window's readings and the selection's, side by side.
    fn measurements(&mut self, ui: &mut Ui) {
        let Some(answer) = self.answer_now() else {
            return;
        };
        let edges = self.lane_edges(&answer);
        let Some(channels) = self.channels.as_ref() else {
            return;
        };
        let face = style::face(ui.ctx());
        ui.add_space(space::L);
        let window = answer.statistics.first();
        // The answer's selection is the one asked; one moved since waits for its own.
        let selection = self.selection().map(|selection| {
            answer
                .statistics
                .get(1)
                .filter(|statistics| statistics.interval == selection)
        });
        if channels.i.is_some() {
            if let Some(cycle) = self.whole_measurements(ui) {
                self.show_longest(&cycle);
            }
            ui.add_space(space::S);
        } else {
            label(ui, "Measurements");
        }
        let Some(channels) = self.channels.as_ref() else {
            return;
        };
        // Both ends typed alike still show, to be typed on.
        if let [Some(a), Some(b)] = self.cursors.ticks() {
            let mut changed = None;
            ui.horizontal(|ui| {
                let mut start = channels.seconds(a.min(b));
                let mut end = channels.seconds(a.max(b));
                let from = ui.add(
                    egui::DragValue::new(&mut start)
                        .speed(0.001)
                        .max_decimals(6)
                        .suffix(" s"),
                );
                ui.label(text(Role::Body, "to").color(face.ink_2));
                let to = ui.add(
                    egui::DragValue::new(&mut end)
                        .speed(0.001)
                        .max_decimals(6)
                        .suffix(" s"),
                );
                if from.changed() || to.changed() {
                    let (a, b) = (channels.ticks(start), channels.ticks(end));
                    changed = Some(a.min(b)..a.max(b));
                }
            });
            if let Some(selection) = changed {
                place(&mut self.cursors, selection);
            }
            ui.horizontal(|ui| {
                let selection = self.cursors.stretch();
                if outline(ui, "Zoom to selection", selection.is_some()).clicked()
                    && let Some(selection) = selection
                {
                    self.state.window = Window::At(selection);
                }
                if outline(ui, "Clear", true).clicked() {
                    self.cursors.clear();
                }
            });
        }
        egui::Grid::new("bench-measurements")
            .num_columns(3)
            .spacing(vec2(space::S, space::XS))
            .min_col_width(NAMES)
            .show(ui, |ui| {
                ui.label("");
                label(ui, "Window");
                if selection.is_some() {
                    label(ui, "Selection");
                }
                ui.end_row();
                let columns: Vec<Option<&Statistics>> =
                    std::iter::once(window).chain(selection).collect();
                // A recording of DIO edges alone: its duration, and each pin's edges.
                if channels.i.is_none() {
                    let (name, value) = READINGS[0];
                    label(ui, &sentence_case(name));
                    for column in &columns {
                        let words = column.map_or_else(
                            || "…".to_owned(),
                            |statistics| value(&Reading::new(statistics, channels)),
                        );
                        ui.label(text(Role::Figures, words).color(face.ink));
                    }
                    ui.end_row();
                    for (k, pin) in channels.pins.iter().enumerate() {
                        label(ui, &format!("{pin} edges"));
                        for counts in &edges {
                            let words = counts
                                .as_ref()
                                .and_then(|counts| counts.get(k))
                                .map_or_else(|| "…".to_owned(), ToString::to_string);
                            ui.label(text(Role::Figures, words).color(face.ink));
                        }
                        ui.end_row();
                    }
                    return;
                }
                for (name, value) in READINGS {
                    label(ui, &sentence_case(name));
                    for column in &columns {
                        let words = column.map_or_else(
                            || "…".to_owned(),
                            |statistics| value(&Reading::new(statistics, channels)),
                        );
                        ui.label(text(Role::Figures, words).color(face.ink));
                    }
                    ui.end_row();
                }
                label(ui, "Unmeasured");
                for column in &columns {
                    let missing = column.and_then(|statistics| {
                        let current = Reading::new(statistics, channels).current?;
                        // Time outside the recording counts as unmeasured too: the duration
                        // above is the whole interval.
                        let interval = &statistics.interval;
                        let ticks = current.unmeasured(interval, interval);
                        Some(ticks.as_f64() / channels.rate)
                    });
                    ui.label(match missing {
                        Some(s) if s <= 0.0 => text(Role::Figures, "none").color(face.ink_2),
                        Some(s) => text(Role::Figures, si(s, "s")).color(face.attention_ink),
                        None => text(Role::Figures, "…").color(face.ink),
                    });
                }
                ui.end_row();
            });
    }

    /// The recording's own figures, beside those of the recording compared with or else of the
    /// selection, where that has any. Gives the wake-ups whose longest the user asks to see.
    fn whole_measurements(&mut self, ui: &mut Ui) -> Option<Cycle> {
        let face = style::face(ui.ctx());
        let rhythm = self.rhythm();
        ui.horizontal(|ui| {
            label(ui, "Measurements");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let size = ui.add(
                    egui::DragValue::new(&mut self.battery)
                        .range(1.0..=1e6)
                        .max_decimals(1)
                        .suffix(" mAh"),
                );
                let name = label(ui, "Battery");
                size.labelled_by(name.id);
            });
        });
        egui::Grid::new("bench-whole")
            .num_columns(3)
            .spacing(vec2(space::S, space::XS))
            .min_col_width(NAMES)
            .show(ui, |ui| {
                ui.label("");
                label(ui, "Recording").on_hover_text("All of it, whatever the graph shows.");
                let beside = if let Some(kept) = &self.compared {
                    label(ui, "Compared").on_hover_text(&kept.figures.about);
                    Some(kept.rhythm)
                } else {
                    let part = self.selection().and_then(|part| self.rhythm_of(&part));
                    if part.is_some() {
                        label(ui, "Selection")
                            .on_hover_text("From the wake-ups that are whole inside it.");
                    }
                    part
                };
                ui.end_row();
                let rhythms = std::iter::once(rhythm).chain(beside.map(Some));
                let rhythms: Vec<Option<Rhythm>> = rhythms.collect();
                label(ui, "Battery life").on_hover_text(
                    "At the average current over whole wake-up periods. A part of one at the end \
                     would count its wake-up for all of it, or miss it.",
                );
                for rhythm in &rhythms {
                    let words = match rhythm {
                        None => "…".to_owned(),
                        Some(rhythm) => rhythm.mean.map_or_else(
                            || "–".to_owned(),
                            |mean| battery_life(self.battery, mean),
                        ),
                    };
                    ui.label(text(Role::Figures, words).color(face.ink));
                }
                ui.end_row();
                for (name, value) in RHYTHM {
                    label(ui, name).on_hover_text(
                        "Found in the current once the recording has ended. A wake-up starts \
                         where it passes the recording's average, and ends halfway back to what \
                         the board draws in between. These are averages over all of them.",
                    );
                    for rhythm in &rhythms {
                        let words = match rhythm.and_then(|r| r.cycle) {
                            None => "…".to_owned(),
                            Some(None) => "–".to_owned(),
                            Some(Some(cycle)) => value(&cycle),
                        };
                        ui.label(text(Role::Figures, words).color(face.ink));
                    }
                    ui.end_row();
                }
            });
        let cycle = rhythm?.cycle??;
        let words = format!("Show the longest, at {:.2} s", cycle.longest_at);
        outline(ui, &words, true).clicked().then_some(cycle)
    }

    /// Selects the longest wake-up of `cycle`, with some of the sleep around it in view.
    fn show_longest(&mut self, cycle: &Cycle) {
        let Some(channels) = &self.channels else {
            return;
        };
        let start = channels.ticks(cycle.longest_at);
        let width = channels.ticks(cycle.longest);
        self.select(start..start + width);
        self.state.window = Window::At(start - 2 * width..start + 3 * width);
    }

    /// Takes in the open recording's own figures, and starts reading what is still to be read.
    fn read_whole(&mut self, ctx: &egui::Context) {
        let (Some(viewer), Some(channels)) = (&self.viewer, &self.channels) else {
            return;
        };
        let Some(i) = channels.i else { return };
        if let Some(read) = &mut self.whole_read {
            loop {
                match read.results.try_recv() {
                    Ok(whole) => self.whole = Some(whole),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        read.done = true;
                        break;
                    }
                }
            }
        }
        let live = self.live.is_some();
        let due = self.whole_read.as_ref().is_none_or(|read| {
            if live {
                read.done && read.started.elapsed() >= WHOLE_EVERY
            } else {
                read.live
            }
        });
        if !due {
            return;
        }
        let traces = Traces {
            i,
            v: channels.v,
            p: channels.p,
            low: channels.low,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let (send, results) = mpsc::channel();
        let (viewer, ctx, stop) = (Arc::clone(viewer), ctx.clone(), Arc::clone(&cancel));
        if live {
            let mut whole = self.whole.clone().unwrap_or_default();
            let most = channels.ticks(LIVE_PART);
            std::thread::spawn(move || {
                // A part at a time: the view waits for its reader before it takes in more.
                while !stop.load(Ordering::Relaxed)
                    && viewer
                        .recording(|r| whole.add(r, traces, most, &stop))
                        .is_some()
                {}
                let _ = send.send(whole);
            });
        } else {
            std::thread::spawn(move || {
                let mut whole = Whole::default();
                viewer.recording(|r| {
                    whole.add(r, traces, i64::MAX, &stop);
                    whole.read_on = traces
                        .low
                        .and_then(|low| ReadOn::over(r, low, &whole.ticks));
                });
                let _ = send.send(whole.clone());
                ctx.request_repaint();
                if let Ok(found) = WakeUps::find(|f| viewer.recording(f), traces.i, &stop) {
                    whole.steady = found.as_ref().and_then(|found| {
                        let periods = found.whole_periods(&whole.ticks);
                        let part = viewer.recording(|r| r.statistics(periods, &stop).ok())?;
                        part.channels.get(traces.i)?.as_ref()?.mean()
                    });
                    whole.wake_ups = Some(found.map(Arc::new));
                    let _ = send.send(whole);
                    ctx.request_repaint();
                }
            });
        }
        self.whole_read = Some(WholeRead {
            cancel,
            results,
            live,
            started: Instant::now(),
            done: false,
        });
    }

    /// The recording's own rhythm.
    fn rhythm(&self) -> Option<Rhythm> {
        let (whole, channels) = (self.whole.as_ref()?, self.channels.as_ref()?);
        Some(Rhythm {
            mean: whole.mean(),
            cycle: whole
                .wake_ups
                .as_ref()
                .map(|found| Cycle::over(found.as_ref()?, &whole.ticks, channels.timebase)),
        })
    }

    /// The rhythm of a part of the recording: none unless the board woke twice in it, since one
    /// wake-up says little of how it goes on.
    fn rhythm_of(&self, part: &Range<i64>) -> Option<Rhythm> {
        let found = self.whole.as_ref()?.wake_ups.as_ref()?.as_ref()?;
        let cycle = Cycle::over(found, part, self.channels.as_ref()?.timebase)
            .filter(|cycle| cycle.wake_ups >= 2)?;
        Some(Rhythm {
            mean: cycle.mean_amps(),
            cycle: Some(Some(cycle)),
        })
    }

    /// Each lane's edges over the window and the selection, in a recording of DIO edges alone:
    /// counted once for each interval, from a finished recording's index. A recording still being
    /// written is not counted.
    fn lane_edges(&mut self, answer: &Answer) -> Vec<Option<Vec<u64>>> {
        let (Some(viewer), Some(channels)) = (self.viewer.clone(), self.channels.as_ref()) else {
            return Vec::new();
        };
        if channels.i.is_some() || self.live.is_some() {
            return Vec::new();
        }
        let lanes = channels.lanes.clone();
        let mut intervals = vec![answer.window.clone()];
        intervals.extend(self.selection());
        intervals
            .into_iter()
            .map(|interval| {
                if let Some((_, counts)) = self.edges.iter().find(|(at, _)| *at == interval) {
                    return Some(counts.clone());
                }
                let counts = viewer.recording(|r| {
                    lanes
                        .iter()
                        .map(|&lane| {
                            r.edge_count(
                                lane,
                                interval.start,
                                interval.end,
                                &AtomicBool::new(false),
                            )
                            .ok()
                        })
                        .collect::<Option<Vec<u64>>>()
                })?;
                // The window and the selection, and the ones before them.
                if self.edges.len() >= 4 {
                    self.edges.remove(0);
                }
                self.edges.push((interval, counts.clone()));
                Some(counts)
            })
            .collect()
    }

    /// The open recording's name and what can be done with it, under the graph.
    fn files(&mut self, ui: &mut Ui) {
        let face = style::face(ui.ctx());
        if let Some(Question::Discard(path)) = self.asking.clone() {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            edged(
                ui,
                style::Status::Attention,
                &format!(
                    "Delete {name} from {}? It cannot be undone.",
                    path.parent().unwrap_or(Path::new("disk")).display()
                ),
            );
            ui.add_space(space::S);
            match answers(ui, "Delete", Fill::ink(face), true) {
                Some(true) => {
                    self.asking = None;
                    self.discard(path);
                }
                Some(false) => self.asking = None,
                None => {}
            }
            return;
        }
        let idle = self.io.is_none() && self.compactions.is_empty();
        let open = self.path.is_some() && self.viewer.is_some();
        let pairs = self.channels.as_ref().is_some_and(|c| c.i.is_some());
        let exportable = open && !self.recording() && pairs;
        ui.horizontal(|ui| {
            if outline(ui, "Open…", idle).clicked() {
                self.ask_file(ui.ctx(), FileAction::Open);
            }
            if self.recovered.is_empty() && self.path.is_none() {
                return;
            }
            ui.add_space(space::S);
            let name = label(ui, "Kept on disk");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if outline(ui, "Discard…", idle && open && !self.recording()).clicked()
                    && let Some(path) = self.path.clone()
                {
                    self.asking = Some(Question::Discard(path));
                }
                // A file the file thread is compacting can't take a second reader: Windows
                // refuses the rename while one holds it.
                ui.add_enabled_ui(idle, |ui| self.kept_list(ui, name.id));
            });
        });
        ui.add_space(space::S);
        // No button's words change with what is selected: the ones after it would move.
        ui.horizontal_wrapped(|ui| {
            if outline(ui, "Save as…", idle && open && !self.recording()).clicked()
                && let Some(from) = self.path.clone()
            {
                self.ask_file(ui.ctx(), FileAction::Save(from));
            }
            let comparing = self.compared.is_some();
            // What is kept is not filled in later, so it waits for the wake-ups as well.
            let known = |w: &Whole| w.mean().is_some() && w.wake_ups.is_some();
            let whole = self.live.is_none() && self.whole.as_ref().is_some_and(known);
            let compare = choice_button(face, "Compare", comparing);
            if ui
                .add_enabled(comparing || whole, compare)
                .on_hover_text(if comparing {
                    "Lets go of the recording kept to compare with."
                } else {
                    "Keeps this recording's figures, to compare the next one you open or make \
                     with."
                })
                .on_disabled_hover_text(
                    "Compares whole recordings, so it needs one that has ended.",
                )
                .clicked()
            {
                self.compared = match (comparing, self.whole_figures(), self.rhythm()) {
                    (false, Some(figures), Some(rhythm)) => Some(Kept { figures, rhythm }),
                    _ => None,
                };
            }
            let why = if open && !pairs {
                "This recording holds DIO edges only. CSV and sigrok exports need voltage and \
                 current samples."
            } else if self.recording() {
                "Export once the recording stops."
            } else {
                "Open a recording to export it."
            };
            let what = if self.selection().is_some() {
                "Exports the selection, with whole samples at its ends. Clear it to export all."
            } else {
                "Exports the whole recording."
            };
            for (words, csv) in [("Export CSV…", true), ("Export sigrok…", false)] {
                let response = outline(ui, words, idle && exportable).on_hover_text(what);
                if response.clicked()
                    && let Some(from) = self.path.clone()
                {
                    let interval = self.selection();
                    self.ask_file(
                        ui.ctx(),
                        FileAction::Export {
                            from,
                            csv,
                            interval,
                        },
                    );
                }
                if idle {
                    response.on_disabled_hover_text(why);
                }
            }
        });
    }

    /// The open recording, and the ones in the record directory to open instead. A recording adds
    /// to them until it is discarded.
    fn kept_list(&mut self, ui: &mut Ui, name: egui::Id) {
        let shown = if self.path.is_some() {
            self.name()
        } else {
            match self.recovered.len() {
                1 => "1 recording".to_owned(),
                n => format!("{n} recordings"),
            }
        };
        let list = egui::ComboBox::from_id_salt("bench-retained")
            .width(ui.available_width())
            .truncate()
            .selected_text(text(Role::Code, shown))
            .show_ui(ui, |ui| {
                for path in self.recovered.clone() {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    if ui
                        .selectable_label(self.path.as_ref() == Some(&path), text(Role::Code, name))
                        .clicked()
                    {
                        self.open(path);
                    }
                }
            })
            .response
            .labelled_by(name);
        if let Some(path) = &self.path {
            list.on_hover_text(path.display().to_string());
        }
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        let rate = self.channels.as_ref().map(|c| c.rate);
        // A recording of DIO edges alone has no trace to choose. With no recording open, only a
        // probe that captures energy can give the graph one.
        let trace = match &self.channels {
            Some(channels) => channels.i.is_some(),
            None => self
                .status
                .as_ref()
                .is_some_and(|s| s.connected && s.energy),
        };
        ui.horizontal_wrapped(|ui| {
            if trace {
                for quantity in [Quantity::Current, Quantity::Voltage, Quantity::Power] {
                    if choice(ui, quantity.word(), self.quantity == quantity).clicked()
                        && self.quantity != quantity
                    {
                        self.quantity = quantity;
                        self.state.y = Y::Fit;
                    }
                }
                ui.add_space(space::M);
            }
            for seconds in [1, 10, 60] {
                let Some(rate) = rate else { break };
                let width = (seconds as f64 * rate).round() as i64;
                let on = span(&self.state.window) == width;
                if choice(ui, &format!("{seconds}s"), on).clicked() {
                    self.state.window = match &self.state.window {
                        Window::Follow { .. } => Window::Follow { span: width },
                        // A window the user moved keeps its end.
                        Window::At(at) => Window::At(at.end - width..at.end),
                    };
                }
            }
            // One being written has no whole yet.
            if self.live.is_none()
                && let Some(whole) = self.answer_now().and_then(|a| a.extent.clone())
            {
                let on = self.state.window == Window::At(whole.clone());
                if choice(ui, "All", on).clicked() {
                    self.state.window = Window::At(whole);
                }
            }
            if trace || rate.is_some() {
                ui.add_space(space::M);
            }
            if choice(ui, "Select", self.select_mode).clicked() {
                self.select_mode = !self.select_mode;
            }
            let fitted = matches!(self.state.y, Y::Fit);
            if (trace || self.channels.is_some()) && choice(ui, "Fit Y", fitted).clicked() {
                self.state.y = match (fitted, &self.shown) {
                    // Off the fit where it stands: the range drawn last frame.
                    (true, Some(shown)) => Y::Fixed {
                        low: shown.y.0,
                        high: shown.y.1,
                    },
                    (true, None) => Y::Fit,
                    (false, _) => Y::Fit,
                };
            }
        });
        ui.add_space(space::S);
    }

    /// The main figures over the graph: the selection's, or the visible window's without one. While
    /// comparing, the recording's own and the ones it is compared with, which are of whole
    /// recordings too.
    fn headline(&mut self, ui: &mut Ui) {
        let figures = self.figures();
        if self.compared.is_none() {
            if let Some(figures) = figures {
                figures.line(ui, figures.whose, &figures.how, HOW);
                ui.add_space(space::S);
            }
            return;
        }
        // The panel has the selection's too, so a small window goes without them here.
        let room = ui.available_height() > 480.0;
        if let Some(figures) = figures.filter(|_| room && self.selection().is_some()) {
            figures.line(ui, figures.whose, &figures.how, HOW);
        }
        let now = self.whole_figures();
        if let Some(now) = &now {
            now.line(ui, now.whose, if room { &now.how } else { "" }, HOW);
        }
        if let Some(kept) = &self.compared {
            let change = now
                .and_then(|now| Some(now.mean? / kept.figures.mean?))
                .map_or_else(String::new, change);
            kept.figures
                .line(ui, "Compared", &change, &kept.figures.about);
        }
        ui.add_space(space::S);
    }

    /// What to say of a recording that read no voltage: its flat 0 A looks like a board asleep.
    fn unpowered(&self) -> Option<&'static str> {
        if !self.whole.as_ref()?.unpowered() {
            return None;
        }
        Some(match &self.status {
            _ if self.live.is_none() => {
                "This recording read 0 V throughout. Nothing fed your board, so its current says \
                 nothing."
            }
            Some(status) if status.target_power && !status.supply => {
                "It reads 0 V. Nothing feeds your board, and the Pro's own supply is off. Turn on \
                 Supply below, then record again: the averages count the time before too."
            }
            _ => {
                "It reads 0 V. Nothing feeds your board through J9. Once something does, record \
                 again: the averages count the time before too."
            }
        })
    }

    /// The whole recording's main figures.
    fn whole_figures(&self) -> Option<Figures> {
        let (whole, channels) = (self.whole.as_ref()?, self.channels.as_ref()?);
        let mean = whole.mean();
        let amps = |a: Option<f64>| a.map_or_else(|| "…".to_owned(), |a| si(a, "A"));
        let how = how(whole.read_on, channels);
        let mut about = self.name();
        if whole.measured > 0.0 {
            about += &format!(". {}", si(whole.volt_seconds / whole.measured, "V"));
        }
        if !how.is_empty() {
            about += &format!(". {how}");
        }
        Some(Figures {
            whose: "Recording",
            values: [
                si(channels.seconds(whole.ticks.end - whole.ticks.start), "s"),
                amps(mean),
                amps(whole.peak),
                si(whole.joules, "J"),
            ],
            mean,
            how,
            about,
        })
    }

    /// The open recording's file name.
    fn name(&self) -> String {
        self.path
            .as_ref()
            .and_then(|path| path.file_name())
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    /// What the line over the graph says of the selection, or of the visible window without one.
    fn figures(&mut self) -> Option<Figures> {
        let answer = self.answer_now()?;
        let selection = self.selection();
        let interval = selection.clone().unwrap_or_else(|| answer.window.clone());
        let read_on = self.read_on(&interval);
        let channels = self.channels.as_ref()?;
        channels.i?;
        let (whose, statistics) = match &selection {
            // The answer's selection is the one asked; one moved since waits for its own.
            Some(selection) => (
                "Selection",
                answer
                    .statistics
                    .get(1)
                    .filter(|s| s.interval == *selection),
            ),
            None => ("Window", answer.statistics.first()),
        };
        let reading = statistics.map(|s| Reading::new(s, channels));
        let values = MAIN.map(|name| {
            let (_, value) = READINGS
                .iter()
                .find(|(n, _)| *n == name)
                .expect("a reading's name");
            reading.as_ref().map_or_else(|| "…".to_owned(), value)
        });
        let how = how(read_on, channels);
        let mut about = format!(
            "{}, {} to {}",
            self.name(),
            marker_time(channels.seconds(interval.start)),
            marker_time(channels.seconds(interval.end))
        );
        if let Some(volts) = reading.as_ref().and_then(|r| r.voltage?.mean()) {
            about += &format!(". {}", si(volts, "V"));
        }
        if !how.is_empty() {
            about += &format!(". {how}");
        }
        Some(Figures {
            whose,
            values,
            mean: reading.and_then(|r| r.current?.mean()),
            how,
            about,
        })
    }

    /// The range that read `interval`, from a finished recording's index. A recording still being
    /// written would read its edges every frame.
    fn read_on(&mut self, interval: &Range<i64>) -> Option<ReadOn> {
        let low = self.channels.as_ref()?.low?;
        if self.live.is_some() {
            return None;
        }
        if let Some((at, read)) = &self.read_on
            && at == interval
        {
            return *read;
        }
        let read = self
            .viewer
            .as_ref()?
            .recording(|r| ReadOn::over(r, low, interval));
        self.read_on = Some((interval.clone(), read));
        read
    }

    fn graph(&mut self, ui: &mut Ui) {
        let face = style::face(ui.ctx());
        self.toolbar(ui);
        self.headline(ui);
        if let Some(why) = self.unpowered() {
            edged(ui, style::Status::Attention, why);
            ui.add_space(space::S);
        }
        let (Some(viewer), Some(channels)) = (self.viewer.clone(), self.channels.as_ref()) else {
            let size = vec2(
                ui.available_width(),
                (ui.available_height() - 100.0).max(160.0),
            );
            Frame::new()
                .fill(face.surface)
                .stroke(Stroke::new(1.0, face.hair))
                .corner_radius(CornerRadius::same(style::RADIUS))
                .show(ui, |ui| {
                    ui.set_min_size(size);
                    ui.set_max_size(size);
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            text(
                                Role::Body,
                                if self.path.is_some() {
                                    "Loading the recording…"
                                } else if self
                                    .status
                                    .as_ref()
                                    .is_some_and(|s| s.connected && (s.energy || s.dio_stream))
                                {
                                    "Start a recording, or open one."
                                } else {
                                    "Open a recording."
                                },
                            )
                            .color(face.ink_2),
                        );
                    });
                });
            ui.add_space(space::S);
            self.files(ui);
            return;
        };
        let palette = palette(face);
        let trace = channels.trace(self.quantity);
        let lanes = channels.lanes.clone();
        let under_range = trace.zip(channels.under).map(|(trace, channel)| Flag {
            trace,
            channel,
            word: Some("under range"),
        });
        let high_range_only = channels.high_range_only;
        let i = channels.i;
        let now = self.now();
        let mut extras = Extras::default();
        extras.marker_list = Some((self.marker_after, MARKER_PAGE));
        extras.successor_of = self.marker_selected;
        let top = ui.cursor().top();
        let width = self.window_width();
        let fitted = matches!(self.state.y, Y::Fit);
        // `Notes::Annotated` keeps what it finds in a graph's first frame, before a live
        // recording's first marker.
        let notes = if viewer.recording(|r| r.annotated()) {
            Notes::Always
        } else {
            Notes::Never
        };
        let graph = match trace {
            Some(trace) => Graph::new(&viewer, &mut self.state, &palette, trace)
                .flags(under_range.as_slice())
                .include_zero(true),
            None => Graph::lanes_only(&viewer, &mut self.state, &palette),
        }
        .lanes(&lanes)
        .extras(extras)
        .notes(notes)
        .value_gestures(!fitted)
        .cursors(&mut self.cursors)
        .cursor_statistics(true)
        .cursor_clicks(false)
        .drag_sets_cursors(self.select_mode)
        .now(now)
        .motion(motion(ui.ctx()));
        let least = graph.least_height(ui.ctx());
        let room = ui.available_height() - self.footer;
        // The overview strip goes before the trace drops under its room.
        let strip = if trace.is_some() && room - STRIP - space::S >= least + TRACE_ROOM {
            STRIP + space::S
        } else {
            0.0
        };
        let height = (room - strip).max(least).max(160.0);
        let response = ui.add(graph.height(height));
        self.shown = Graph::shown(&response);
        // The graph zooms in on a marker clicked in its lane. Here it centres, as in the list.
        if let Some(clicked) = self.shown.as_ref().and_then(|s| s.clicked_note.clone())
            && let Some(cursor) = clicked.cursor
        {
            self.pick_marker(cursor, clicked.id, width);
        }
        if strip > 0.0 {
            ui.add_space(space::S);
            ui.add(
                Strip::new(&viewer, &mut self.state, &palette)
                    .include_zero(true)
                    .now(now)
                    .height(STRIP),
            );
        }
        if high_range_only {
            ui.label(
                text(
                    Role::Body,
                    "This capture held the high range: currents under about 0.65 mA read unreliably",
                )
                .color(face.ink_2),
            );
        }
        let (lost, dio_losses) = self.losses(&viewer, i, &lanes);
        if lost > 0 {
            ui.label(
                text(Role::Body, format!("{lost} samples lost in this recording"))
                    .color(face.attention_ink),
            );
        }
        if dio_losses > 0 {
            let words = self.dio_loss_words(&viewer, dio_losses, &lanes);
            ui.label(text(Role::Body, words).color(face.attention_ink));
        }
        ui.add_space(space::S);
        self.files(ui);
        // What follows the graph, measured each frame so the graph leaves room for it.
        let footer = ui.cursor().top() - top - height - strip + space::S;
        if (footer - self.footer).abs() > 0.5 {
            self.footer = footer;
            ui.ctx().request_repaint();
        }
    }

    /// Pairs lost, and losses of DIO changes: counted by the worker while the recording is
    /// written, from the recording once it is finished.
    fn losses(&self, viewer: &Viewer, i: Option<usize>, lanes: &[usize]) -> (u64, u64) {
        let lost = i.map_or(0, |i| viewer.recording(|r| r.lost(i)));
        let dio = match (&self.live, lanes.first()) {
            (Some(_), _) => self.status.as_ref().map_or(0, |s| s.edge_losses),
            (None, Some(&lane)) => viewer.recording(|r| r.gaps(lane)) as u64,
            (None, None) => 0,
        };
        (lost, dio)
    }

    /// What the line under the graph says of `losses` losses of DIO changes: how many, and in a
    /// finished recording when and for how long.
    fn dio_loss_words(&mut self, viewer: &Viewer, losses: u64, lanes: &[usize]) -> String {
        let times = match losses {
            1 => "once".to_owned(),
            2 => "twice".to_owned(),
            n => format!("{n} times"),
        };
        let (None, Some(&lane), Some(channels)) = (&self.live, lanes.first(), &self.channels)
        else {
            return format!("DIO changes lost {times}");
        };
        if let Some((counted, words)) = &self.dio_lost
            && *counted == losses
        {
            return words.clone();
        }
        let lost = viewer.recording(|r| match r.known(lane) {
            Ok(ChannelPlace::Digital { start, gaps, .. }) => {
                // One from the recording's start isn't among them: the channel starts after it.
                let first = (gaps.len() < r.gaps(lane)).then_some(0..start);
                first
                    .into_iter()
                    .chain(gaps.iter().map(|gap| gap.from..gap.to))
                    .collect()
            }
            _ => Vec::new(),
        });
        let words = match lost.first() {
            None => format!("DIO changes lost {times}"),
            Some(first) => {
                let ticks: i64 = lost.iter().map(|gap| gap.end - gap.start).sum();
                let long = si(channels.seconds(ticks), "s");
                match (lost.len(), first.start) {
                    (1, 0) => format!("DIO changes lost in the first {long}"),
                    (1, at) => format!(
                        "DIO changes lost for {long} at {}",
                        marker_time(channels.seconds(at))
                    ),
                    (_, at) => format!(
                        "DIO changes lost {times}, {long} in all, the first at {}",
                        marker_time(channels.seconds(at))
                    ),
                }
            }
        };
        self.dio_lost = Some((losses, words.clone()));
        words
    }

    /// Deletes the recording at `path` from disk. The panel has asked.
    fn discard(&mut self, path: PathBuf) {
        if self.io.is_some() {
            return;
        }
        self.work(move || {
            std::fs::remove_file(&path)?;
            Ok(FileResult::Discarded(path))
        });
    }

    /// Asks for the file `action` needs, which [`tick`](Self::tick) then does.
    fn ask_file(&mut self, ctx: &egui::Context, action: FileAction) {
        if self.io.is_some() {
            return;
        }
        let seconds = |tick| self.channels.as_ref().map_or(0.0, |c| c.seconds(tick));
        let name = action.suggested(seconds).unwrap_or_default();
        let save = |title: &str, extension: &str| {
            let dialog = AsyncFileDialog::new()
                .set_title(title)
                .set_file_name(&name)
                .add_filter(title, &[extension]);
            crate::dialog::save_file(ctx, dialog)
        };
        let asked = match &action {
            FileAction::Open => crate::dialog::pick_file(
                ctx,
                AsyncFileDialog::new().add_filter("tickwave recording", &["tickwave"]),
            ),
            FileAction::Save(_) => save("Save recording", "tickwave"),
            FileAction::Export { csv: true, .. } => save("Export CSV", "csv"),
            FileAction::Export { csv: false, .. } => save("Export sigrok", "sr"),
        };
        match asked {
            Ok(answer) => self.io = Some(Io::Dialog(action, answer)),
            Err(error) => self.file_failed(format!("Asking for a file: {error}")),
        }
    }
}

/// The calibration points the probe's latest calibration left for each current range, as `verge
/// energy calibration` shows them: each point's ADC code and the current it stands for.
fn calibration(ui: &mut Ui, status: &Status) {
    let Some(ranges) = &status.calibration else {
        return;
    };
    let face = style::face(ui.ctx());
    ui.add_space(space::S);
    egui::CollapsingHeader::new(text(Role::Label, "Calibration").color(face.ink_2))
        .id_salt("bench-calibration")
        .show(ui, |ui| {
            for (range, calibration) in ranges {
                let name = match range {
                    CalibrationRange::Low => "Low range",
                    CalibrationRange::High => "High range",
                };
                let (points, failed) = match calibration {
                    EnergyCalibration::Calibrated(points) => (points, false),
                    EnergyCalibration::Failed(points) => (points, true),
                    _ => continue,
                };
                label(ui, name);
                if failed {
                    let words = if points.is_empty() {
                        "Not calibrated: the last calibration failed before its first point, or \
                         none ran."
                    } else {
                        "The last calibration failed after these points."
                    };
                    ui.add(
                        egui::Label::new(text(Role::Body, words).color(face.attention_ink)).wrap(),
                    );
                }
                egui::Grid::new(("bench-calibration", *range as u8))
                    .num_columns(2)
                    .spacing(vec2(space::M, 0.0))
                    .show(ui, |ui| {
                        for point in points {
                            ui.label(
                                text(Role::Figures, format!("code {}", point.code)).color(face.ink),
                            );
                            ui.label(
                                text(
                                    Role::Figures,
                                    si(f64::from(point.current_nanoamps) * 1e-9, "A"),
                                )
                                .color(face.ink),
                            );
                            ui.end_row();
                        }
                    });
            }
        });
}

/// Who a unit is, for Bench: its serial, or what is at its port, as the Units view names it.
fn who(unit: &Unit) -> String {
    let at = unit.device.location.as_deref().unwrap_or("?");
    match (&unit.state, unit.serial()) {
        (State::Bootloader, _) => format!("LPC55S69 bootloader at {at}"),
        (State::MiniBootloader, _) => format!("MCU-Link mini bootloader at {at}"),
        (_, Some(serial)) => serial.to_owned(),
        (_, None) => format!("the probe at {at}"),
    }
}

/// A unit's board and what it runs: "MCU-Link Pro, Verge 26ea505".
fn what(unit: &Unit) -> String {
    let what: Vec<String> = board_label(unit)
        .into_iter()
        .chain([firmware_label(unit)])
        .collect();
    what.join(", ")
}

/// A unit as the open unit list shows it: who it is, its board and what it runs.
fn entry(unit: &Unit) -> String {
    format!("{} · {}", who(unit), what(unit))
}

/// Why Bench can do nothing with `unit`, and whether an update under Units changes that. Every
/// board Bench takes has DIO pins, so a unit without them is refused for that.
fn refusal(unit: &Unit) -> Option<(String, bool)> {
    let error = pro::validate(unit, pro::Feature::Dio).err()?;
    if pro::validate(unit, pro::Feature::Energy).is_ok() {
        return None;
    }
    let name = sentence_case(&who(unit));
    Some(match &unit.state {
        State::Bootloader => (
            format!("{name} is a probe in ISP mode. Bench needs it running Verge."),
            true,
        ),
        State::MiniBootloader => (
            format!("{name} is an MCU-Link mini in ISP mode, which Bench does not support."),
            false,
        ),
        State::SwdJumper {
            firmware: Jumpered::Ours,
        } => (
            format!(
                "{name} runs Verge with its SWD jumper fitted. Bench reaches a probe only without \
                 it: unplug the probe, take the jumper off and plug it back in."
            ),
            false,
        ),
        State::Probe { .. } | State::SwdJumper { .. } | State::JLink if unit.verge().is_none() => (
            format!(
                "{name} runs {}, not Verge. Bench needs Verge.",
                firmware_label(unit)
            ),
            true,
        ),
        _ => (sentence(&error.to_string()), false),
    })
}

fn place(cursors: &mut Cursors, selection: Range<i64>) {
    cursors.place_a_at(selection.start);
    cursors.place_b_at(selection.end);
}

/// A view that follows the recording's end, `span` ticks wide.
fn following(span: i64) -> ViewState {
    let mut state = ViewState::default();
    state.window = Window::Follow { span };
    state
}

/// Where the finished recording at `path` starts and ends.
fn extent_of(path: &Path) -> Option<Range<i64>> {
    let file = std::fs::File::open(path).ok()?;
    Recording::open(Arc::new(file), Cache::new(1 << 20))
        .ok()?
        .extent()
}

/// The ticks a window spans.
fn span(window: &Window) -> i64 {
    match window {
        Window::Follow { span } => *span,
        Window::At(at) => at.end - at.start,
    }
}

/// Writes a compacted copy of the recording at `path` beside it while `viewer` reads the
/// original, then lets the view go of the file for the rename and opens it again.
fn compact_beside(path: &Path, viewer: Option<&Viewer>) -> anyhow::Result<()> {
    compact_then(path, viewer, || {})
}

/// [`compact_beside`], calling `at_rename` just before the rename, as a test checks that nothing
/// holds the file there.
fn compact_then(
    path: &Path,
    viewer: Option<&Viewer>,
    at_rename: impl FnOnce(),
) -> anyhow::Result<()> {
    let copy = recordings::compacted(path)?;
    if let Some(viewer) = viewer {
        viewer.release();
    }
    at_rename();
    let persisted = copy.persist();
    // The original where the rename failed: the view reads one or the other.
    if let Some(viewer) = viewer {
        viewer.reopen()?;
    }
    Ok(persisted?)
}

/// Exports the pairs over `interval`, the whole recording without one, to a CSV or a sigrok
/// session at `destination`.
pub(crate) fn export(
    path: &Path,
    destination: &Path,
    csv: bool,
    interval: Option<Range<i64>>,
) -> anyhow::Result<()> {
    let bytes: Arc<dyn escapement_tickwave_egui::view::Bytes> =
        Arc::new(std::fs::File::open(path)?);
    let recording = Recording::open(bytes, escapement_tickwave_egui::view::Cache::new(64 << 20))?;
    let interval = interval.or_else(|| recording.extent()).unwrap_or(0..0);
    recordings::export(
        &recording,
        destination,
        csv,
        interval,
        &AtomicBool::new(false),
    )?;
    Ok(())
}

/// tickwave's palette in the window's face, the trace in Verge's colour whichever one the recording
/// stores.
fn palette(face: &style::Face) -> Palette {
    let mut p = Palette::from(face);
    p.trace = Some(face.series_verge);
    p
}

/// The left panel's width, the Units view's.
const SIDE: f32 = 300.0;

/// A marker's time in seconds, to the microsecond, without trailing zeros: "1.4 s".
fn marker_time(seconds: f64) -> String {
    let digits = format!("{seconds:.6}");
    format!("{} s", digits.trim_end_matches('0').trim_end_matches('.'))
}

/// `value` in `unit`, with the SI prefix that leaves one to three digits before the point.
fn si(value: f64, unit: &str) -> String {
    const PREFIXES: [(f64, &str); 6] = [
        (1e3, "k"),
        (1.0, ""),
        (1e-3, "m"),
        (1e-6, "µ"),
        (1e-9, "n"),
        (1e-12, "p"),
    ];
    let size = value.abs();
    let (scale, prefix) = PREFIXES
        .into_iter()
        .find(|(scale, _)| size >= *scale)
        .unwrap_or(PREFIXES[PREFIXES.len() - 1]);
    if size == 0.0 {
        return format!("0 {unit}");
    }
    let scaled = value / scale;
    let decimals = if scaled.abs() >= 100.0 {
        1
    } else if scaled.abs() >= 10.0 {
        2
    } else {
        3
    };
    format!("{scaled:.decimals$} {prefix}{unit}")
}

/// One column of readings: an interval's statistics, by the channels the readings take.
struct Reading<'a> {
    interval: &'a Range<i64>,
    rate: f64,
    timebase: escapement_tickwave_egui::view::format::model::Ratio,
    current: Option<&'a ChannelStatistics>,
    voltage: Option<&'a ChannelStatistics>,
    power: Option<&'a ChannelStatistics>,
}
impl<'a> Reading<'a> {
    fn new(statistics: &'a Statistics, channels: &Channels) -> Self {
        let of = |c: Option<usize>| c.and_then(|c| statistics.channels.get(c)?.as_ref());
        Self {
            interval: &statistics.interval,
            rate: channels.rate,
            timebase: channels.timebase,
            current: of(channels.i),
            voltage: of(channels.v),
            power: of(channels.p),
        }
    }
}

/// A reading's figure, from one column of statistics.
type Value = fn(&Reading) -> String;

/// The measurement rows: a name, and the value from one column's statistics.
const READINGS: [(&str, Value); 9] = [
    ("duration", |r| {
        si((r.interval.end - r.interval.start) as f64 / r.rate, "s")
    }),
    ("samples", |r| {
        r.current.map_or("…".into(), |c| c.samples.to_string())
    }),
    ("min", |r| {
        r.current
            .and_then(|c| c.min)
            .map_or("…".into(), |a| si(a, "A"))
    }),
    ("mean", |r| {
        r.current
            .and_then(ChannelStatistics::mean)
            .map_or("…".into(), |a| si(a, "A"))
    }),
    ("peak", |r| {
        r.current
            .and_then(|c| c.max)
            .map_or("…".into(), |a| si(a, "A"))
    }),
    ("voltage", |r| {
        r.voltage
            .and_then(ChannelStatistics::mean)
            .map_or("…".into(), |v| si(v, "V"))
    }),
    ("power", |r| {
        r.power
            .and_then(ChannelStatistics::mean)
            .map_or("…".into(), |w| si(w, "W"))
    }),
    ("charge", |r| {
        r.current
            .map_or("…".into(), |c| si(c.integral(r.timebase), "C"))
    }),
    ("energy", |r| {
        r.power
            .map_or("…".into(), |p| si(p.integral(r.timebase), "J"))
    }),
];

/// A figure's name, and what gives it.
type Named<T> = (&'static str, fn(&T) -> String);

/// How the board sleeps and wakes.
const RHYTHM: [Named<Cycle>; 7] = [
    ("Asleep", |c| si(c.asleep_amps, "A")),
    ("Awake", |c| si(c.awake_amps(), "A")),
    ("Wake-ups", |c| c.wake_ups.to_string()),
    ("Every", |c| {
        c.every.map_or("–".into(), |every| si(every, "s"))
    }),
    ("Awake for", |c| si(c.awake, "s")),
    ("Charge each", |c| si(c.coulombs, "C")),
    ("Longest", |c| si(c.longest, "s")),
];

/// The mean now over the one compared with, in words.
fn change(ratio: f64) -> String {
    if !ratio.is_finite() || ratio <= 0.0 {
        return String::new();
    }
    let percent = (ratio - 1.0) * 100.0;
    if percent.abs() < 0.05 {
        "Mean now the same".into()
    } else if ratio >= 2.0 {
        format!("Mean now {ratio:.1} times as much")
    } else if percent > 0.0 {
        format!("Mean now {percent:.1} % higher")
    } else {
        format!("Mean now {:.1} % lower", -percent)
    }
}

/// The range that read some samples and the jumpers' setting.
fn how(read_on: Option<ReadOn>, channels: &Channels) -> String {
    let setting = channels.setting.map(|ma| format!("{ma} mA setting"));
    read_on
        .map(|read| read.word().to_owned())
        .into_iter()
        .chain(setting)
        .collect::<Vec<_>>()
        .join(", ")
}

/// How long a battery of `mah` lasts at `amps`, in the unit that suits it.
fn battery_life(mah: f64, amps: f64) -> String {
    if amps <= 0.0 {
        return "–".into();
    }
    let hours = mah * 1e-3 / amps;
    let (value, unit) = match hours {
        h if h < 48.0 => (h, "hours"),
        h if h < 24.0 * 730.0 => (h / 24.0, "days"),
        h => (h / (24.0 * 365.25), "years"),
    };
    if value < 100.0 {
        format!("{value:.1} {unit}")
    } else {
        format!("{value:.0} {unit}")
    }
}

#[cfg(test)]
pub(crate) use tests::write_for_pictures;

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use escapement_verge_probe::stream::{
        DioHeader, DioLost, Edge, Edges, End, EndReason, Header, Marker, Markers, Message, Pair,
        Pairs,
    };
    use escapement_verge_probe::tickwave::{Context, FileWriter};

    /// `count` pairs at `rate`, each pair's current code from `code` (65535 is 350 mA), DIO3 high
    /// while the code is over 1000 where `dio`, and `markers` after the pairs, the first message
    /// of them reporting a loss.
    fn messages(
        rate: u32,
        count: u32,
        code: impl Fn(u32) -> u16,
        dio: bool,
        markers: &[Marker],
    ) -> Vec<Message> {
        let header: Header = serde_json::from_value(serde_json::json!({"clock_hz":rate,"period":1,"setting_ma":350,"full_scale_mv":3300,"first_sequence":0,"previous_low":true,
            "low":[{"code":0,"current_nanoamps":0},{"code":65535,"current_nanoamps":350000000}],"high":[],"dio_mask":if dio {15} else {0},"dio_levels":if code(0)>1000 {8} else {0},"edge_resolution_ns":11})).unwrap();
        let period = 1_000_000_000 / u64::from(rate);
        let mut out = vec![Message::Header(header)];
        let mut levels = if code(0) > 1000 { 8 } else { 0 };
        for first in (0..count).step_by(99) {
            let range = first..(first + 99).min(count);
            let pairs = range
                .clone()
                .map(|i| Pair {
                    voltage_code: 32768,
                    current_code: code(i),
                    low: true,
                    under_range: false,
                })
                .collect();
            out.push(Message::Pairs(Pairs::new(
                0,
                first,
                u64::from(first) * period,
                pairs,
            )));
            if dio {
                let mut edges = Vec::new();
                for i in range {
                    let now = if code(i) > 1000 { 8 } else { 0 };
                    if now != levels {
                        edges.push(Edge {
                            time_ns: u64::from(i) * period,
                            levels: now,
                        });
                        levels = now;
                    }
                }
                if !edges.is_empty() {
                    out.push(Message::Edges(Edges::new(0, edges)));
                }
            }
        }
        for (k, chunk) in markers.chunks(11).enumerate() {
            let flags = if k == 0 { Markers::LOST } else { 0 };
            out.push(Message::Markers(Markers::new(flags, chunk.to_vec())));
        }
        out.push(Message::End(End {
            reason: EndReason::Stopped,
            last_sequence: count - 1,
            time_ns: None,
        }));
        out
    }
    fn write(path: &Path, messages: &[Message]) {
        let mut writer = FileWriter::create(path, Context::default()).unwrap();
        for message in messages {
            writer.ingest(message).unwrap();
        }
        writer.finish().unwrap();
    }

    /// Writes the recordings the pictures open: at `pairs`, 20 s at 1,000 pairs a second with DIO3
    /// following the pulses, `markers`, and half a second of pairs lost at 12 s; at `dio_only`,
    /// 2.1 s of DIO edges alone.
    pub(crate) fn write_for_pictures(pairs: &Path, dio_only: &Path, markers: &[Marker]) {
        let mut stream = messages(1000, 20_000, pulses, true, markers);
        stream.retain(|message| {
            !matches!(message, Message::Pairs(p) if (12_000..12_500).contains(&p.first_sequence))
        });
        write(pairs, &stream);
        write(dio_only, &dio_edges());
    }

    /// 2.1 s of DIO edges alone, as `verge dio record` writes: DIO3 toggling every 50 ms.
    fn dio_edges() -> Vec<Message> {
        let header: DioHeader = serde_json::from_value(serde_json::json!({
            "clock_hz": 150_000_000u64, "dio_mask": 15, "dio_levels": 0, "edge_resolution_ns": 7
        }))
        .unwrap();
        let mut stream = vec![Message::DioHeader(header)];
        for k in 1..=40u64 {
            stream.push(Message::Edges(Edges::new(
                0,
                vec![Edge {
                    time_ns: k * 50_000_000,
                    levels: if k % 2 == 1 { 8 } else { 0 },
                }],
            )));
        }
        stream.push(Message::End(End {
            reason: EndReason::Stopped,
            last_sequence: 0,
            time_ns: Some(2_100_000_000),
        }));
        stream
    }
    /// 20 s at 1,000 pairs a second, with a 30 ms pulse each second.
    fn pulses(i: u32) -> u16 {
        if i % 1000 < 30 { 3000 } else { 350 }
    }
    fn harness(bench: Bench) -> Harness<'static, Bench> {
        Harness::builder()
            .with_size(egui::vec2(1080.0, 700.0))
            .with_step_dt(1.0 / 60.0)
            .with_context_setup(crate::style::install)
            .build_ui_state(
                |ui, b: &mut Bench| {
                    b.show(ui, &[], &mut None, &mut crate::worker::Manual::default())
                },
                bench,
            )
    }
    /// The panel with a picked simulated Pro, as in use: its statuses stand from frame to frame.
    type Rig = (Bench, Vec<Unit>, Option<String>, crate::worker::Manual);
    fn rig(mut bench: Bench) -> (Harness<'static, Rig>, String) {
        let unit = escapement_verge_probe::detect(
            &escapement_verge_probe::sim::SimBus::scenario("ours-pro-energy").unwrap(),
        )
        .unwrap()
        .remove(0);
        let instance = unit.device.instance.clone();
        bench.connection = Some(instance.clone());
        let h = Harness::builder()
            .with_size(egui::vec2(1080.0, 700.0))
            .with_step_dt(1.0 / 60.0)
            .with_context_setup(crate::style::install)
            .build_ui_state(
                |ui, (bench, units, selected, backend): &mut Rig| {
                    bench.show(ui, units, selected, backend);
                },
                (
                    bench,
                    vec![unit],
                    Some(instance.clone()),
                    crate::worker::Manual::default(),
                ),
            );
        (h, instance)
    }
    /// What a harness holds the panel in.
    trait Panel {
        fn bench(&self) -> &Bench;
    }
    impl Panel for Bench {
        fn bench(&self) -> &Bench {
            self
        }
    }
    impl Panel for Rig {
        fn bench(&self) -> &Bench {
            &self.0
        }
    }
    /// Steps until `done`, failing after 2,000 frames.
    fn until<S: Panel>(h: &mut Harness<'_, S>, what: &str, done: impl Fn(&Bench) -> bool) {
        for _ in 0..2000 {
            h.step();
            if done(h.state().bench()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let b = h.state().bench();
        panic!(
            "{what}: notice {:?}, io {}, compactions {}, answer {}, busy {:?}, failure {:?}",
            b.notice,
            b.io.is_some(),
            b.compactions.len(),
            b.answer_now().is_some(),
            b.viewer.as_ref().map(|v| v.busy()),
            b.viewer.as_ref().and_then(|v| v.failure())
        );
    }
    /// Steps until the view has answered and asks for nothing more.
    fn settle<S: Panel>(h: &mut Harness<'_, S>) {
        until(h, "an answer", |b| {
            b.io.is_none()
                && b.viewer
                    .as_ref()
                    .is_some_and(|v| v.answer().is_some() && !v.busy())
        });
        h.step();
    }
    fn opened(dir: &Path, messages: &[Message]) -> Harness<'static, Bench> {
        let path = dir.join("captures").join("demo.tickwave");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        write(&path, messages);
        let mut bench = Bench::new(dir);
        bench.open(path);
        let mut h = harness(bench);
        settle(&mut h);
        h
    }
    fn click(h: &mut Harness<'_, Bench>, label: &str) {
        // A press by position lands only on what the panel has scrolled into view.
        h.get_by_label(label).click_accesskit();
        h.step();
    }
    fn seconds(h: &Harness<'_, Bench>, s: f64) -> i64 {
        h.state().channels.as_ref().unwrap().ticks(s)
    }
    /// Where the last frame drew `words`, if it did.
    fn drawn(h: &Harness<'_, Bench>, words: &str) -> Option<egui::Rect> {
        fn find(shape: &egui::Shape, words: &str) -> Option<egui::Rect> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == words => {
                    Some(egui::Rect::from_min_size(t.pos, t.galley.size()))
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, words)),
                _ => None,
            }
        }
        h.output().shapes.iter().find_map(|c| find(&c.shape, words))
    }
    /// Turns the wheel up over `at`, and lets the graph take it.
    fn wheel(h: &mut Harness<'_, Bench>, at: egui::Pos2) {
        h.event(egui::Event::PointerMoved(at));
        h.step();
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, 60.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(30);
    }
    /// Three markers, at 2, 4 and 6 s.
    fn three_markers() -> Vec<Marker> {
        (0..3)
            .map(|n| Marker {
                time_ns: 2_000_000_000 * (u64::from(n) + 1),
                number: 40 + n,
                label: format!("step {n}").into_bytes(),
            })
            .collect()
    }

    #[test]
    fn a_recording_opens_whole_with_its_readings() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), &messages(1000, 20_000, pulses, false, &[]));
        let answer = h.state().answer().unwrap();
        assert_eq!(Some(&answer.window), answer.extent.as_ref());
        let i = h.state().channels.as_ref().unwrap().i.unwrap();
        let window = answer.statistics[0].channels[i].as_ref().unwrap();
        assert_eq!(window.samples, 20_000);
        h.step();
        assert_eq!(row(&h, "Samples"), ["20000"]);
        // The figures the readings take from: amps, and a charge that is their integral.
        let mean = window.mean().unwrap();
        assert!(mean > 0.0018 && mean < 0.0025, "{mean}");
        assert!(
            h.query_by_label(&si(
                window.integral(h.state().channels.as_ref().unwrap().timebase),
                "C"
            ))
            .is_some()
        );
    }

    /// The lane of markers takes no room over a recording that has none.
    #[test]
    fn a_recording_without_markers_has_no_lane_for_them() {
        let trace = |markers: &[Marker]| {
            let dir = tempfile::tempdir().unwrap();
            let h = opened(dir.path(), &messages(1000, 20_000, pulses, false, markers));
            drawn(&h, "16\u{a0}mA").unwrap().top()
        };
        assert!(trace(&[]) < trace(&three_markers()));
    }

    /// With a Pro connected, a recording's main figures are in view without scrolling the panel.
    #[test]
    fn the_main_figures_are_in_view_beside_a_pros_controls() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("captures").join("demo.tickwave");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        write(&path, &messages(1000, 20_000, pulses, false, &[]));
        let mut bench = Bench::new(dir.path());
        bench.open(path.clone());
        let (mut h, instance) = rig(bench);
        h.state_mut()
            .0
            .receive(recording_status(&instance, &path, None));
        settle(&mut h);
        h.step();
        for name in ["Window  ", "Mean  ", "Peak  ", "Energy  "] {
            let figure = h.get_by_label_contains(name).rect();
            assert!(figure.left() > SIDE && figure.bottom() < 200.0, "{name}");
        }
    }

    /// Lets the panel find the open recording's wake-ups.
    fn measured(h: &mut Harness<'_, Bench>) {
        until(h, "the wake-ups", |b| {
            b.whole.as_ref().is_some_and(|w| w.wake_ups.is_some())
        });
        h.step();
    }
    /// What the panel says in the row `name`, a column each.
    fn row(h: &Harness<'_, Bench>, name: &str) -> Vec<String> {
        let line = h.get_by_label(name).rect();
        let mut cells: Vec<(f32, String)> = h
            .query_all_by(|node| node.role() == egui::accesskit::Role::Label)
            .filter_map(|node| {
                let at = node.rect();
                let beside = at.left() > line.right()
                    && at.right() < SIDE
                    && (at.center().y - line.center().y).abs() < 3.0;
                let node = node.accesskit_node();
                beside.then(|| Some((at.left(), node.value().or(node.label())?)))?
            })
            .collect();
        cells.sort_by(|a, b| a.0.total_cmp(&b.0));
        cells.into_iter().map(|(_, words)| words).collect()
    }
    /// 30 ms at 16.017 mA every second, and at 101.8 µA in between.
    fn node(i: u32) -> u16 {
        if i % 1000 < 30 { 3000 } else { 20 }
    }

    /// Neither where a recording stops nor which wake-ups are selected changes how long a battery
    /// lasts: the averages are over whole periods.
    #[test]
    fn a_batterys_life_does_not_hang_on_where_a_recording_stops() {
        let dir = tempfile::tempdir().unwrap();
        // Right after a 21st wake-up: its plain average is 4 % over the board's.
        let mut h = opened(dir.path(), &messages(1000, 20_100, node, false, &[]));
        measured(&mut h);
        assert_eq!(row(&h, "Battery life"), ["15.8 days"]);
        assert_eq!(row(&h, "Wake-ups"), ["20"]);
        // Three wake-ups and the two periods between them.
        let part = seconds(&h, 11.95)..seconds(&h, 14.05);
        h.state_mut().select(part);
        until(&mut h, "the selection's answer", |b| {
            b.selection_statistics().is_some()
        });
        h.step();
        assert_eq!(row(&h, "Battery life"), ["15.8 days", "15.8 days"]);
        // Compared with one that stopped on time, it draws the same.
        click(&mut h, "Compare");
        let even = dir.path().join("captures").join("even.tickwave");
        write(&even, &messages(1000, 20_000, node, false, &[]));
        h.state_mut().open(even);
        settle(&mut h);
        measured(&mut h);
        assert!(h.query_by_label("Mean now the same").is_some());
    }

    /// A flat 0 A may be a board asleep, or one that nothing feeds.
    #[test]
    fn a_recording_that_read_no_voltage_says_so() {
        const FED: &str = "Nothing fed your board";
        let dir = tempfile::tempdir().unwrap();
        let mut stream = messages(1000, 2_000, |_| 0, false, &[]);
        let h = opened(dir.path(), &stream);
        assert!(h.query_by_label_contains(FED).is_none());
        for message in &mut stream {
            if let Message::Pairs(pairs) = message {
                for pair in &mut pairs.pairs {
                    pair.voltage_code = 0;
                }
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), &stream);
        measured(&mut h);
        h.get_by_label_contains(FED);
    }

    /// How the board sleeps and wakes, and how long a battery lasts, come from the whole
    /// recording, whatever the graph shows. A part has its own only if the board woke twice in it.
    #[test]
    fn a_boards_rhythm_is_the_whole_recordings() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), &messages(1000, 20_000, node, false, &[]));
        measured(&mut h);
        // The recording starts in a wake-up, which can't be told from its middle.
        let whole = [
            ("Asleep", "101.8 µA"),
            ("Awake", "16.02 mA"),
            ("Wake-ups", "19"),
            ("Every", "1.000 s"),
            ("Awake for", "30.00 ms"),
            ("Charge each", "480.5 µC"),
            ("Longest", "30.00 ms"),
            ("Battery life", "15.8 days"),
        ];
        for (name, words) in whole {
            assert_eq!(row(&h, name), [words], "{name}");
        }
        h.state_mut().battery = 1000.0;
        h.step();
        assert_eq!(row(&h, "Battery life"), ["71.9 days"]);
        h.state_mut().battery = 220.0;

        let select = |h: &mut Harness<'_, Bench>, from: f64, to: f64| {
            let part = seconds(h, from)..seconds(h, to);
            h.state_mut().select(part);
            until(h, "the selection's answer", |b| {
                b.selection_statistics().is_some()
            });
            h.step();
        };
        // Asleep all the while, then with one wake-up: the selection has the lower table alone.
        let tables = |h: &Harness<'_, Bench>| h.query_all_by_label("Selection").count();
        for (from, to) in [(12.1, 12.9), (12.5, 13.5)] {
            select(&mut h, from, to);
            assert_eq!(tables(&h), 1, "from {from} s");
            for (name, words) in whole {
                assert_eq!(row(&h, name), [words], "{name} from {from} s");
            }
        }
        // With three.
        select(&mut h, 12.5, 15.5);
        assert_eq!(tables(&h), 2);
        assert_eq!(row(&h, "Wake-ups"), ["19", "3"]);
        assert_eq!(row(&h, "Awake for"), ["30.00 ms", "30.00 ms"]);
        assert_eq!(row(&h, "Battery life"), ["15.8 days", "15.8 days"]);

        h.state_mut().cursors.clear();
        h.state_mut().state.window = Window::At(seconds(&h, 12.1)..seconds(&h, 12.9));
        until(&mut h, "the smaller window's answer", |b| {
            b.answer_now().is_some_and(|a| a.statistics.len() == 1)
        });
        h.step();
        assert_eq!(row(&h, "Battery life"), ["15.8 days"]);
    }

    #[test]
    fn a_batterys_life_takes_the_unit_that_suits_it() {
        for (mah, amps, words) in [
            (220.0, 517.7e-6, "17.7 days"),
            (220.0, 0.022, "10.0 hours"),
            (220.0, 1e-6, "25.1 years"),
            (1000.0, 1e-4, "417 days"),
            (220.0, 0.0, "–"),
        ] {
            assert_eq!(battery_life(mah, amps), words);
        }
    }

    /// A recording under way is read as it grows, in parts that end anywhere in a sample.
    #[test]
    fn a_recordings_parts_add_up_to_the_whole() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), &messages(1000, 20_000, node, false, &[]));
        measured(&mut h);
        let b = h.state();
        let channels = b.channels.as_ref().unwrap();
        let traces = Traces {
            i: channels.i.unwrap(),
            v: channels.v,
            p: channels.p,
            low: None,
        };
        let sample = channels.ticks(1e-3);
        let read = |most: i64| {
            let mut whole = Whole::default();
            b.viewer.as_ref().unwrap().recording(|r| {
                while whole
                    .add(r, traces, most, &AtomicBool::new(false))
                    .is_some()
                {}
            });
            whole
        };
        let (at_once, parts) = (read(i64::MAX), read(sample * 777 + sample / 3 + 1));
        assert_eq!(at_once.ticks, parts.ticks);
        assert_eq!(at_once.peak, parts.peak);
        let figures = |w: &Whole| [w.measured, w.coulombs, w.joules, w.volt_seconds];
        for (want, got) in figures(&at_once).into_iter().zip(figures(&parts)) {
            assert!(
                want > 0.0 && (got / want - 1.0).abs() < 1e-9,
                "{got} for {want}"
            );
        }
        assert!((at_once.mean().unwrap() / 579.3e-6 - 1.0).abs() < 1e-3);
    }

    /// What Compare keeps is not filled in later, so it can't be pressed before all of it is known.
    #[test]
    fn compare_waits_for_the_wake_ups() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), &messages(1000, 20_000, node, false, &[]));
        measured(&mut h);
        let found = h.state_mut().whole.as_mut().unwrap().wake_ups.take();
        h.step();
        click(&mut h, "Compare");
        assert!(h.state().compared.is_none());
        h.state_mut().whole.as_mut().unwrap().wake_ups = found;
        h.step();
        click(&mut h, "Compare");
        assert!(h.state().compared.is_some());
    }

    /// Figures kept from one recording stand over the graph of the next, with what changed. Both
    /// are of whole recordings, whatever is selected.
    #[test]
    fn compare_sets_whole_recordings_against_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), &messages(1000, 20_000, node, false, &[]));
        // Awake for two thirds as long.
        let shorter = |i: u32| if i % 1000 < 20 { 3000 } else { 20 };
        let after = dir.path().join("captures").join("after.tickwave");
        write(&after, &messages(1000, 5_000, shorter, false, &[]));
        measured(&mut h);
        click(&mut h, "Compare");
        h.step();
        assert!(h.query_by_label("Recording  20.00 s").is_some());
        assert!(h.query_by_label("Compared  20.00 s").is_some());
        assert!(h.query_by_label("Mean now the same").is_some());

        h.state_mut().open(after);
        settle(&mut h);
        measured(&mut h);
        assert!(h.query_by_label("Recording  5.000 s").is_some());
        assert!(h.query_by_label("Compared  20.00 s").is_some());
        assert!(h.query_by_label("Mean now 27.5 % lower").is_some());
        assert_eq!(row(&h, "Awake for"), ["20.00 ms", "30.00 ms"]);
        assert_eq!(row(&h, "Battery life"), ["21.8 days", "15.8 days"]);
        let about = &h.state().compared.as_ref().unwrap().figures.about;
        assert_eq!(about, "demo.tickwave. 3.300 V. Low range, 350 mA setting");

        // A stretch of sleep is no answer to a whole recording.
        let asleep = seconds(&h, 1.1)..seconds(&h, 1.9);
        h.state_mut().select(asleep);
        until(&mut h, "the selection's answer", |b| {
            b.selection_statistics().is_some()
        });
        h.step();
        assert!(h.query_by_label("Selection  800.0 ms").is_some());
        assert!(h.query_by_label("Mean now 27.5 % lower").is_some());

        click(&mut h, "Compare");
        h.step();
        assert!(h.query_by_label_contains("Compared").is_none());
    }

    #[test]
    fn a_change_reads_as_a_share_or_a_multiple() {
        for (ratio, words) in [
            (0.5, "Mean now 50.0 % lower"),
            (1.1, "Mean now 10.0 % higher"),
            (1.0001, "Mean now the same"),
            (3.0, "Mean now 3.0 times as much"),
            (f64::INFINITY, ""),
        ] {
            assert_eq!(change(ratio), words);
        }
    }

    /// Lost DIO changes say when, one from the recording's start among them.
    #[test]
    fn lost_dio_changes_say_when_and_for_how_long() {
        const MS: u64 = 1_000_000;
        for (lost, words) in [
            (vec![(0, 12)], "DIO changes lost in the first 12.00 ms"),
            (vec![(3200, 3245)], "DIO changes lost for 45.00 ms at 3.2 s"),
            (
                vec![(0, 12), (3200, 3245)],
                "DIO changes lost twice, 57.00 ms in all, the first at 0 s",
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let mut all = messages(1000, 5_000, |_| 500, true, &[]);
            for (k, &(from, to)) in lost.iter().enumerate() {
                all.insert(
                    1 + k,
                    Message::DioLost(DioLost {
                        from_ns: from * MS,
                        to_ns: to * MS,
                        levels: 0,
                    }),
                );
            }
            let mut h = opened(dir.path(), &all);
            h.step();
            assert!(h.query_by_label(words).is_some(), "{words}");
        }
    }

    /// The line over the graph reads the selection, with the range that read it.
    #[test]
    fn the_line_over_the_graph_names_the_range_a_selection_was_read_on() {
        let dir = tempfile::tempdir().unwrap();
        let mut stream = messages(1000, 20_000, pulses, false, &[]);
        // The high range from 12 to 17 s, the first half second of it lost, and the low range
        // around it.
        stream.retain(|message| {
            !matches!(message, Message::Pairs(p) if (12_000..12_500).contains(&p.first_sequence))
        });
        for message in &mut stream {
            if let Message::Pairs(pairs) = message
                && (12_000..17_000).contains(&pairs.first_sequence)
            {
                for pair in &mut pairs.pairs {
                    pair.low = false;
                }
            }
        }
        let mut h = opened(dir.path(), &stream);
        h.step();
        assert!(h.query_by_label("Both ranges, 350 mA setting").is_some());
        for (from, to, words) in [
            (5.0, 6.0, "Low range, 350 mA setting"),
            (15.0, 16.0, "High range, 350 mA setting"),
            // One switch, inside the lost time, and then one there and one back.
            (11.0, 13.0, "Both ranges, 350 mA setting"),
            (14.0, 19.0, "Both ranges, 350 mA setting"),
            (10.0, 18.0, "Both ranges, 350 mA setting"),
        ] {
            let selection = seconds(&h, from)..seconds(&h, to);
            h.state_mut().select(selection);
            until(&mut h, "the selection's answer", |b| {
                b.selection_statistics().is_some()
            });
            h.step();
            assert!(h.query_by_label(words).is_some(), "{from} s to {to} s");
            let line = format!("Selection  {}", si(to - from, "s"));
            assert!(h.query_by_label(&line).is_some(), "{line}");
        }
    }

    /// A window that runs past the recording's end counts the time past it as unmeasured, so the
    /// duration and the unmeasured time cover the same interval.
    #[test]
    fn time_outside_the_recording_reads_as_unmeasured() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), &messages(1000, 20_000, pulses, false, &[]));
        let window = seconds(&h, 17.0)..seconds(&h, 27.0);
        h.state_mut().state.window = Window::At(window.clone());
        until(&mut h, "the window's answer", |b| {
            b.answer_now()
                .is_some_and(|a| a.statistics.first().is_some_and(|s| s.interval == window))
        });
        h.step();
        assert!(h.query_by_label("3000").is_some(), "the samples reading");
        assert!(h.query_by_label("10.00 s").is_some(), "the duration");
        assert!(h.query_by_label("7.000 s").is_some(), "the time unmeasured");
    }

    #[test]
    fn a_selection_reads_its_own_statistics_and_clears() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), &messages(1000, 20_000, pulses, false, &[]));
        let selection = seconds(&h, 12.0)..seconds(&h, 14.0);
        h.state_mut().select(selection.clone());
        until(&mut h, "the selection's answer", |b| {
            b.selection_statistics().is_some()
        });
        let i = h.state().channels.as_ref().unwrap().i.unwrap();
        let statistics = h.state().selection_statistics().unwrap();
        assert_eq!(statistics.channels[i].as_ref().unwrap().samples, 2000);
        h.step();
        assert_eq!(row(&h, "Samples"), ["20000", "2000"]);
        click(&mut h, "Zoom to selection");
        assert_eq!(h.state().state.window, Window::At(selection));
        click(&mut h, "Clear");
        assert_eq!(h.state().selection(), None);
    }

    /// Presses at `from`, drags to `to` and lets go, with `modifiers` held.
    fn drag(
        h: &mut Harness<'_, Bench>,
        from: egui::Pos2,
        to: egui::Pos2,
        modifiers: egui::Modifiers,
    ) {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        h.event_modifiers(egui::Event::PointerMoved(from), modifiers);
        h.step();
        h.event_modifiers(button(from, true), modifiers);
        h.step();
        for part in 1..=4 {
            let at = from.lerp(to, part as f32 / 4.0);
            h.event_modifiers(egui::Event::PointerMoved(at), modifiers);
            h.step();
        }
        h.event_modifiers(button(to, false), modifiers);
        h.step();
        h.step();
    }

    /// A drag selects with Shift, or with Select on, and pans otherwise. Either end can be moved
    /// afterwards, and a click leaves both alone.
    #[test]
    fn a_drag_selects_and_an_end_can_be_moved() {
        const NONE: egui::Modifiers = egui::Modifiers::NONE;
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), &messages(1000, 20_000, pulses, false, &[]));
        let window = Window::At(seconds(&h, 5.0)..seconds(&h, 15.0));
        h.state_mut().state.window = window.clone();
        settle(&mut h);
        let shown = h.state().shown.as_ref().unwrap();
        let (plot, y) = (shown.plot.clone(), shown.ground.center().y);
        let width = plot.end - plot.start;
        let at = |s: f32| egui::pos2(plot.start + (s - 5.0) / 10.0 * width, y);
        // Within two points of where the pointer was.
        let near = |h: &Harness<'_, Bench>, from: f64, to: f64| {
            let part = h.state().selection().expect("a selection");
            let slack = seconds(h, 20.0 / f64::from(width));
            assert!((part.start - seconds(h, from)).abs() <= slack, "{part:?}");
            assert!((part.end - seconds(h, to)).abs() <= slack, "{part:?}");
        };

        drag(&mut h, at(8.0), at(7.0), NONE);
        assert_eq!(h.state().selection(), None, "it pans");
        assert_ne!(h.state().state.window, window);
        h.state_mut().state.window = window.clone();
        settle(&mut h);

        drag(&mut h, at(7.0), at(9.0), egui::Modifiers::SHIFT);
        near(&h, 7.0, 9.0);
        assert_eq!(h.state().state.window, window);
        until(&mut h, "the selection's answer", |b| {
            b.selection_statistics().is_some()
        });

        // Its end, taken by its line.
        drag(&mut h, at(9.0), at(12.0), NONE);
        near(&h, 7.0, 12.0);
        assert_eq!(h.state().state.window, window);
        until(&mut h, "the longer selection's answer", |b| {
            b.selection_statistics().is_some()
        });

        let kept = h.state().selection();
        drag(&mut h, at(8.0), at(8.0), NONE);
        assert_eq!(h.state().selection(), kept, "a click leaves it");

        click(&mut h, "Select");
        drag(&mut h, at(13.0), at(10.0), NONE);
        near(&h, 10.0, 13.0);
        assert_eq!(h.state().state.window, window);
    }

    /// Over a pin's row an end goes to the change next to it, so a pulse can be measured exactly.
    #[test]
    fn a_selections_end_snaps_to_a_pins_change() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), &messages(1000, 20_000, pulses, true, &[]));
        h.state_mut().state.window = Window::At(seconds(&h, 8.0)..seconds(&h, 10.0));
        settle(&mut h);
        let plot = h.state().shown.as_ref().unwrap().plot.clone();
        let y = drawn(&h, "DIO3").expect("the pin's name").center().y;
        let at = |s: f32| egui::pos2(plot.start + (s - 8.0) / 2.0 * (plot.end - plot.start), y);
        // The pulse from 9.000 to 9.030 s, with both ends put about a point beside it.
        drag(&mut h, at(8.997), at(9.033), egui::Modifiers::SHIFT);
        let pulse = seconds(&h, 9.0)..seconds(&h, 9.03);
        until(&mut h, "the pulse", |b| {
            b.selection() == Some(pulse.clone())
        });
    }

    /// The selection's figures while its recording is still written: one behind the end keeps
    /// them, one that reaches past the end counts on, and both stand once the file is finished.
    #[test]
    fn a_selection_counts_on_while_its_recording_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("captures").join("live.tickwave");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let all = messages(1000, 20_000, pulses, false, &[]);
        let (head, tail) = all.split_at(all.len() / 2);
        let mut writer = FileWriter::create(&path, Context::default()).unwrap();
        writer.ingest(&head[0]).unwrap();
        let (mut h, instance) = rig(Bench::new(dir.path()));
        h.state_mut()
            .0
            .receive(recording_status(&instance, &path, Some(writer.snapshots())));
        h.step();
        for message in &head[1..] {
            writer.ingest(message).unwrap();
            h.step();
        }
        let samples = |b: &Bench| {
            let i = b.channels.as_ref()?.i?;
            let statistics = b.selection_statistics()?;
            Some(statistics.channels[i].as_ref()?.samples)
        };
        // The writer publishes once a second, and only when it is called.
        let reach = |h: &mut Harness<'_, Rig>,
                     writer: &mut FileWriter,
                     what: &str,
                     done: &dyn Fn(&Bench) -> bool| {
            let late = Instant::now() + Duration::from_secs(20);
            while !done(&h.state().0) {
                assert!(Instant::now() < late, "{what}: {:?}", samples(&h.state().0));
                writer.flush().unwrap();
                h.step();
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let ticks = |h: &Harness<'_, Rig>, s: f64| h.state().0.channels.as_ref().unwrap().ticks(s);

        reach(&mut h, &mut writer, "the first half", &|b| {
            b.answer_now().is_some_and(|a| a.extent.is_some())
        });
        let behind = ticks(&h, 2.0)..ticks(&h, 4.0);
        h.state_mut().0.select(behind.clone());
        reach(&mut h, &mut writer, "behind the end", &|b| {
            samples(b) == Some(2000)
        });
        let first = h.state().0.selection_statistics();
        let past = ticks(&h, 5.0)..ticks(&h, 18.0);
        h.state_mut().0.select(past);
        reach(&mut h, &mut writer, "as far as the end", &|b| {
            samples(b).is_some_and(|n| (1..13_000).contains(&n))
        });
        for message in tail {
            writer.ingest(message).unwrap();
            h.step();
        }
        reach(&mut h, &mut writer, "all of it", &|b| {
            samples(b) == Some(13_000)
        });
        h.state_mut().0.select(behind.clone());
        reach(&mut h, &mut writer, "behind the end again", &|b| {
            samples(b) == Some(2000)
        });
        assert_eq!(h.state().0.selection_statistics(), first);

        assert!(writer.close().unwrap());
        h.state_mut()
            .0
            .receive(recording_status(&instance, &path, None));
        until(&mut h, "the compaction", |b| !b.busy());
        settle(&mut h);
        assert_eq!(h.state().0.selection(), Some(behind));
        until(&mut h, "the finished file's figures", |b| {
            samples(b) == Some(2000)
        });
    }

    #[test]
    fn fit_y_goes_off_at_the_range_drawn_and_back_on() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), &messages(1000, 20_000, pulses, false, &[]));
        let drawn = h.state().shown.as_ref().unwrap().y;
        click(&mut h, "Fit Y");
        assert_eq!(
            h.state().state.y,
            Y::Fixed {
                low: drawn.0,
                high: drawn.1
            }
        );
        click(&mut h, "Fit Y");
        assert_eq!(h.state().state.y, Y::Fit);
    }

    /// With Fit Y on, the wheel over the current's scale changes nothing: it would turn Fit Y off
    /// unasked. Off, it zooms the scale, and over the trace it zooms time either way.
    #[test]
    fn the_scale_takes_the_wheel_only_with_fit_y_off() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), &messages(1000, 20_000, pulses, false, &[]));
        assert!(h.state().shown.as_ref().unwrap().scales.is_empty());
        click(&mut h, "Fit Y");
        h.step();
        let scale = h.state().shown.as_ref().unwrap().scales[0];
        click(&mut h, "Fit Y");
        h.step();
        let window = h.state().window_width();
        wheel(&mut h, scale.center());
        assert_eq!(h.state().state.y, Y::Fit);
        assert_eq!(h.state().window_width(), window);
        click(&mut h, "Fit Y");
        h.step();
        let fixed = h.state().state.y;
        wheel(&mut h, scale.center());
        let zoomed = h.state().state.y;
        assert!(
            matches!(zoomed, Y::Fixed { .. }) && zoomed != fixed,
            "{zoomed:?}"
        );
        assert_eq!(h.state().window_width(), window);
        wheel(&mut h, scale.center() + vec2(300.0, 0.0));
        assert!(h.state().window_width() < window);
    }

    #[test]
    fn a_span_preset_follows_at_its_width_or_keeps_a_moved_windows_end() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), &messages(1000, 20_000, pulses, false, &[]));
        let whole = h.state().state.window.clone();
        h.state_mut().state.window = Window::Follow {
            span: seconds(&h, 10.0),
        };
        h.step();
        click(&mut h, "1s");
        assert_eq!(
            h.state().state.window,
            Window::Follow {
                span: seconds(&h, 1.0)
            }
        );
        let moved = seconds(&h, 5.0)..seconds(&h, 15.0);
        h.state_mut().state.window = Window::At(moved);
        h.step();
        click(&mut h, "1s");
        assert_eq!(
            h.state().state.window,
            Window::At(seconds(&h, 14.0)..seconds(&h, 15.0))
        );
        click(&mut h, "All");
        assert_eq!(h.state().state.window, whole);
    }

    /// The odd one out is what drains a battery, and one long wake-up in hundreds is a hair's
    /// width on the graph.
    #[test]
    fn the_longest_wake_up_is_a_press_away() {
        let dir = tempfile::tempdir().unwrap();
        let odd = |i: u32| {
            if (7000..7200).contains(&i) {
                3000
            } else {
                node(i)
            }
        };
        let mut h = opened(dir.path(), &messages(1000, 20_000, odd, false, &[]));
        measured(&mut h);
        assert_eq!(row(&h, "Longest"), ["200.0 ms"]);
        click(&mut h, "Show the longest, at 7.00 s");
        let part = seconds(&h, 7.0)..seconds(&h, 7.2);
        assert_eq!(h.state().selection(), Some(part));
        assert_eq!(
            h.state().state.window,
            Window::At(seconds(&h, 6.6)..seconds(&h, 7.6))
        );
    }

    #[test]
    fn each_quantity_draws_its_own_channel() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), &messages(1000, 20_000, pulses, false, &[]));
        // Up to 16 mA of current, against half of 3.3 V.
        assert!(h.state().shown.as_ref().unwrap().y.1 < 0.1);
        h.get_by_role_and_label(egui::Role::Button, "Voltage")
            .click();
        h.step();
        settle(&mut h);
        let y = h.state().shown.as_ref().unwrap().y;
        assert!(y.0 <= 1.65 && y.1 >= 1.65, "{y:?}");
    }

    #[test]
    fn the_markers_list_centres_one_and_selects_to_the_next() {
        let dir = tempfile::tempdir().unwrap();
        let markers = three_markers();
        let mut h = opened(dir.path(), &messages(1000, 20_000, pulses, false, &markers));
        h.step();
        assert!(h.query_by_label("3 received").is_some());
        assert!(
            h.query_by_label("1 marker-loss report. Some markers are missing.")
                .is_some()
        );
        let whole = h.state().state.window.clone();
        click(&mut h, "2 s · 40 · step 0");
        assert_eq!(h.state().state.window, whole, "it is in view");
        click(&mut h, "10s");
        click(&mut h, "2 s · 40 · step 0");
        let at = seconds(&h, 2.0);
        match &h.state().state.window {
            Window::At(w) => assert_eq!((w.start + w.end) / 2, at, "{w:?}"),
            other => panic!("{other:?}"),
        }
        until(&mut h, "the successor", |b| {
            b.answer_now()
                .is_some_and(|a| a.markers.successor.is_some())
        });
        click(&mut h, "Select to next marker");
        assert_eq!(h.state().selection(), Some(at..seconds(&h, 4.0)));
    }

    /// A marker picked in the graph's lane or in the list is the same pick: both centre it, keep
    /// the window's width, and select it in the other.
    #[test]
    fn a_marker_picked_in_the_lane_or_the_list_is_one_pick() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(
            dir.path(),
            &messages(1000, 20_000, pulses, false, &three_markers()),
        );
        click(&mut h, "10s");
        click(&mut h, "2 s · 40 · step 0");
        settle(&mut h);
        let first = h
            .state()
            .state
            .note
            .clone()
            .expect("the list's pick in the lane");
        let width = h.state().window_width();
        let label = drawn(&h, "41 step 1").expect("the lane draws the next marker");
        h.event(egui::Event::PointerMoved(label.center()));
        h.step();
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: label.center(),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            h.step();
        }
        let at = seconds(&h, 4.0);
        assert_eq!(h.state().marker_selected.map(|m| m.tick), Some(at));
        assert!(h.state().state.note.as_ref().is_some_and(|n| *n != first));
        assert_eq!(
            h.state().state.window,
            Window::At(at - width / 2..at - width / 2 + width)
        );
    }

    /// The lane over the graph comes with a live recording's first marker, and takes no room
    /// before it.
    #[test]
    fn a_live_recordings_first_marker_brings_the_lane() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("captures").join("live.tickwave");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let all = messages(1000, 7_000, pulses, false, &three_markers());
        let first = all
            .iter()
            .position(|m| matches!(m, Message::Markers(_)))
            .unwrap();
        let mut writer = FileWriter::create(&path, Context::default()).unwrap();
        writer.ingest(&all[0]).unwrap();
        let mut bench = Bench::new(dir.path());
        bench.connection = Some("unit".into());
        bench.receive(Status {
            instance: "unit".into(),
            connected: true,
            recording: true,
            path: Some(path),
            snapshots: Some(writer.snapshots()),
            ..Status::default()
        });
        let mut h = harness(bench);
        h.step();
        for message in &all[1..first] {
            writer.ingest(message).unwrap();
            h.step();
        }
        let extent = |b: &Bench| b.answer_now().and_then(|a| a.extent.clone());
        until(&mut h, "the pairs", |b| extent(b).is_some());
        assert_eq!(drawn(&h, "42 step 2"), None);
        // The top mark of the current's scale, which moves with its row.
        let top = |h: &Harness<'_, Bench>| drawn(h, "16\u{a0}mA").expect("the mark").top();
        let before = top(&h);
        writer.ingest(&all[first]).unwrap();
        for _ in 0..2000 {
            h.step();
            if drawn(&h, "42 step 2").is_some() {
                assert!(top(&h) > before, "the row made room for the lane");
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("the lane never drew the marker");
    }

    #[test]
    fn a_live_recording_is_followed_then_shown_finished_and_compacted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("captures").join("live.tickwave");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let all = messages(1000, 20_000, pulses, false, &[]);
        let (head, tail) = all.split_at(all.len() / 2);
        let mut writer = FileWriter::create(&path, Context::default()).unwrap();
        writer.ingest(&head[0]).unwrap();
        let mut bench = Bench::new(dir.path());
        bench.connection = Some("unit".into());
        let mut status = Status {
            instance: "unit".into(),
            connected: true,
            recording: true,
            path: Some(path.clone()),
            snapshots: Some(writer.snapshots()),
            ..Status::default()
        };
        bench.receive(status.clone());
        let mut h = harness(bench);
        // The panel takes the header's snapshot; the stream's pairs follow, a frame apart.
        h.step();
        for message in &head[1..] {
            writer.ingest(message).unwrap();
            h.step();
        }
        until(&mut h, "the first half", |b| {
            b.answer_now().is_some_and(|a| a.extent.is_some())
                && b.now().is_some()
                && b.viewer.as_ref().is_some_and(|v| !v.busy())
        });
        let half = h.state().answer().unwrap().extent.as_ref().unwrap().end;
        for message in &tail[..tail.len() - 1] {
            writer.ingest(message).unwrap();
            h.step();
        }
        until(&mut h, "the newer data", |b| {
            b.answer_now()
                .and_then(|a| a.extent.clone())
                .is_some_and(|e| e.end > half)
        });
        writer.ingest(tail.last().unwrap()).unwrap();
        assert!(writer.close().unwrap());
        status.recording = false;
        status.snapshots = None;
        // A unit no one picked is disconnected each frame; this one stands for a picked one.
        h.state_mut().connection = Some("unit".into());
        h.state_mut().receive(status);
        h.step();
        assert!(h.state().now().is_none(), "no now once finished");
        until(&mut h, "the compaction", |b| {
            b.io.is_none() && b.compactions.is_empty()
        });
        settle(&mut h);
        assert!(recordings::finished(&path).unwrap());
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
        // Compacted: compacting it again changes nothing.
        let again = dir.path().join("again.tickwave");
        std::fs::copy(&path, &again).unwrap();
        recordings::compact(&again).unwrap();
        assert_eq!(
            std::fs::read(&again).unwrap(),
            std::fs::read(&path).unwrap()
        );
        let i = h.state().channels.as_ref().unwrap().i.unwrap();
        let answer = h.state().answer().unwrap();
        assert_eq!(
            answer.statistics[0].channels[i].as_ref().unwrap().samples,
            10_000
        );
        assert_eq!(h.state().notice, None);
    }

    #[test]
    fn a_capture_a_crash_cut_off_is_repaired_then_opened() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("captures").join("cut.tickwave");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        write(&path, &messages(1000, 20_000, pulses, false, &[]));
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() * 2 / 3]).unwrap();
        let mut bench = Bench::new(dir.path());
        bench.open(path.clone());
        let mut h = harness(bench);
        h.step();
        settle(&mut h);
        assert!(recordings::finished(&path).unwrap());
        assert_eq!(h.state().notice, None);
        assert!(h.state().recovered.contains(&path), "listed as kept");
    }

    /// Repairing it would cut the other program's recording short.
    #[test]
    fn a_recording_another_program_is_writing_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("under-way.tickwave");
        let whole = messages(1000, 20_000, pulses, false, &[]);
        let mut writer = FileWriter::create(&path, Context::default()).unwrap();
        for message in &whole {
            writer.ingest(message).unwrap();
        }
        writer.flush().unwrap();
        let under_way = std::fs::read(&path).unwrap();
        let mut bench = Bench::new(dir.path());
        bench.open(path.clone());
        let mut h = harness(bench);
        until(&mut h, "an answer", |b| b.notice.is_some() && !b.busy());
        h.step();
        h.get_by_label_contains("Another program is still recording to this file.");
        assert!(h.state().path.is_none(), "nothing is open");
        assert_eq!(std::fs::read(&path).unwrap(), under_way);

        // Once it has ended, it opens.
        writer.finish().unwrap();
        h.state_mut().open(path.clone());
        h.step();
        settle(&mut h);
        assert!(h.state().viewer.is_some(), "{:?}", h.state().notice);
    }

    #[test]
    fn a_marker_time_keeps_its_microseconds_without_trailing_zeros() {
        assert_eq!(marker_time(2.0), "2 s");
        assert_eq!(marker_time(10.0), "10 s");
        assert_eq!(marker_time(1.4), "1.4 s");
        assert_eq!(marker_time(1.400123), "1.400123 s");
    }

    #[test]
    fn a_dio_only_recording_draws_its_lanes_and_offers_no_export() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), &dio_edges());
        let channels = h.state().channels.as_ref().unwrap();
        assert_eq!((channels.i, channels.lanes.len()), (None, 4));
        h.step();
        let csv = h.get_by_label("Export CSV…");
        assert!(csv.accesskit_node().is_disabled());
        // Shorter than the span, it opens whole.
        let answer = h.state().answer().unwrap();
        assert_eq!(Some(answer.window.clone()), answer.extent);
        // No pairs: no trace to choose, and no readings of them. Each pin's edges instead.
        for absent in [
            "Current",
            "Voltage",
            "Power",
            "Samples",
            "Mean",
            "Unmeasured",
        ] {
            assert!(h.query_by_label(absent).is_none(), "{absent}");
        }
        until(&mut h, "the edges", |b| !b.edges.is_empty());
        h.step();
        h.get_by_label("DIO3 edges");
        h.get_by_label("40");
        h.get_by_label("2.100 s");
    }

    /// A press meant for one of them never lands on another.
    #[test]
    fn the_file_buttons_stay_put_when_something_is_selected() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), &messages(1000, 3_000, pulses, false, &[]));
        measured(&mut h);
        let buttons = |h: &Harness<'_, Bench>| {
            [
                "Open…",
                "Discard…",
                "Save as…",
                "Compare",
                "Export CSV…",
                "Export sigrok…",
            ]
            .map(|name| h.get_by_label(name).rect())
        };
        let before = buttons(&h);
        let part = seconds(&h, 1.0)..seconds(&h, 2.0);
        h.state_mut().select(part);
        h.run_steps(5);
        assert_eq!(buttons(&h), before);
    }

    /// The list of recordings names the open one, and Discard asks, with its folder, before it
    /// deletes it.
    #[test]
    fn discard_asks_in_the_panel_then_deletes() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), &messages(1000, 3_000, pulses, false, &[]));
        let path = dir.path().join("captures").join("demo.tickwave");
        let kept = h
            .get_all_by_label("Kept on disk")
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::ComboBox)
            .expect("the kept list");
        assert_eq!(
            kept.accesskit_node().value().as_deref(),
            Some("demo.tickwave")
        );
        // The graph leaves the question room on the frame after it opens.
        click(&mut h, "Discard…");
        h.run_steps(2);
        let folder = path.parent().unwrap().display();
        h.get_by_label(&format!(
            "Delete demo.tickwave from {folder}? It cannot be undone."
        ));
        assert!(path.exists());
        click(&mut h, "Back");
        h.run_steps(2);
        assert!(h.query_by_label_contains("Delete demo").is_none());
        click(&mut h, "Discard…");
        h.run_steps(2);
        click(&mut h, "Delete");
        until(&mut h, "the deletion", |b| {
            b.io.is_none() && b.path.is_none()
        });
        assert!(!path.exists());
        h.step();
        h.get_by_label("Recording discarded.");
    }

    /// A note that markers were lost sits above the marker that follows the loss.
    #[test]
    fn a_marker_loss_is_noted_above_its_marker() {
        let dir = tempfile::tempdir().unwrap();
        let markers: Vec<Marker> = (0..3)
            .map(|n| Marker {
                time_ns: 2_000_000_000 * (u64::from(n) + 1),
                number: 40 + n,
                label: format!("step {n}").into_bytes(),
            })
            .collect();
        let mut h = opened(dir.path(), &messages(1000, 20_000, pulses, false, &markers));
        h.step();
        let note = h.get_by_label("Markers lost here").rect();
        let marker = h.get_by_label("2 s · 40 · step 0").rect();
        assert!(note.bottom() <= marker.top(), "{note:?} {marker:?}");
    }
    /// A status from the picked unit while it records to `path`, or once it has stopped.
    fn recording_status(instance: &str, path: &Path, slot: Option<Snapshots>) -> Status {
        Status {
            instance: instance.into(),
            connected: true,
            target_power: true,
            energy: true,
            board: Some(BoardKind::Pro),
            recording: slot.is_some(),
            path: Some(path.to_owned()),
            snapshots: slot,
            ..Status::default()
        }
    }
    /// Compacting the file again changes nothing.
    fn assert_compacted(path: &Path) {
        let again = path.with_extension("again");
        std::fs::copy(path, &again).unwrap();
        recordings::compact(&again).unwrap();
        assert_eq!(
            std::fs::read(&again).unwrap(),
            std::fs::read(path).unwrap(),
            "{path:?}"
        );
        std::fs::remove_file(again).unwrap();
    }

    /// While a recording is written: picking it from the list keeps it live, exports wait,
    /// the loss counts are the worker's, a stalled stream's republished snapshot doesn't move the
    /// followed window back, and now runs at most 50 ms past the data. At the stop: the view
    /// reads the whole finished file before its compaction, and the window counts as busy until
    /// that is done.
    #[test]
    fn the_recording_under_way() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("captures").join("live.tickwave");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let all = messages(1000, 20_000, pulses, false, &[]);
        let (head, tail) = all.split_at(all.len() / 2);
        let mut writer = FileWriter::create(&path, Context::default()).unwrap();
        writer.ingest(&head[0]).unwrap();
        let (mut h, instance) = rig(Bench::new(dir.path()));
        let mut status = recording_status(&instance, &path, Some(writer.snapshots()));
        status.marker_losses = 2;
        status.edge_losses = 3;
        h.state_mut().0.receive(status.clone());
        h.step();
        for message in &head[1..] {
            writer.ingest(message).unwrap();
            h.step();
        }
        until(&mut h, "the first half", |b| {
            b.now().is_some() && b.answer_now().is_some_and(|a| a.extent.is_some())
        });
        assert!(h.state().0.recovered.contains(&path), "listed as kept");
        h.step();
        assert!(h.get_by_label("Export CSV…").accesskit_node().is_disabled());
        assert!(h.query_by_label("DIO changes lost 3 times").is_some());
        until(&mut h, "the marker list", |b| {
            b.answer_now().is_some_and(|a| a.markers.list.is_some())
        });
        assert!(
            h.query_by_label("2 marker-loss reports. Some markers are missing.")
                .is_some()
        );

        // Picked from the list, it stays live; nothing repairs it under the writer.
        h.state_mut().0.open(path.clone());
        h.step();
        assert!(h.state().0.live.is_some() && h.state().0.compactions.is_empty());
        assert_eq!(h.state().0.path.as_ref(), Some(&path));

        // The writer's clock publishes the same end again: the window doesn't step back.
        until(&mut h, "an end", |b| {
            b.live.as_ref().is_some_and(|l| l.end.is_some())
        });
        std::thread::sleep(Duration::from_millis(30));
        let before = h.state().0.now().unwrap();
        writer.flush().unwrap();
        h.step();
        assert!(h.state().0.now().unwrap() >= before);
        // Now runs at most 50 ms past the end it was given.
        let (end, _) = h.state().0.live.as_ref().unwrap().end.unwrap();
        h.state_mut().0.live.as_mut().unwrap().end =
            Some((end, Instant::now() - Duration::from_secs(1)));
        let cap = (0.05 * h.state().0.channels.as_ref().unwrap().rate).round() as i64;
        assert_eq!(h.state().0.now(), Some(end + cap));

        // The rest goes in without the panel taking it, then the writer finishes.
        for message in tail {
            writer.ingest(message).unwrap();
        }
        assert!(writer.close().unwrap());
        // Hold the file thread, so the view must read the finished file before any compaction.
        let (hold, held) = mpsc::channel();
        h.state_mut().0.io = Some(Io::Thread(held));
        h.state_mut()
            .0
            .receive(recording_status(&instance, &path, None));
        assert!(h.state().0.busy(), "busy until compacted");
        assert!(h.state().0.now().is_none());
        // Statuses keep naming the stopped recording: it is finished once.
        h.state_mut()
            .0
            .receive(recording_status(&instance, &path, None));
        assert_eq!(h.state().0.compactions.len(), 1);
        h.step();
        let kept = h
            .get_all_by_label("Kept on disk")
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::ComboBox)
            .expect("the kept list");
        assert!(
            kept.accesskit_node().is_disabled(),
            "kept list off while compacting"
        );
        until(&mut h, "the whole file before compacting", |b| {
            b.answer_now()
                .and_then(|a| a.extent.clone())
                .is_some_and(|e| e.end >= 20_000)
        });
        hold.send(Ok(FileResult::Compacted)).unwrap();
        until(&mut h, "the compaction", |b| !b.busy());
        settle(&mut h);
        assert_compacted(&path);
        assert_eq!(h.state().0.notice, None);
    }

    /// A recording whose stream has ended waits for its file to be written: the panel says so in
    /// place of Stop, keeps the file's buttons off, and takes the file once it is whole.
    #[test]
    fn a_stopped_recording_says_its_file_is_being_finished() {
        for energy in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("captures").join("live.tickwave");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut writer = FileWriter::create(&path, Context::default()).unwrap();
            for message in &messages(1000, 2_000, pulses, false, &[]) {
                writer.ingest(message).unwrap();
            }
            let (mut h, instance) = rig(Bench::new(dir.path()));
            let status = |slot: Option<Snapshots>, finishing: bool| Status {
                energy,
                board: Some(if energy {
                    BoardKind::Pro
                } else {
                    BoardKind::Plain
                }),
                dio_stream: !energy,
                finishing,
                ..recording_status(&instance, &path, slot)
            };
            // The recording runs, then its stream ends: the panel still has the file being written.
            h.state_mut()
                .0
                .receive(status(Some(writer.snapshots()), false));
            h.step();
            h.state_mut()
                .0
                .receive(status(Some(writer.snapshots()), true));
            h.step();
            h.step();
            assert!(
                h.state().0.writing,
                "energy {energy}: ended before the file was whole"
            );
            assert!(
                h.query_by_label("Finishing the file…").is_some(),
                "energy {energy}"
            );
            assert!(h.query_by_label("Stop recording").is_none());
            assert!(h.get_by_label("Save as…").accesskit_node().is_disabled());
            assert!(writer.close().unwrap());
            h.state_mut().0.receive(status(None, false));
            until(&mut h, "the compaction", |b| !b.busy());
            settle(&mut h);
            assert!(h.query_by_label("Finishing the file…").is_none());
            assert!(!h.get_by_label("Save as…").accesskit_node().is_disabled());
        }
    }

    #[test]
    fn a_file_opened_while_recording_stays_and_the_recording_is_still_compacted() {
        let dir = tempfile::tempdir().unwrap();
        let captures = dir.path().join("captures");
        std::fs::create_dir_all(&captures).unwrap();
        let other = captures.join("other.tickwave");
        write(&other, &messages(1000, 5_000, pulses, false, &[]));
        let path = captures.join("live.tickwave");
        let all = messages(1000, 5_000, pulses, false, &[]);
        let mut writer = FileWriter::create(&path, Context::default()).unwrap();
        writer.ingest(&all[0]).unwrap();
        let (mut h, instance) = rig(Bench::new(dir.path()));
        let live = recording_status(&instance, &path, Some(writer.snapshots()));
        h.state_mut().0.receive(live.clone());
        h.state_mut().0.open(other.clone());
        settle(&mut h);
        for message in &all[1..all.len() - 1] {
            writer.ingest(message).unwrap();
        }
        h.state_mut().0.receive(live);
        h.step();
        assert_eq!(
            h.state().0.path.as_ref(),
            Some(&other),
            "the next status keeps it open"
        );
        // Picked again, the recording shows live; then the other file again.
        h.state_mut().0.open(path.clone());
        assert!(h.state().0.live.is_some());
        assert_eq!(h.state().0.path.as_ref(), Some(&path));
        h.state_mut().0.open(other.clone());
        settle(&mut h);
        writer.ingest(all.last().unwrap()).unwrap();
        assert!(writer.close().unwrap());
        h.state_mut()
            .0
            .receive(recording_status(&instance, &path, None));
        assert!(h.state().0.busy());
        until(&mut h, "the compaction", |b| !b.busy());
        assert_compacted(&path);
        assert_eq!(h.state().0.path.as_ref(), Some(&other));
    }

    #[test]
    fn a_recording_that_came_and_went_between_statuses_is_listed_compacted_and_shown() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("captures").join("short.tickwave");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut writer = FileWriter::create(&path, Context::default()).unwrap();
        for message in &messages(1000, 3_000, pulses, false, &[]) {
            writer.ingest(message).unwrap();
        }
        assert!(writer.close().unwrap());
        // Another, longer file is shown when it comes and goes.
        let other = dir.path().join("captures").join("other.tickwave");
        write(&other, &messages(1000, 5_000, pulses, false, &[]));
        let (mut h, instance) = rig(Bench::new(dir.path()));
        h.state_mut().0.open(other);
        settle(&mut h);
        h.state_mut()
            .0
            .receive(recording_status(&instance, &path, None));
        assert!(h.state().0.recovered.contains(&path));
        until(&mut h, "the copy, shown", |b| {
            !b.busy() && b.viewer.is_some()
        });
        settle(&mut h);
        assert_compacted(&path);
        assert_eq!(h.state().0.path.as_ref(), Some(&path));
        let end = h.state().0.answer().unwrap().extent.clone().unwrap().end;
        assert_eq!(end, 3_000, "the graph draws the recording named");
    }

    /// A recording picked while its compaction is queued opens once the copy is in place, so no
    /// second reader holds the file at the rename.
    #[test]
    fn a_file_opens_only_once_its_compaction_is_done() {
        let dir = tempfile::tempdir().unwrap();
        let captures = dir.path().join("captures");
        std::fs::create_dir_all(&captures).unwrap();
        let other = captures.join("other.tickwave");
        write(&other, &messages(1000, 5_000, pulses, false, &[]));
        let path = captures.join("live.tickwave");
        let all = messages(1000, 5_000, pulses, false, &[]);
        let mut writer = FileWriter::create(&path, Context::default()).unwrap();
        writer.ingest(&all[0]).unwrap();
        let (mut h, instance) = rig(Bench::new(dir.path()));
        h.state_mut()
            .0
            .receive(recording_status(&instance, &path, Some(writer.snapshots())));
        h.state_mut().0.open(other);
        settle(&mut h);
        for message in &all[1..] {
            writer.ingest(message).unwrap();
        }
        assert!(writer.close().unwrap());
        let (hold, held) = mpsc::channel();
        h.state_mut().0.io = Some(Io::Thread(held));
        h.state_mut()
            .0
            .receive(recording_status(&instance, &path, None));
        // Not shown, it is compacted without the view of the file that is.
        assert!(h.state().0.compactions[0].viewer.is_none());
        h.state_mut().0.open(path.clone());
        for _ in 0..5 {
            h.step();
        }
        assert!(
            h.state().0.viewer.is_none(),
            "opened under its queued compaction"
        );
        hold.send(Ok(FileResult::Compacted)).unwrap();
        until(&mut h, "the copy, then the view", |b| {
            !b.busy() && b.viewer.is_some()
        });
        settle(&mut h);
        assert_compacted(&path);
        assert_eq!(h.state().0.path.as_ref(), Some(&path));
    }

    #[test]
    fn a_file_waits_for_the_compaction_running_on_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("captures").join("busy.tickwave");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        write(&path, &messages(1000, 3_000, pulses, false, &[]));
        let mut h = harness(Bench::new(dir.path()));
        h.step();
        let (done, running) = mpsc::channel();
        h.state_mut().io = Some(Io::Thread(running));
        h.state_mut().compacting = Some(path.clone());
        h.state_mut().open(path.clone());
        for _ in 0..5 {
            h.step();
        }
        assert!(
            h.state().viewer.is_none(),
            "opened under its running compaction"
        );
        done.send(Ok(FileResult::Compacted)).unwrap();
        settle(&mut h);
        assert_eq!(h.state().path.as_ref(), Some(&path));
    }

    #[test]
    fn a_followed_span_keeps_its_seconds_across_recordings_at_other_rates() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("captures")).unwrap();
        let (mut h, instance) = rig(Bench::new(dir.path()));
        for (rate, span) in [(1000, 10_000), (2000, 2000)] {
            let path = dir.path().join("captures").join(format!("{rate}.tickwave"));
            let mut writer = FileWriter::create(&path, Context::default()).unwrap();
            let status = recording_status(&instance, &path, Some(writer.snapshots()));
            h.state_mut().0.receive(status);
            for message in &messages(rate, 2000, pulses, false, &[]) {
                writer.ingest(message).unwrap();
            }
            until(&mut h, "the recording's view", |b| b.viewer.is_some());
            h.step();
            assert_eq!(h.state().0.state.window, Window::Follow { span });
            h.get_by_label("1s").click();
            h.step();
            assert!(writer.close().unwrap());
            h.state_mut()
                .0
                .receive(recording_status(&instance, &path, None));
            settle(&mut h);
        }
    }

    #[test]
    fn a_recording_shorter_than_the_window_that_followed_it_is_shown_whole() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("captures")).unwrap();
        let (mut h, instance) = rig(Bench::new(dir.path()));
        // The window follows 10 s, for the second recording as for the first.
        let follows = Window::Follow { span: 10_000 };
        for (count, ends) in [(3_000, Window::At(0..3_000)), (12_000, follows.clone())] {
            let path = dir
                .path()
                .join("captures")
                .join(format!("{count}.tickwave"));
            let mut writer = FileWriter::create(&path, Context::default()).unwrap();
            let status = recording_status(&instance, &path, Some(writer.snapshots()));
            h.state_mut().0.receive(status);
            for message in &messages(1000, count, pulses, false, &[]) {
                writer.ingest(message).unwrap();
            }
            until(&mut h, "the recording's view", |b| b.viewer.is_some());
            h.step();
            assert_eq!(h.state().0.state.window, follows);
            assert!(writer.close().unwrap());
            h.state_mut()
                .0
                .receive(recording_status(&instance, &path, None));
            settle(&mut h);
            assert_eq!(h.state().0.state.window, ends, "after {count} samples");
        }
    }

    #[test]
    fn a_recording_whose_header_never_came_leaves_nothing_shown_or_listed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("captures").join("empty.tickwave");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let writer = FileWriter::create(&path, Context::default()).unwrap();
        let (mut h, instance) = rig(Bench::new(dir.path()));
        h.state_mut()
            .0
            .receive(recording_status(&instance, &path, Some(writer.snapshots())));
        h.step();
        assert!(!writer.close().unwrap());
        h.state_mut()
            .0
            .receive(recording_status(&instance, &path, None));
        h.step();
        let b = &h.state().0;
        assert_eq!(
            (b.path.as_ref(), b.recovered.contains(&path)),
            (None, false)
        );
        assert!(!b.busy());
    }

    /// Nothing holds the file when the copy is renamed over it, as Windows needs: counted in
    /// this process's open files, which the viewer's reader is among.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_compaction_renames_with_the_file_let_go() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("closed.tickwave");
        let mut writer = FileWriter::create(&path, Context::default()).unwrap();
        for message in &messages(1000, 3_000, pulses, false, &[]) {
            writer.ingest(message).unwrap();
        }
        assert!(writer.close().unwrap());
        let viewer = Viewer::open(&egui::Context::default(), &path).unwrap();
        let held = || {
            std::fs::read_dir("/proc/self/fd")
                .unwrap()
                .filter_map(|fd| std::fs::read_link(fd.unwrap().path()).ok())
                .filter(|target| *target == path)
                .count()
        };
        assert!(held() > 0, "the viewer reads the file");
        compact_then(&path, Some(&viewer), || {
            assert_eq!(held(), 0, "held at the rename")
        })
        .unwrap();
        assert_compacted(&path);
    }

    /// Ticks until `bench` has nothing under way with files.
    fn until_idle(bench: &mut Bench) {
        for _ in 0..2000 {
            bench.tick();
            if bench.io.is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("the panel's files are still busy");
    }

    /// Answers a dialog open for `action` as `answer` does, and ticks until what it asked for is
    /// done.
    fn answer(
        bench: &mut Bench,
        action: FileAction,
        answer: impl FnOnce() -> Option<PathBuf> + Send + 'static,
    ) {
        until_idle(bench);
        let answer = Pending::spawn(&egui::Context::default(), "dialog", answer).unwrap();
        bench.io = Some(Io::Dialog(action, answer));
        assert!(bench.dialog_open() && bench.busy());
        until_idle(bench);
        assert!(!bench.dialog_open());
    }

    #[test]
    fn a_cancelled_dialog_keeps_the_notice() {
        let dir = tempfile::tempdir().unwrap();
        let mut bench = Bench::new(dir.path());
        bench.notice = Some("disk full".into());
        answer(&mut bench, FileAction::Open, || None);
        assert_eq!(bench.notice.as_deref(), Some("disk full"));
        assert!(!bench.take_failure());
    }

    /// A dialog that ends without an answer is a failed file operation, which keeps a pending close
    /// from going ahead.
    #[test]
    fn a_dialog_that_stops_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let mut bench = Bench::new(dir.path());
        answer(&mut bench, FileAction::Open, || panic!("on purpose"));
        assert!(bench.notice.is_some());
        assert!(bench.take_failure());
    }

    /// The file a dialog gives goes to what the dialog was opened for: the recording and the
    /// interval it was opened on.
    #[test]
    fn a_dialogs_file_is_opened_saved_to_or_exported_to() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let from = at("from.tickwave");
        write(&from, &messages(1000, 3_000, pulses, false, &[]));
        let interval = Some(100..200);
        let exported = |csv| FileAction::Export {
            from: from.clone(),
            csv,
            interval: interval.clone(),
        };
        let mut bench = Bench::new(dir.path());
        for (action, name) in [
            (FileAction::Save(from.clone()), "copy.tickwave"),
            (exported(true), "samples.csv"),
            (exported(false), "samples.sr"),
        ] {
            let to = at(name);
            let chosen = to.clone();
            answer(&mut bench, action, move || Some(chosen));
            assert_eq!(bench.notice, Some(format!("Saved {}", to.display())));
        }
        let read = |name: &str| std::fs::read(at(name)).unwrap();
        assert_eq!(read("copy.tickwave"), read("from.tickwave"));
        export(&from, &at("selection.csv"), true, interval.clone()).unwrap();
        export(&from, &at("whole.csv"), true, None).unwrap();
        assert_eq!(read("samples.csv"), read("selection.csv"));
        assert_ne!(read("samples.csv"), read("whole.csv"));
        assert!(read("samples.sr").starts_with(b"PK"), "a sigrok session");

        let chosen = from.clone();
        answer(&mut bench, FileAction::Open, move || Some(chosen));
        assert_eq!(bench.to_open.as_ref(), Some(&from));
    }

    /// Linux's dialogs give the name as it was typed.
    #[test]
    fn a_saved_file_has_its_ending() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let from = at("from.tickwave");
        write(&from, &messages(1000, 3_000, pulses, false, &[]));
        let mut bench = Bench::new(dir.path());
        let export_all = || FileAction::Export {
            from: from.clone(),
            csv: true,
            interval: None,
        };
        for (action, named, saved) in [
            (FileAction::Save(from.clone()), "v1.2", "v1.2.tickwave"),
            (export_all(), "samples", "samples.csv"),
            (export_all(), "OTHER.CSV", "OTHER.CSV"),
        ] {
            let chosen = at(named);
            answer(&mut bench, action, move || Some(chosen));
            assert_eq!(bench.notice, Some(format!("Saved {}", at(saved).display())));
            assert!(at(saved).exists());
        }
        let samples = std::fs::read(at("samples.csv")).unwrap();

        // The dialog asked about `kept`, and there is a kept.csv.
        std::fs::write(at("kept.csv"), "somebody's").unwrap();
        let chosen = at("kept");
        answer(&mut bench, export_all(), move || Some(chosen));
        assert!(bench.take_failure());
        assert_eq!(std::fs::read(at("kept.csv")).unwrap(), b"somebody's");
        // Picked by its whole name, it was asked about.
        let chosen = at("kept.csv");
        answer(&mut bench, export_all(), move || Some(chosen));
        assert!(!bench.take_failure());
        assert_eq!(std::fs::read(at("kept.csv")).unwrap(), samples);
        assert!(!at("kept.csv.new").exists());
    }

    #[test]
    fn a_dialog_starts_with_the_recordings_name_and_part() {
        let from = PathBuf::from("/tmp/sams-board.tickwave");
        let export = |csv, interval| FileAction::Export {
            from: from.clone(),
            csv,
            interval,
        };
        for (action, name) in [
            (FileAction::Save(from.clone()), "sams-board.tickwave"),
            (export(true, None), "sams-board.csv"),
            (
                export(false, Some(22_700..22_920)),
                "sams-board-22.700s-22.920s.sr",
            ),
        ] {
            let suggested = action.suggested(|tick| tick as f64 * 1e-3);
            assert_eq!(suggested.as_deref(), Some(name));
        }
    }

    /// Save as refuses the open recording's own file, under its name or another for the same file,
    /// and leaves it whole. Another file it replaces.
    #[test]
    fn a_recording_is_never_saved_over_itself() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("from.tickwave");
        write(&from, &messages(1000, 3_000, pulses, false, &[]));
        let whole = std::fs::read(&from).unwrap();
        let linked = dir.path().join("linked.tickwave");
        std::fs::hard_link(&from, &linked).unwrap();
        let mut bench = Bench::new(dir.path());
        for to in [from.clone(), linked] {
            answer(&mut bench, FileAction::Save(from.clone()), move || Some(to));
            assert!(std::fs::read(&from).unwrap() == whole, "the recording");
            assert!(bench.take_failure());
            let notice = bench.notice.take().unwrap();
            assert!(notice.contains("is the open recording"), "{notice}");
        }
        let other = dir.path().join("other.tickwave");
        std::fs::write(&other, "older").unwrap();
        let to = other.clone();
        answer(&mut bench, FileAction::Save(from), move || Some(to));
        assert!(std::fs::read(&other).unwrap() == whole, "the copy");
        assert!(!bench.take_failure());
    }

    /// A recording waiting to be compacted waits for the dialog too: the file it gives needs the
    /// file thread.
    #[test]
    fn a_compaction_waits_for_the_dialog() {
        let dir = tempfile::tempdir().unwrap();
        let mut bench = Bench::new(dir.path());
        bench.hold(true, Some(dir.path().join("x.tickwave")));
        bench.start_compaction();
        assert!(bench.dialog_open());
        assert_eq!(bench.compactions.len(), 1);
    }

    #[test]
    fn file_activity_blocks_close_and_reports_failure() {
        let dir = tempfile::tempdir().unwrap();
        let mut bench = Bench::new(dir.path());
        let (send, receive) = mpsc::channel();
        bench.io = Some(Io::Thread(receive));
        assert!(bench.busy());
        send.send(Err("disk full".into())).unwrap();
        bench.tick();
        assert!(!bench.busy());
        assert!(bench.take_failure());
        assert_eq!(bench.notice.as_deref(), Some("disk full"));
        let (send, receive) = mpsc::channel();
        bench.io = Some(Io::Thread(receive));
        drop(send);
        bench.tick();
        assert!(!bench.busy());
        assert!(bench.take_failure());
        // A compaction waiting for the file thread blocks closing too.
        bench.compact(dir.path().join("x.tickwave"), None);
        assert!(bench.busy());
    }

    #[test]
    fn switching_devices_clears_confirmations_and_a_failure_finishes_the_recording() {
        let dir = tempfile::tempdir().unwrap();
        let mut bench = Bench::new(dir.path());
        bench.asking = Some(Question::Restart);
        bench.off_confirm = true;
        bench.connection = Some("old".into());
        let unit = escapement_verge_probe::detect(
            &escapement_verge_probe::sim::SimBus::scenario("ours-pro").unwrap(),
        )
        .unwrap()
        .remove(0);
        bench.connect(&unit, &mut crate::worker::Manual::default());
        assert_eq!(bench.asking, None);
        assert!(!bench.off_confirm);
        let path = bench.directory.join("new.tickwave");
        std::fs::create_dir_all(&bench.directory).unwrap();
        let mut writer = FileWriter::create(&path, Context::default()).unwrap();
        for message in &messages(1000, 2_000, pulses, false, &[]) {
            writer.ingest(message).unwrap();
        }
        let slot = writer.snapshots();
        bench.receive(recording_status(&unit.device.instance, &path, Some(slot)));
        assert!(bench.recovered.contains(&path));
        assert_eq!(bench.path.as_ref(), Some(&path));
        assert!(writer.close().unwrap());
        // The worker failed and closed the recording: the panel finishes it as a stop.
        bench.worker_failed();
        assert!(!bench.recording());
        assert_eq!(bench.path.as_ref(), Some(&path));
        assert_eq!(bench.compactions.len(), 1);
    }

    /// Frame time, data-to-screen latency and memory while a recording is written at 25,000 and at
    /// 100,000 pairs a second, for 30 s each, the frames paced at 60 a second; `VERGE_FIGURES_RATES`
    /// (comma-separated) and `VERGE_FIGURES_SECONDS` change them, and memory is sampled every 10 s.
    /// `VERGE_FIGURES_POINTER` (`x,y` in points) holds the pointer there throughout, and
    /// `VERGE_FIGURES_SHOT` saves the panel there 5 s in.
    /// A measurement, not a check: build for release and hold the process to one core, as verge's
    /// AGENTS.md asks.
    ///
    ///     taskset -c 0 cargo test --release -p escapement-verge-gui live_figures -- --ignored --nocapture
    #[test]
    #[ignore = "a measurement: run in release on one core"]
    fn live_figures() {
        let rates: Vec<u32> = std::env::var("VERGE_FIGURES_RATES")
            .map_or(vec![25_000, 100_000], |v| {
                v.split(',').map(|r| r.trim().parse().unwrap()).collect()
            });
        let seconds: u32 =
            std::env::var("VERGE_FIGURES_SECONDS").map_or(30, |v| v.parse().unwrap());
        let pointer = std::env::var("VERGE_FIGURES_POINTER")
            .ok()
            .map(|v| point(&v));
        let mut shot = std::env::var("VERGE_FIGURES_SHOT").ok();
        for rate in rates {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("captures").join("live.tickwave");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let all = messages(rate, rate * seconds, pulses, true, &[]);
            let mut writer = FileWriter::create(&path, Context::default()).unwrap();
            writer.ingest(&all[0]).unwrap();
            let slot = writer.snapshots();
            // Each message as the writer takes it in: when, and the tick its last pair ends at.
            let (sent, arrived) = mpsc::channel::<(Instant, i64)>();
            let start = Instant::now();
            let feeder = std::thread::spawn(move || {
                let mut end = 0;
                for message in &all[1..] {
                    if let Message::Pairs(pairs) = message {
                        let first = i64::from(pairs.first_sequence);
                        let due = Duration::from_secs_f64(first as f64 / f64::from(rate));
                        std::thread::sleep(due.saturating_sub(start.elapsed()));
                        end = first + pairs.pairs.len() as i64;
                    }
                    writer.ingest(message).unwrap();
                    let _ = sent.send((Instant::now(), end));
                }
                writer.close().unwrap();
            });
            // A picked unit, so the panel keeps its status as it does in use.
            let units = escapement_verge_probe::detect(
                &escapement_verge_probe::sim::SimBus::scenario("ours-pro-energy").unwrap(),
            )
            .unwrap();
            let instance = units[0].device.instance.clone();
            let mut selected = Some(instance.clone());
            let mut bench = Bench::new(dir.path());
            bench.connection = Some(instance.clone());
            bench.receive(Status {
                instance,
                connected: true,
                recording: true,
                path: Some(path.clone()),
                snapshots: Some(slot),
                ..Status::default()
            });
            let mut h = Harness::builder()
                .with_size(egui::vec2(1080.0, 700.0))
                .with_context_setup(crate::style::install)
                .wgpu()
                .build_ui_state(
                    move |ui, b: &mut Bench| {
                        b.show(
                            ui,
                            &units,
                            &mut selected,
                            &mut crate::worker::Manual::default(),
                        )
                    },
                    bench,
                );
            let rss = || {
                std::fs::read_to_string("/proc/self/status")
                    .unwrap()
                    .lines()
                    .find_map(|l| l.strip_prefix("VmRSS:"))
                    .and_then(|v| v.trim().trim_end_matches(" kB").parse::<u64>().ok())
                    .unwrap_or(0)
            };
            let rss_start = rss();
            let mut arrivals: Vec<(Instant, i64)> = Vec::new();
            let (mut frames, mut latencies) = (Vec::new(), Vec::new());
            let mut drawn = 0;
            let mut samples = Vec::new();
            let frame = Duration::from_secs_f64(1.0 / 60.0);
            let mut next = Instant::now();
            while start.elapsed() < Duration::from_secs(u64::from(seconds) - 1) {
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
                next += frame;
                let t = Instant::now();
                if samples.len() < (start.elapsed().as_secs() / 10) as usize {
                    samples.push(rss() / 1024);
                }
                if let Some(at) = pointer {
                    h.hover_at(at);
                }
                h.step();
                let image = h.render().unwrap();
                let done = Instant::now();
                frames.push((done - t).as_secs_f64() * 1e3);
                if start.elapsed() > Duration::from_secs(5)
                    && let Some(path) = shot.take()
                {
                    image.save(path).unwrap();
                }
                arrivals.extend(arrived.try_iter());
                let end = h
                    .state()
                    .answer()
                    .and_then(|a| a.extent.clone())
                    .map_or(0, |e| e.end);
                if end > drawn {
                    drawn = end;
                    // The message that brought the newest pair drawn.
                    if let Some((at, _)) = arrivals.iter().find(|(_, e)| *e >= end) {
                        latencies.push((done - *at).as_secs_f64() * 1e3);
                    }
                }
            }
            feeder.join().unwrap();
            let rss_end = rss();
            let pct = |v: &mut Vec<f64>, p: f64| {
                v.sort_by(f64::total_cmp);
                v.get(((v.len() as f64 - 1.0) * p).round() as usize)
                    .copied()
                    .unwrap_or(f64::NAN)
            };
            eprintln!("{rate} pairs/s: RSS every 10 s {samples:?} MiB");
            eprintln!(
                "{rate} pairs/s: frame {:.2} / {:.2} ms (median / p95, {} frames); new data to the \
                 screen {:.1} / {:.1} ms ({} updates); RSS {} -> {} MiB",
                pct(&mut frames, 0.5),
                pct(&mut frames, 0.95),
                frames.len(),
                pct(&mut latencies, 0.5),
                pct(&mut latencies, 0.95),
                latencies.len(),
                rss_start / 1024,
                rss_end / 1024,
            );
        }
    }

    /// `x,y` in points.
    fn point(v: &str) -> egui::Pos2 {
        let (x, y) = v.split_once(',').unwrap();
        egui::pos2(x.trim().parse().unwrap(), y.trim().parse().unwrap())
    }

    /// Frame time with the pointer on the graph of a finished recording: `VERGE_FIGURES_SECONDS`
    /// (600) at the first of `VERGE_FIGURES_RATES` (100,000 pairs a second), DIO3 following the
    /// pulses and the pairs under 1000 marked under range, as the panel opens it at 1080x700.
    /// Five runs of 10 s, frames paced at 60 a second: the pointer off the graph, sweeping across
    /// the trace and across DIO3, and resting on each, moved to another column every second. A
    /// rest also gives the time from the move to the first frame whose reading isn't still
    /// measuring. `VERGE_FIGURES_TRACE` and `VERGE_FIGURES_LANE` (`x,y`, the sweep's left end, 590
    /// points wide) place the rows, and `VERGE_FIGURES_SHOT` saves the opened graph there. Build
    /// for release and hold the process to one core.
    ///
    ///     taskset -c 0 cargo test --release -p escapement-verge-gui pointer_figures -- --ignored --nocapture
    #[test]
    #[ignore = "a measurement: run in release on one core"]
    fn pointer_figures() {
        let rate: u32 = std::env::var("VERGE_FIGURES_RATES").map_or(100_000, |v| {
            v.split(',').next().unwrap().trim().parse().unwrap()
        });
        let seconds: u32 =
            std::env::var("VERGE_FIGURES_SECONDS").map_or(600, |v| v.parse().unwrap());
        let trace = point(&std::env::var("VERGE_FIGURES_TRACE").unwrap_or("450,250".into()));
        let lane = point(&std::env::var("VERGE_FIGURES_LANE").unwrap_or("450,474".into()));
        let width = 590;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("finished.tickwave");
        let mut stream = messages(rate, rate * seconds, pulses, true, &[]);
        for message in &mut stream {
            if let Message::Pairs(p) = message {
                for pair in &mut p.pairs {
                    pair.under_range = pair.current_code < 1000;
                }
            }
        }
        write(&path, &stream);
        drop(stream);
        let mut bench = Bench::new(dir.path());
        bench.open(path);
        let mut h = Harness::builder()
            .with_size(egui::vec2(1080.0, 700.0))
            .with_context_setup(crate::style::install)
            .wgpu()
            .build_ui_state(
                |ui, b: &mut Bench| {
                    b.show(ui, &[], &mut None, &mut crate::worker::Manual::default())
                },
                bench,
            );
        let opened = Instant::now();
        while h.state().answer().is_none() {
            assert!(opened.elapsed() < Duration::from_secs(120), "never shown");
            h.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        for _ in 0..120 {
            h.step();
            std::thread::sleep(Duration::from_millis(16));
        }
        if let Ok(shot) = std::env::var("VERGE_FIGURES_SHOT") {
            h.render().unwrap().save(shot).unwrap();
        }
        // The reading the probe shows for a row, by its name, from the AccessKit tree.
        let reading = |h: &Harness<'_, Bench>, row: &str| {
            h.query_all_by_role(egui::Role::Label)
                .filter_map(|n| {
                    let node = n.accesskit_node();
                    node.label().or_else(|| node.value())
                })
                .find(|l| l.starts_with(row))
        };
        let pct = |v: &mut Vec<f64>, p: f64| {
            v.sort_by(f64::total_cmp);
            v.get(((v.len() as f64 - 1.0) * p).round() as usize)
                .copied()
                .unwrap_or(f64::NAN)
        };
        let frame = Duration::from_secs_f64(1.0 / 60.0);
        let runs = [
            ("off the graph", None, false, ""),
            ("sweeping the trace", Some(trace), false, "I: "),
            ("sweeping DIO3", Some(lane), false, "DIO3: "),
            ("resting on the trace", Some(trace), true, "I: "),
            ("resting on DIO3", Some(lane), true, "DIO3: "),
        ];
        for (name, at, rest, row) in runs {
            let (mut frames, mut settled, mut read, mut flagged) = (Vec::new(), Vec::new(), 0, 0);
            let mut moved: Option<Instant> = None;
            let start = Instant::now();
            let mut next = Instant::now();
            let mut n = 0u32;
            while start.elapsed() < Duration::from_secs(10) {
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
                next += frame;
                let pos = match at {
                    None => egui::pos2(1060.0, 20.0),
                    // A rest moves on every second, to columns 97 points apart.
                    Some(p) if rest => egui::pos2(p.x + ((n / 60) * 97 % width) as f32, p.y),
                    Some(p) => egui::pos2(p.x + (n * 4 % width) as f32, p.y),
                };
                if rest && n.is_multiple_of(60) {
                    moved = Some(Instant::now());
                }
                h.hover_at(pos);
                let t = Instant::now();
                h.step();
                h.render().unwrap();
                let done = Instant::now();
                frames.push((done - t).as_secs_f64() * 1e3);
                if !row.is_empty()
                    && let Some(label) = reading(&h, row)
                {
                    read += 1;
                    if label.contains("under range") {
                        flagged += 1;
                    }
                    if let Some(at) = moved
                        && !label.contains("measuring")
                    {
                        settled.push((done - at).as_secs_f64() * 1e3);
                        moved = None;
                    }
                }
                n += 1;
            }
            eprintln!(
                "{rate} pairs/s, {seconds} s finished, {name}: frame {:.2} / {:.2} ms (median / \
                 p95, {} frames); a reading in {read} frames, {flagged} of them under range; \
                 settled {:.1} / {:.1} ms after a move ({} moves)",
                pct(&mut frames, 0.5),
                pct(&mut frames, 0.95),
                frames.len(),
                pct(&mut settled, 0.5),
                pct(&mut settled, 0.95),
                settled.len(),
            );
        }
    }
}
