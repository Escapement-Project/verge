//! The Bench page, arranged as tickwave's viewer is: the recording's rows with what they read beside
//! their names, all of it as a strip on top, and its figures in a shelf. The foot is the probe:
//! recording, the target's supply, the pins, and which probe it is. What a control needs explained
//! or asked stands in the sheet it opens.

use super::*;
use egui::{Color32, Rect, Response, Sense, StrokeKind, UiBuilder, WidgetInfo, pos2};
use escapement_tickwave_egui::icons::{self, Mark};
use escapement_tickwave_egui::sheet::{self, Entry, Sheet, Stands};
use escapement_tickwave_egui::view::{Cache, Drawn, Query};
use escapement_tickwave_egui::{
    CursorTool, CursorTools, Goes, Overview, SmallRecording, TraceState, modal,
};
use std::collections::HashMap;

/// The foot's height, as tickwave's.
const FOOT: f32 = 44.0;
/// How tall a control at the foot is.
const TALL: f32 = 28.0;
/// The widest the list of recordings gets while none is open.
const LISTED: f32 = 720.0;
/// How tall a recording is in that list, and how wide it is drawn.
const LINE: f32 = 44.0;
const DRAWN: f32 = 300.0;
/// How long a window rests before Back goes to it.
const RESTS: f64 = 0.4;

/// The columns of the shelf's second table, by their names in `READINGS`.
const SHELF: [&str; 8] = [
    "duration", "mean", "min", "peak", "voltage", "power", "charge", "energy",
];
type Line = [String; SHELF.len()];
/// How wide the shelf has to be to say it all in one table.
const ONE_TABLE: f32 = 1480.0;

/// A row of the shelf: what the board did over a recording or a part of one.
struct Row {
    whose: &'static str,
    /// Which recording it is, and on which range it was read.
    about: String,
    /// None where there is nothing to say of how the board sleeps.
    rhythm: Option<Rhythm>,
    figures: Line,
    note: String,
}

impl Row {
    fn part(whose: &'static str, rhythm: Option<Rhythm>, figures: Line) -> Self {
        Self {
            whose,
            about: String::new(),
            rhythm,
            figures,
            note: String::new(),
        }
    }

    /// Its battery life and wake-ups. The wake-ups whose longest the user asks to see, where it
    /// `shows` that.
    fn sleeps(&self, ui: &mut Ui, battery: f64, shows: bool, wakes: bool) -> Option<Cycle> {
        let wakes = if wakes { &RHYTHM[..] } else { &[] };
        let Some(rhythm) = self.rhythm else {
            for _ in 0..=wakes.len() {
                ui.label("");
            }
            return None;
        };
        let life = rhythm.mean.map(|mean| battery_life(battery, mean));
        figure(ui, life.as_deref().unwrap_or("–"), true);
        let mut asked = None;
        for (name, value) in wakes {
            match rhythm.cycle {
                None => figure(ui, "…", true),
                Some(None) => figure(ui, "–", true),
                Some(Some(cycle)) if *name == "Longest" && shows => {
                    let says = format!("Shows it, at {:.2} s.", cycle.longest_at);
                    let by = link(ui, &value(&cycle)).on_hover_text(says);
                    if named(by, "Show the longest").clicked() {
                        asked = Some(cycle);
                    }
                }
                Some(Some(cycle)) => figure(ui, &value(&cycle), true),
            }
        }
        asked
    }
}

/// What drops down from a control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Open {
    /// The recording, by its name.
    Recording,
    Rows,
    /// How the next recording is made.
    Settings,
    Pins,
    Probe,
    Markers,
}

/// What the page keeps from frame to frame.
pub(super) struct Page {
    open: Option<Open>,
    /// The quantities with a row.
    rows: Vec<Quantity>,
    traces: Vec<TraceState>,
    shelf: bool,
    /// The figures of the recording kept to compare with.
    kept: Option<Line>,
    trail: Trail,
    /// The recordings in the list, in small; None for one that can't be read.
    small: HashMap<PathBuf, Option<Small>>,
    reading: Option<Receiver<(PathBuf, Option<Small>)>>,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            open: None,
            rows: vec![Quantity::Current],
            traces: Vec::new(),
            shelf: true,
            kept: None,
            trail: Trail::default(),
            small: HashMap::new(),
            reading: None,
        }
    }
}

/// A recording as a list has it.
struct Small {
    seconds: f64,
    drawn: SmallDrawn,
}

enum SmallDrawn {
    /// The least and the greatest current in each column, of its peak.
    Current(Vec<(f32, f32)>),
    Pins(Box<SmallRecording>),
}

impl Small {
    fn read(path: &Path, columns: u16) -> Option<Self> {
        let never = AtomicBool::new(false);
        let file = Arc::new(std::fs::File::open(path).ok()?);
        let r = Recording::open(file, Cache::new(1 << 22)).ok()?;
        let (whole, channels) = (r.extent()?, Channels::read(&r));
        let seconds = channels.seconds(whole.end - whole.start);
        let Some(i) = channels.i else {
            let small = SmallRecording::read(&r, columns, &never).ok()??;
            let drawn = SmallDrawn::Pins(Box::new(small));
            return Some(Self { seconds, drawn });
        };
        let mut query = Query::new(whole.clone(), columns.into());
        query.channels = vec![i];
        let answer = r.query(&query, &never).ok()?;
        let Drawn::Analog { columns, .. } = answer.channels.first()? else {
            return None;
        };
        let at = answer.grid.columns_over(whole.start, whole.end);
        let peak = columns.max[at.clone()].iter().copied().fold(0.0, f64::max);
        let of = |amps: f64| (amps / peak.max(f64::MIN_POSITIVE)).clamp(0.0, 1.0) as f32;
        let ends = columns.min[at.clone()].iter().zip(&columns.max[at]);
        let drawn = SmallDrawn::Current(ends.map(|(&a, &b)| (of(a), of(b))).collect());
        Some(Self { seconds, drawn })
    }

    fn paint(&mut self, ui: &Ui, at: Rect, p: &Palette) {
        let columns = match &mut self.drawn {
            SmallDrawn::Current(columns) => columns,
            SmallDrawn::Pins(small) => return small.paint(ui, at, p),
        };
        let ink = Stroke::new(1.0, p.trace.unwrap_or(p.ink));
        let y = |of: f32| at.bottom() - 0.5 - of * (at.height() - 1.0);
        let each = at.width() / columns.len().max(1) as f32;
        for (k, &(least, most)) in columns.iter().enumerate() {
            let x = at.left() + (k as f32 + 0.5) * each;
            ui.painter().vline(x, y(most)..=y(least) + 0.5, ink);
        }
    }
}

/// The windows the user has looked at, for Back and Forward.
#[derive(Default)]
struct Trail {
    been: Vec<Range<i64>>,
    at: usize,
    /// The window now, and since when.
    now: Option<(Range<i64>, f64)>,
}

impl Trail {
    fn leads(&self) -> [bool; 2] {
        [self.at > 0, self.at + 1 < self.been.len()]
    }

    /// Takes in the window drawn at `time`. How long until it counts, where it doesn't yet.
    fn see(&mut self, window: &Range<i64>, time: f64) -> Option<f64> {
        if self.been.get(self.at) == Some(window) {
            self.now = None;
            return None;
        }
        let since = match &self.now {
            Some((seen, since)) if seen == window => *since,
            _ => {
                self.now = Some((window.clone(), time));
                time
            }
        };
        let left = RESTS - (time - since);
        if left > 0.0 {
            return Some(left);
        }
        self.been.truncate(self.at + 1);
        self.been.push(window.clone());
        self.at = self.been.len() - 1;
        self.now = None;
        None
    }

    fn go(&mut self, to: Goes) -> Option<Range<i64>> {
        let at = match to {
            Goes::Back => self.at.checked_sub(1)?,
            Goes::Forward => self.at + 1,
        };
        let window = self.been.get(at)?.clone();
        self.at = at;
        Some(window)
    }
}

impl Bench {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        units: &[Unit],
        selected: &mut Option<String>,
        backend: &mut dyn Backend,
    ) {
        let face = style::face(ui.ctx());
        self.poll(ui);
        self.read_whole(ui.ctx());
        self.draw_small(ui.ctx());
        let chosen = units
            .iter()
            .find(|u| Some(&u.device.instance) == selected.as_ref())
            .cloned();
        let refused = chosen.as_ref().and_then(refusal);
        match &chosen {
            Some(unit) if refused.is_none() && self.restarting.is_none() => {
                self.connect(unit, backend);
            }
            _ => self.disconnect(backend),
        }
        let bar = |fill| {
            Frame::new()
                .fill(fill)
                .inner_margin(Margin::symmetric(12, 0))
        };
        egui::Panel::bottom("bench-foot")
            .resizable(false)
            .exact_size(FOOT)
            .frame(bar(face.surface))
            .show(ui, |ui| {
                self.foot(ui, units, chosen.as_ref(), selected, backend)
            });
        let pairs = self.channels.as_ref().is_some_and(|c| c.i.is_some());
        if self.page.shelf && self.viewer.is_some() && pairs {
            egui::Panel::bottom("bench-shelf")
                .resizable(false)
                .frame(
                    Frame::new()
                        .fill(face.page)
                        .inner_margin(Margin::symmetric(20, 12)),
                )
                .show(ui, |ui| self.shelf(ui));
        }
        egui::CentralPanel::default()
            .frame(Frame::new().fill(face.page).inner_margin(Margin {
                right: 12,
                ..Margin::ZERO
            }))
            .show(ui, |ui| {
                self.notices(ui, chosen.as_ref(), refused, backend);
                if self.viewer.is_some() && self.channels.is_some() {
                    self.recording_rows(ui);
                } else {
                    self.recordings_list(ui);
                }
            });
        self.questions(ui, chosen.as_ref(), backend);
    }

    /// Shows the sheet `which` of `by` while it is open. `by` opens and shuts it.
    fn sheet(
        &mut self,
        ui: &Ui,
        by: &Response,
        which: Open,
        title: &str,
        stands: Stands,
        add: impl FnOnce(&mut Self, &mut Ui, &Palette),
    ) {
        if by.clicked() {
            self.page.open = (self.page.open != Some(which)).then_some(which);
        }
        let mut open = self.page.open == Some(which);
        let was = open;
        let p = palette(style::face(ui.ctx()));
        Sheet::new(egui::Id::unique(("bench-sheet", which as u8)), by, title)
            .stands(by.rect, stands)
            .show(ui.ctx(), &p, &mut open, |ui| add(self, ui, &p));
        if was && !open {
            self.page.open = None;
        }
    }

    // The foot: the probe.

    fn foot(
        &mut self,
        ui: &mut Ui,
        units: &[Unit],
        chosen: Option<&Unit>,
        selected: &mut Option<String>,
        backend: &mut dyn Backend,
    ) {
        let face = style::face(ui.ctx());
        let edge = ui.max_rect().expand2(vec2(12.0, 0.0));
        ui.painter()
            .hline(edge.x_range(), edge.top(), Stroke::new(1.0, face.hair));
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let status = self.status.clone().filter(|s| s.connected);
            if let Some(status) = &status {
                self.record(ui, status, backend);
                if status.target_power {
                    apart(ui);
                    self.supply_switch(ui, status, backend);
                }
                if status.dio.is_some() || status.dio_reason.is_some() {
                    apart(ui);
                    self.pins(ui, status, chosen, backend);
                }
            } else {
                let words = match (chosen, &self.restarting) {
                    (_, Some(_)) => "Restarting…",
                    (Some(_), _) if self.connection.is_some() && self.status.is_none() => {
                        "Connecting…"
                    }
                    (None, _) if units.is_empty() => "Plug in a probe to record",
                    (None, _) => "Choose a probe to record",
                    _ => "Not connected",
                };
                ui.label(text(Role::Body, words).color(face.ink_2));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                self.probe(ui, units, chosen, selected);
                if self.channels.as_ref().is_some_and(|c| c.i.is_some()) {
                    apart(ui);
                    self.life(ui);
                    self.markers_entry(ui);
                }
            });
        });
    }

    /// The one control that is filled: it starts a recording, and ends it.
    fn record(&mut self, ui: &mut Ui, status: &Status, backend: &mut dyn Backend) {
        let face = style::face(ui.ctx());
        if status.finishing {
            ui.add_space(8.0);
            ui.label(text(Role::Body, "Finishing the file…").color(face.ink_2));
            return;
        }
        if status.recording {
            if main_button(ui, "Stop", Sign::Square, None).clicked() {
                backend.send(Request::Bench(Command::Stop));
            }
            let long = self
                .live
                .as_ref()
                .and_then(|live| Some((live.end?.0, self.channels.as_ref()?)))
                .map(|(end, channels)| channels.seconds(end));
            let long = long.map_or_else(|| "Waiting for the stream".to_owned(), |s| si(s, "s"));
            ui.add_space(8.0);
            ui.label(text(Role::Figures, long).color(face.ink));
            return;
        }
        let pins = status.dio.as_ref().map_or(0, |dio| dio.pins);
        let why = if status.energy {
            None
        } else if !status.dio_stream {
            Some("This build of Verge can't record its pins. Update it under Probes.")
        } else if status.dio_reason.is_some() || pins == 0 {
            Some("There are no pins to record.")
        } else {
            None
        };
        let words = if status.energy && status.capturing {
            "Record what is running"
        } else {
            "Record"
        };
        if main_button(ui, words, Sign::Dot, why).clicked() {
            self.start(backend);
        }
        if !status.energy || status.capturing {
            return;
        }
        let range = match self.ranges {
            EnergyRanges::Auto => "auto range",
            EnergyRanges::High => "high range",
        };
        let words = format!("{}/s, {range}", thousands(self.rate));
        let by = entry(
            ui,
            None,
            &[(&words, false)],
            true,
            self.page.open == Some(Open::Settings),
        );
        let by = named(by, "How to record");
        self.sheet(
            ui,
            &by,
            Open::Settings,
            "How to record",
            Stands::Under,
            |b, ui, p| {
                b.settings(ui, p);
            },
        );
    }

    fn settings(&mut self, ui: &mut Ui, p: &Palette) {
        let face = style::face(ui.ctx());
        ui.label(text(Role::Label, "Samples a second").color(face.ink_2));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for rate in [1_000, 25_000, 65_000, 100_000] {
                let on = self.rate == rate;
                if pill(ui, &thousands(rate), on).clicked() {
                    self.rate = rate;
                }
            }
            ui.add(egui::DragValue::new(&mut self.rate).range(1..=100_000))
                .on_hover_text("Any rate up to 100,000. Drag, or type one.");
        });
        ui.add_space(space::S);
        for (ranges, words, says) in [
            (
                EnergyRanges::Auto,
                "Auto range",
                "Reads down to tens of nA. Each switch to the low range dips the reading for about \
                 a millisecond.",
            ),
            (
                EnergyRanges::High,
                "High range",
                "Never disturbs the target. Currents under about 0.65 mA read unreliably, and are \
                 marked.",
            ),
        ] {
            if option(ui, p, words, says, self.ranges == ranges).clicked() {
                self.ranges = ranges;
            }
        }
        ui.add_space(space::S);
        quiet(
            ui,
            "Starting clears the probe's energy total. It can also cut the target's power for \
             about 0.2 s, while the probe calibrates.",
        );
    }

    fn supply_switch(&mut self, ui: &mut Ui, status: &Status, backend: &mut dyn Backend) {
        let face = style::face(ui.ctx());
        ui.add_space(6.0);
        let says = if status.supply {
            "Turns the target's supply off."
        } else {
            "Powers your target from the probe."
        };
        if switch(ui, "Target supply", status.supply)
            .on_hover_text(says)
            .clicked()
        {
            backend.send(Request::Bench(Command::Supply {
                on: !status.supply,
                confirmed: false,
            }));
        }
        ui.add_space(4.0);
        ui.label(text(Role::Body, "Supply").color(face.ink_2));
        let volts = status.millivolts.filter(|_| status.energy);
        let words = match volts {
            Some(mv) => si(f64::from(mv) * 1e-3, "V"),
            None if status.supply => "on".to_owned(),
            None => "off".to_owned(),
        };
        let ink = if status.supply || volts.is_some() {
            face.ink
        } else {
            face.ink_2
        };
        ui.label(text(Role::Figures, words).color(ink))
            .on_hover_text(if volts.is_some() {
                "Measured at the target."
            } else {
                "The voltage is measured while recording."
            });
        ui.add_space(6.0);
    }

    fn pins(
        &mut self,
        ui: &mut Ui,
        status: &Status,
        chosen: Option<&Unit>,
        backend: &mut dyn Backend,
    ) {
        let face = style::face(ui.ctx());
        let open = self.page.open == Some(Open::Pins);
        const EACH: f32 = 14.0;
        let words = text(Role::Body, "Pins").color(face.ink_2);
        let words = egui::WidgetText::from(words).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        );
        let count = status.dio.as_ref().map_or(0, |d| d.pins.count_ones());
        let wide = 10.0 + words.size().x + 8.0 + count as f32 * EACH + 20.0;
        let (rect, by) = ui.allocate_exact_size(vec2(wide, TALL), Sense::click());
        wash(ui, rect, &by, open);
        let at = pos2(rect.left() + 10.0, rect.center().y - words.size().y / 2.0);
        let mut x = at.x + words.size().x + 8.0;
        ui.painter().galley(at, words, face.ink_2);
        let mut says = String::new();
        if let Some(dio) = &status.dio {
            for pin in (0..4).filter(|pin| dio.pins & (1 << pin) != 0) {
                let high = dio.read & (1 << pin) != 0;
                let out = dio.outputs & (1 << pin) != 0;
                let (top, foot) = (rect.center().y - 6.0, rect.center().y + 6.0);
                let y = if high { top } else { foot };
                let ink = if high { face.ink } else { face.ink_2 };
                let weight = if out { 3.0 } else { 1.5 };
                ui.painter()
                    .hline(x..=x + EACH - 4.0, y, Stroke::new(weight, ink));
                says += &format!(
                    "DIO{pin} {} {}\n",
                    if out { "drives" } else { "reads" },
                    if high { "high" } else { "low" }
                );
                x += EACH;
            }
        }
        chevron(ui, pos2(rect.right() - 12.0, rect.center().y), open);
        let by = named(by, "Pins").on_hover_text(says.trim_end());
        self.sheet(ui, &by, Open::Pins, "Pins", Stands::Under, |b, ui, _| {
            b.pins_sheet(ui, status, chosen, backend);
        });
    }

    fn pins_sheet(
        &mut self,
        ui: &mut Ui,
        status: &Status,
        chosen: Option<&Unit>,
        backend: &mut dyn Backend,
    ) {
        let face = style::face(ui.ctx());
        let Some(state) = &status.dio else {
            if let Some(why) = &status.dio_reason {
                quiet(ui, &why.to_string());
            }
            return;
        };
        egui::Grid::new("bench-pins")
            .num_columns(3)
            .spacing(vec2(space::M, space::S))
            .show(ui, |ui| {
                // On the standalone MCU-Link each pin is a group.
                for &group in state.groups.iter().filter(|&&g| g & state.pins != 0) {
                    let mut first = true;
                    for pin in (0..4u8).filter(|pin| group & state.pins & (1 << pin) != 0) {
                        let bit = 1 << pin;
                        let output = state.outputs & bit != 0;
                        let high = state.read & bit != 0;
                        ui.label(text(Role::Code, format!("DIO{pin}")).color(face.ink));
                        let send = |change: DioChange, backend: &mut dyn Backend| {
                            backend.send(Request::Bench(Command::Dio {
                                change,
                                confirmed: false,
                            }));
                        };
                        if output {
                            let level = switch(ui, &format!("DIO{pin} high"), high);
                            if level.on_hover_text("The level it drives.").clicked() {
                                send(
                                    DioChange {
                                        mask: bit,
                                        outputs: bit,
                                        levels: state.levels ^ bit,
                                    },
                                    backend,
                                );
                            }
                        } else {
                            let ink = if high { face.ink } else { face.ink_2 };
                            let words = if high { "high" } else { "low" };
                            ui.label(text(Role::Figures, words).color(ink));
                        }
                        if first {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let name = group_name(group);
                                for (words, out) in [("input", false), ("output", true)] {
                                    let on = output == out;
                                    let by = pill(ui, words, on);
                                    let by = named(by, &format!("{name} {words}"));
                                    if by.clicked() && !on {
                                        send(
                                            DioChange {
                                                mask: group,
                                                outputs: if out { group } else { 0 },
                                                levels: state.levels,
                                            },
                                            backend,
                                        );
                                    }
                                }
                            });
                        } else {
                            ui.label("");
                        }
                        first = false;
                        ui.end_row();
                    }
                }
            });
        ui.add_space(space::S);
        let place = match chosen.and_then(Unit::verge).and_then(|ours| ours.board) {
            Some(BoardKind::Plain) => {
                "They are J8's pads, left to right with the USB connector on the left, and work at \
                 3.3 V only. "
            }
            Some(BoardKind::Pro) => {
                "They are J19 pins 2 to 5. DIO0 to DIO2 change direction together. "
            }
            _ => "",
        };
        quiet(ui, &format!("{place}Inputs have pull-downs."));
    }

    /// How long a battery would last, which opens the shelf and shuts it.
    fn life(&mut self, ui: &mut Ui) {
        let mean = self.rhythm().and_then(|r| r.mean);
        let life = mean.map(|mean| battery_life(self.battery, mean));
        let words = life.as_deref().unwrap_or("Figures");
        // The shelf has it too.
        let bits: &[(&str, bool)] = if self.page.shelf {
            &[("Figures", false)]
        } else if life.is_some() {
            &[(words, true), ("on a battery", false)]
        } else {
            &[(words, false)]
        };
        let by = entry(ui, Some(Mark::Ruler), bits, false, self.page.shelf);
        let says = if self.page.shelf {
            "Hides the figures."
        } else {
            "Shows the figures."
        };
        if named(by, "Figures").on_hover_text(says).clicked() {
            self.page.shelf = !self.page.shelf;
        }
    }

    fn markers_entry(&mut self, ui: &mut Ui) {
        let total = self
            .answer_now()
            .and_then(|a| a.markers.list.as_ref().map(|page| page.total))
            .unwrap_or(0);
        if total == 0 && self.marker_losses() == 0 {
            return;
        }
        let words = if total == 1 { "marker" } else { "markers" };
        let count = total.to_string();
        let open = self.page.open == Some(Open::Markers);
        let by = entry(
            ui,
            Some(Mark::Note),
            &[(&count, true), (words, false)],
            true,
            open,
        );
        self.sheet(
            ui,
            &by,
            Open::Markers,
            "Markers",
            Stands::Under,
            |b, ui, _| {
                b.markers(ui);
            },
        );
    }

    fn probe(
        &mut self,
        ui: &mut Ui,
        units: &[Unit],
        chosen: Option<&Unit>,
        selected: &mut Option<String>,
    ) {
        let name = chosen.map_or_else(|| "Choose a probe".to_owned(), who);
        let open = self.page.open == Some(Open::Probe);
        let by = entry(ui, None, &[(&name, chosen.is_some())], true, open);
        let by = named(by, "Probe");
        self.sheet(ui, &by, Open::Probe, "Probe", Stands::Under, |b, ui, p| {
            b.probe_sheet(ui, p, units, chosen, selected);
        });
    }

    fn probe_sheet(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        units: &[Unit],
        chosen: Option<&Unit>,
        selected: &mut Option<String>,
    ) {
        let recording = self.recording();
        for unit in units {
            let on = chosen.is_some_and(|c| c.device.instance == unit.device.instance);
            let refused = refusal(unit).map(|(why, _)| why);
            let says = refused.clone().unwrap_or_else(|| what(unit));
            let can = on || (refused.is_none() && !recording);
            let by = ui
                .add_enabled_ui(can, |ui| option(ui, p, &who(unit), &says, on))
                .inner;
            if by.clicked() {
                *selected = Some(unit.device.instance.clone());
            }
        }
        if units.is_empty() {
            quiet(ui, "No probe is plugged in.");
        }
        let Some(unit) = chosen else { return };
        ui.add_space(space::S);
        sheet::group(ui, p, |ui| {
            if unit.takes_restart() && !self.stopped {
                let off = recording.then_some("Stop recording first.");
                let restart = Entry::new(Mark::Reset, "Restart the probe…").off(off);
                if restart.show(ui, p) {
                    self.asking = Some(Question::Restart);
                }
            }
            if let Some(status) = self.status.as_ref().filter(|s| s.connected && s.energy) {
                calibration(ui, status);
            }
        });
    }

    // Over the rows.

    /// What stands in the way, over the rows until it is gone.
    fn notices(
        &mut self,
        ui: &mut Ui,
        chosen: Option<&Unit>,
        refused: Option<(String, bool)>,
        backend: &mut dyn Backend,
    ) {
        let mut said: Vec<(String, bool)> = Vec::new();
        if self.stopped {
            said.push(("Not connected: the USB worker stopped.".to_owned(), false));
        }
        said.extend(refused);
        let update = self
            .status
            .as_ref()
            .is_some_and(|s| s.refused == Some(Refusal::Update));
        said.extend(self.notice.clone().map(|why| (why, update)));
        if let Some(status) = self.status.as_ref().filter(|s| s.connected) {
            // The notice of it says so as it happens, and goes.
            if self.notice.is_none()
                && let Some(EnergyTotal::Failed(_)) = status.total
            {
                let why = "The last recording broke off: the probe fell behind reading its \
                           samples. Recording again clears it.";
                said.push((why.to_owned(), false));
            }
        }
        said.extend(self.unpowered().map(|why| (why.to_owned(), false)));
        if let (Some(viewer), Some(channels)) = (self.viewer.clone(), self.channels.as_ref()) {
            if channels.high_range_only {
                let why = "This recording held the high range: currents under about 0.65 mA read \
                           unreliably.";
                said.push((why.to_owned(), false));
            }
            let (i, lanes) = (channels.i, channels.lanes.clone());
            let (lost, dio) = self.losses(&viewer, i, &lanes);
            if lost > 0 {
                said.push((format!("{lost} samples lost in this recording."), false));
            }
            if dio > 0 {
                said.push((self.dio_loss_words(&viewer, dio, &lanes), false));
            }
        }
        let gone = self
            .status
            .as_ref()
            .is_some_and(|s| !s.connected && s.refused.is_none());
        let reconnect = chosen.filter(|_| gone && !self.stopped && self.restarting.is_none());
        if said.is_empty() && reconnect.is_none() {
            return;
        }
        Frame::new()
            .inner_margin(Margin::symmetric(20, 10))
            .show(ui, |ui| {
                for (why, update) in said {
                    edged(ui, style::Status::Attention, &why);
                    if update {
                        self.update_offer(ui);
                    }
                }
                if let Some(unit) = reconnect
                    && outline(ui, "Reconnect", true).clicked()
                {
                    self.connection = None;
                    self.connect(unit, backend);
                }
            });
    }

    fn recording_rows(&mut self, ui: &mut Ui) {
        let (Some(viewer), Some(channels)) = (self.viewer.clone(), self.channels.as_ref()) else {
            return;
        };
        let p = palette(style::face(ui.ctx()));
        let traces: Vec<(usize, &str)> = [Quantity::Current, Quantity::Voltage, Quantity::Power]
            .into_iter()
            .filter(|q| self.page.rows.contains(q))
            .filter_map(|q| Some((channels.trace(q)?, q.word())))
            .collect();
        self.page
            .traces
            .retain(|t| traces.iter().any(|(c, _)| *c == t.channel));
        for (k, (channel, _)) in traces.iter().enumerate() {
            if self
                .page
                .traces
                .get(k)
                .is_none_or(|t| t.channel != *channel)
            {
                self.page.traces.insert(k, TraceState::new(*channel));
            }
        }
        let lanes = channels.lanes.clone();
        let under = channels.i.zip(channels.under).map(|(trace, channel)| Flag {
            trace,
            channel,
            word: Some("under range"),
        });
        let now = self.now();
        let mut extras = Extras::default();
        extras.marker_list = Some((self.marker_after, MARKER_PAGE));
        extras.successor_of = self.marker_selected;
        let notes = if viewer.recording(|r| r.annotated()) {
            Notes::Always
        } else {
            Notes::Never
        };
        let mut tools = CursorTools::default();
        tools.measure = channels.i.map(|_| self.page.shelf);
        let mut overview = Overview::default();
        overview.leads = self.page.trail.leads();
        let height = ui.available_height();
        let width = self.window_width();
        let has_trace = !traces.is_empty();
        let mut graph = Graph::traces(&viewer, &mut self.state, &p, &mut self.page.traces)
            .lanes(&lanes)
            .names(&traces)
            .flags(under.as_slice())
            .include_zero(true)
            .extras(extras)
            .notes(notes)
            .names_column(true)
            .overview(overview)
            .cursors(&mut self.cursors)
            .cursor_statistics(true)
            .cursor_tools(tools)
            .now(now)
            .motion(motion(ui.ctx()));
        graph = graph.reaches(height);
        // Pins alone share the height, up to where they'd look stretched.
        graph = if has_trace {
            graph.height(height)
        } else {
            graph.lanes_fill(height.min(420.0))
        };
        let response = ui.add(graph);
        self.shown = Graph::shown(&response);
        let Some(shown) = &self.shown else { return };
        if matches!(self.state.window, Window::At(_)) {
            let time = ui.input(|i| i.time);
            if let Some(left) = self.page.trail.see(&shown.target, time) {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(left + 0.02));
            }
        }
        let (corner, goes, tool) = (shown.corner, shown.goes, shown.tool);
        let clicked = shown.clicked_note.clone();
        if let Some(window) = goes.and_then(|to| self.page.trail.go(to)) {
            self.state.window = Window::At(window);
        }
        if tool == Some(CursorTool::Measure) {
            self.page.shelf = !self.page.shelf;
        }
        if let Some(clicked) = clicked
            && let Some(cursor) = clicked.cursor
        {
            self.pick_marker(cursor, clicked.id, width);
        }
        if let Some(corner) = corner {
            let name = corner.name;
            ui.scope_builder(UiBuilder::new().max_rect(name), |ui| {
                ui.horizontal_centered(|ui| self.recording_name(ui, name.width()));
            });
            ui.scope_builder(UiBuilder::new().max_rect(corner.lane), |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.rows_entry(ui);
                });
            });
        }
    }

    /// The recording's name, and under it what can be done with the recording.
    fn recording_name(&mut self, ui: &mut Ui, wide: f32) {
        let name = self.name();
        let name = name.trim_end_matches(".tickwave");
        let open = self.page.open == Some(Open::Recording);
        ui.set_max_width(wide);
        let by = entry(ui, None, &[(name, false)], true, open).on_hover_text(name);
        self.sheet(ui, &by, Open::Recording, name, Stands::Under, |b, ui, p| {
            b.recording_sheet(ui, p);
        });
    }

    fn recording_sheet(&mut self, ui: &mut Ui, p: &Palette) {
        let idle = self.io.is_none() && self.compactions.is_empty();
        let recording = self.recording() && self.live.is_some();
        let busy = recording.then_some("Once the recording stops.");
        let pairs = self.channels.as_ref().is_some_and(|c| c.i.is_some());
        let no_pairs = (!pairs).then_some("It needs a current, and this has pins only.");
        let comparing = self.compared.is_some();
        ui.spacing_mut().item_spacing.y = 0.0;
        let what = if self.selection().is_some() {
            "A to B"
        } else {
            "it"
        };
        if Entry::new(Mark::Save, "Save a copy as…")
            .off(busy)
            .waits(!idle)
            .show(ui, p)
            && let Some(from) = self.path.clone()
        {
            self.ask_file(ui.ctx(), FileAction::Save(from));
        }
        for (words, csv) in [("CSV…", true), ("sigrok, for PulseView…", false)] {
            let words = format!("Export {what} as {words}");
            let export = Entry::new(Mark::Send, &words)
                .off(busy.or(no_pairs))
                .waits(!idle);
            if export.show(ui, p)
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
        }
        let known = |w: &Whole| w.mean().is_some() && w.wake_ups.is_some();
        let whole = self.live.is_none() && self.whole.as_ref().is_some_and(known);
        let words = if comparing {
            "Stop comparing"
        } else {
            "Compare the next one with it"
        };
        let compare = Entry::new(Mark::Stack, words)
            .off(busy.or(no_pairs))
            .waits(!comparing && !whole);
        if compare.show(ui, p) {
            self.page.kept = self.whole_line().filter(|_| !comparing);
            self.compared = match (comparing, self.whole_figures(), self.rhythm()) {
                (false, Some(figures), Some(rhythm)) => Some(Kept { figures, rhythm }),
                _ => None,
            };
        }
        let discard = Entry::new(Mark::Bin, "Delete it…").off(busy).waits(!idle);
        if discard.show(ui, p) {
            self.asking = self.path.clone().map(Question::Discard);
        }
        ui.add_space(space::S);
        sheet::group(ui, p, |ui| {
            if Entry::new(Mark::File, "Open a file…")
                .waits(!idle)
                .show(ui, p)
            {
                self.ask_file(ui.ctx(), FileAction::Open);
            }
            ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                if self.kept_lines(ui, p, idle) {
                    ui.close();
                }
            });
        });
    }

    /// The recordings on this computer, one a line. Whether one was opened.
    fn kept_lines(&mut self, ui: &mut Ui, p: &Palette, idle: bool) -> bool {
        let face = style::face(ui.ctx());
        let mut open = None;
        for path in &self.recovered {
            if self.path.as_ref() == Some(path) {
                continue;
            }
            let wide = ui.available_width();
            let sense = if idle { Sense::click() } else { Sense::hover() };
            let (rect, by) = ui.allocate_exact_size(vec2(wide, LINE), sense);
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            wash(ui, rect.expand2(vec2(8.0, 0.0)), &by, false);
            let drawn = DRAWN.min(wide * 0.45);
            let small = self.page.small.get_mut(path).and_then(Option::as_mut);
            if let Some(small) = &small {
                let at = pos2(rect.right() - drawn - 16.0, rect.center().y);
                let long = si(small.seconds, "s");
                let font = Role::Figures.font();
                ui.painter()
                    .text(at, egui::Align2::RIGHT_CENTER, long, font, face.ink_2);
            }
            let words = egui::WidgetText::from(text(Role::Body, &*name).color(face.ink));
            let words = words.into_galley(
                ui,
                Some(egui::TextWrapMode::Truncate),
                wide - drawn - 90.0,
                egui::TextStyle::Body,
            );
            let at = pos2(rect.left(), rect.center().y - words.size().y / 2.0);
            ui.painter().galley(at, words, face.ink);
            let at = Rect::from_min_max(pos2(rect.right() - drawn, rect.top()), rect.max);
            if let Some(small) = small {
                small.paint(ui, at.shrink2(vec2(0.0, 8.0)), p);
            }
            if named(by, &name).clicked() {
                open = Some(path.clone());
            }
        }
        let opened = open.is_some();
        if let Some(path) = open {
            self.page.trail = Trail::default();
            self.open(path);
        }
        opened
    }

    /// What there is while no recording is open: the ones on this computer.
    fn recordings_list(&mut self, ui: &mut Ui) {
        let face = style::face(ui.ctx());
        let p = palette(face);
        let idle = self.io.is_none() && self.compactions.is_empty();
        let wide = (ui.available_width() - 40.0).min(LISTED);
        let side = (ui.available_width() - wide) / 2.0;
        let over = (ui.available_height() * 0.16).min(110.0);
        let most = (ui.available_height() - over - 130.0).max(LINE);
        ui.add_space(over);
        ui.horizontal(|ui| {
            ui.add_space(side);
            ui.vertical(|ui| {
                ui.set_width(wide);
                if self.path.is_some() {
                    quiet(ui, "Opening the recording…");
                    return;
                }
                let title = if self.recovered.is_empty() {
                    "No recordings yet"
                } else {
                    "Recordings on this computer"
                };
                ui.label(text(Role::Title, title).color(face.ink));
                ui.add_space(space::S);
                if self.recovered.is_empty() {
                    let status = self.status.as_ref().filter(|s| s.connected);
                    quiet(
                        ui,
                        match status {
                            Some(s) if s.energy => {
                                "Press Record, and what your board draws shows here as it comes in."
                            }
                            Some(_) => {
                                "Press Record, and what the pins do shows here as it comes in."
                            }
                            None => "They'll be listed here once you've made one.",
                        },
                    );
                    ui.add_space(space::S);
                }
                ScrollArea::vertical()
                    .max_height(most)
                    .min_scrolled_height(most)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        self.kept_lines(ui, &p, idle);
                    });
                ui.add_space(space::S);
                sheet::group(ui, &p, |ui| {
                    if Entry::new(Mark::File, "Open a file…")
                        .waits(!idle)
                        .show(ui, &p)
                    {
                        self.ask_file(ui.ctx(), FileAction::Open);
                    }
                });
            });
        });
    }

    /// Reads the listed recordings in small, on a thread of its own.
    fn draw_small(&mut self, ctx: &egui::Context) {
        if let Some(reading) = &self.page.reading {
            loop {
                match reading.try_recv() {
                    Ok((path, small)) => {
                        self.page.small.insert(path, small);
                    }
                    Err(TryRecvError::Empty) => return,
                    Err(TryRecvError::Disconnected) => break,
                }
            }
            self.page.reading = None;
        }
        let new: Vec<PathBuf> = self
            .recovered
            .iter()
            .filter(|path| !self.page.small.contains_key(*path))
            .filter(|path| self.recorded.as_ref() != Some(*path) || !self.writing)
            .cloned()
            .collect();
        if new.is_empty() {
            return;
        }
        let (send, reading) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for path in new {
                let small = Small::read(&path, DRAWN as u16);
                if send.send((path, small)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        self.page.reading = Some(reading);
    }

    fn rows_entry(&mut self, ui: &mut Ui) {
        let Some(channels) = &self.channels else {
            return;
        };
        if channels.i.is_none() {
            return;
        }
        let open = self.page.open == Some(Open::Rows);
        let by = entry(ui, Some(Mark::Plus), &[("Row", false)], false, open);
        self.sheet(ui, &by, Open::Rows, "Rows", Stands::Under, |b, ui, p| {
            for (quantity, says) in [
                (Quantity::Current, "What the board draws."),
                (
                    Quantity::Voltage,
                    "At the board, where the probe measures it.",
                ),
                (Quantity::Power, "Current times voltage."),
            ] {
                let on = b.page.rows.contains(&quantity);
                if tick(ui, p, quantity.word(), says, on).clicked() {
                    if on {
                        b.page.rows.retain(|q| *q != quantity);
                    } else {
                        b.page.rows.push(quantity);
                    }
                }
            }
        });
    }

    // The shelf: the figures.

    fn shelf(&mut self, ui: &mut Ui) {
        let face = style::face(ui.ctx());
        let edge = ui.max_rect().expand2(vec2(20.0, 12.0));
        ui.painter()
            .hline(edge.x_range(), edge.top(), Stroke::new(1.0, face.hair));
        let Some(answer) = self.answer_now() else {
            quiet(ui, "Reading…");
            return;
        };
        let (Some(whole), Some(rhythm)) = (self.whole_figures(), self.rhythm()) else {
            quiet(ui, "Reading…");
            return;
        };
        let Some(channels) = &self.channels else {
            return;
        };
        let of = |statistics: Option<&Statistics>| {
            let reading = statistics.map(|s| Reading::new(s, channels));
            SHELF.map(|name| {
                let value = READINGS.iter().find(|(n, _)| *n == name);
                let value = value.expect("a reading's name").1;
                reading.as_ref().map_or_else(|| "…".to_owned(), value)
            })
        };
        let mut rows = Vec::new();
        rows.extend(self.whole_line().map(|figures| Row {
            whose: "Recording",
            about: whole.about,
            rhythm: Some(rhythm),
            figures,
            note: whole.how,
        }));
        if let (Some(kept), Some(figures)) = (&self.compared, &self.page.kept) {
            let ratio = whole
                .mean
                .zip(kept.figures.mean)
                .map(|(now, then)| now / then);
            rows.push(Row {
                whose: "Compared",
                about: kept.figures.about.clone(),
                rhythm: Some(kept.rhythm),
                figures: figures.clone(),
                note: ratio.map_or_else(String::new, change),
            });
        }
        // The whole recording in view says nothing new.
        let window = answer.statistics.first();
        if window.is_some_and(|s| answer.extent.as_ref() != Some(&s.interval)) {
            rows.push(Row::part("In view", None, of(window)));
        }
        if let Some(selection) = self.selection() {
            let part = answer.statistics.get(1);
            let part = part.filter(|s| s.interval == selection);
            let rhythm = self.rhythm_of(&selection);
            rows.push(Row::part("A to B", rhythm, of(part)));
        }
        // Wake-ups have their columns once there are any.
        let wakes =
            (rows.iter()).any(|row| row.rhythm.is_some_and(|r| r.cycle.flatten().is_some()));
        let mut longest = None;
        let battery = &mut self.battery;
        let mut table = |ui: &mut Ui, sleeps: bool, figures: bool| {
            let id = ("shelf", sleeps, figures);
            egui::Grid::new(id)
                .spacing(vec2(space::M, 5.0))
                .show(ui, |ui| {
                    ui.label("");
                    if sleeps {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let name = label(ui, "Battery");
                            let field = egui::DragValue::new(battery).range(1.0..=1e6);
                            ui.add(field.max_decimals(1).suffix(" mAh"))
                                .labelled_by(name.id);
                        });
                        for (name, _) in RHYTHM.iter().filter(|_| wakes) {
                            label(ui, name);
                        }
                    }
                    if figures {
                        for name in SHELF {
                            label(ui, &sentence_case(name));
                        }
                    }
                    ui.end_row();
                    for row in rows.iter().filter(|row| figures || row.rhythm.is_some()) {
                        let whose = label(ui, row.whose);
                        let about = match (row.about.is_empty(), row.note.is_empty()) {
                            (true, _) => String::new(),
                            (_, true) => row.about.clone(),
                            _ => format!("{}\n{}", row.about, row.note),
                        };
                        if !about.is_empty() {
                            whose.on_hover_text(about);
                        }
                        if sleeps {
                            let shows = row.whose != "Compared";
                            if let Some(cycle) = row.sleeps(ui, *battery, shows, wakes) {
                                longest = Some(cycle);
                            }
                        }
                        if figures {
                            for words in &row.figures {
                                figure(ui, words, true);
                            }
                        }
                        if figures && row.whose == "Compared" {
                            ui.label(text(Role::Label, &row.note).color(face.ink_2));
                        }
                        ui.end_row();
                    }
                });
        };
        if !wakes || ui.available_width() >= ONE_TABLE {
            table(ui, true, true);
        } else {
            table(ui, true, false);
            ui.add_space(space::S);
            table(ui, false, true);
        }
        if let Some(cycle) = longest {
            self.show_longest(&cycle);
        }
    }

    /// The whole recording's figures, in the order of `SHELF`.
    fn whole_line(&self) -> Option<Line> {
        let (whole, channels) = (self.whole.as_ref()?, self.channels.as_ref()?);
        let over = |of: f64| (whole.measured > 0.0).then_some(of / whole.measured);
        let words = |value: Option<f64>, unit| value.map_or("…".to_owned(), |v| si(v, unit));
        Some([
            si(channels.seconds(whole.ticks.end - whole.ticks.start), "s"),
            words(whole.mean(), "A"),
            words(whole.least, "A"),
            words(whole.peak, "A"),
            words(over(whole.volt_seconds), "V"),
            words(over(whole.joules), "W"),
            si(whole.coulombs, "C"),
            si(whole.joules, "J"),
        ])
    }

    // Questions, each in a dialog.

    fn questions(&mut self, ui: &Ui, chosen: Option<&Unit>, backend: &mut dyn Backend) {
        let drive = self.status.as_ref().and_then(|s| s.confirm_dio);
        if self.off_confirm {
            let answer = ask(
                ui,
                "Turn off the target's supply?",
                "A recording is running. Your target loses its power.",
                "Turn off",
            );
            if let Some(yes) = answer {
                self.off_confirm = false;
                backend.send(Request::Bench(if yes {
                    Command::Supply {
                        on: false,
                        confirmed: true,
                    }
                } else {
                    Command::CancelSupply
                }));
            }
        } else if let Some(change) = drive {
            let group = group_name(change.mask);
            let lower = if self.status.as_ref().and_then(|s| s.board) == Some(BoardKind::Plain) {
                " J8 drives 3.3 V, which can damage a target that runs at a lower voltage."
            } else {
                ""
            };
            let words = format!(
                "Check that your target isn't driving it too. The probe can't detect that.{lower}"
            );
            let answer = ask(
                ui,
                &format!("Drive {group}?"),
                &words,
                &format!("Drive {group}"),
            );
            match answer {
                Some(true) => backend.send(Request::Bench(Command::Dio {
                    change,
                    confirmed: true,
                })),
                Some(false) => backend.send(Request::Bench(Command::CancelDio)),
                None => {}
            }
        } else if let Some(question) = self.asking.clone() {
            let (title, words, yes) = match (&question, chosen) {
                (Question::Restart, Some(unit)) => (
                    format!("Restart {}?", who(unit)),
                    "Its pins go back to inputs, a Pro's target supply turns off, and a recording \
                     ends."
                        .to_owned(),
                    "Restart",
                ),
                (Question::Restart, None) => {
                    self.asking = None;
                    return;
                }
                (Question::Discard(path), _) => (
                    "Delete this recording?".to_owned(),
                    format!(
                        "{} goes from your disk. It can't be undone.",
                        path.display()
                    ),
                    "Delete",
                ),
            };
            let Some(yes) = ask(ui, &title, &words, yes) else {
                return;
            };
            self.asking = None;
            match (yes, question, chosen) {
                (true, Question::Restart, Some(unit)) => self.restart = Some(unit.clone()),
                (true, Question::Discard(path), _) => self.discard(path),
                _ => {}
            }
        }
    }
}

/// Asks `title` in a dialog. `Some(true)` for `yes`, `Some(false)` for Back.
fn ask(ui: &Ui, title: &str, words: &str, yes: &str) -> Option<bool> {
    let p = palette(style::face(ui.ctx()));
    let shown = modal::show(
        ui.ctx(),
        &p,
        egui::Id::unique("bench-question"),
        460.0,
        |ui| {
            modal::title(ui, &p, title);
            ui.add(egui::Label::new(text(Role::Body, words).color(p.ink)).wrap());
            modal::buttons(ui, &["Back", yes], |ui| {
                let back = ui.button("Back").clicked();
                let yes = modal::primary(ui, &p, true, yes);
                if ui.memory(|m| m.focused().is_none()) {
                    yes.request_focus();
                }
                match (yes.clicked(), back) {
                    (true, _) => Some(true),
                    (_, true) => Some(false),
                    _ => None,
                }
            })
        },
    );
    shown.inner.or(shown.should_close().then_some(false))
}

// The page's own controls.

/// What a control the size of its words has in front of them.
enum Sign {
    Dot,
    Square,
}

fn named(by: Response, name: &str) -> Response {
    let (enabled, words) = (by.enabled(), name.to_owned());
    by.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, &words));
    by
}

/// A line between two things at the foot.
fn apart(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(17.0, TALL), Sense::hover());
    let line = Stroke::new(1.0, style::face(ui.ctx()).hair);
    ui.painter().vline(
        rect.center().x,
        rect.shrink2(vec2(0.0, 5.0)).y_range(),
        line,
    );
}

fn wash(ui: &Ui, rect: Rect, by: &Response, open: bool) {
    if open || by.hovered() || by.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(rect, 6.0, style::face(ui.ctx()).wash());
    }
    if by.has_focus() {
        let ring = Stroke::new(1.5, style::face(ui.ctx()).ink);
        ui.painter()
            .rect_stroke(rect, 6.0, ring, StrokeKind::Inside);
    }
}

fn chevron(ui: &Ui, at: egui::Pos2, open: bool) {
    let y = if open { -2.0 } else { 2.0 };
    let points = [at + vec2(-3.5, -y), at + vec2(0.0, y), at + vec2(3.5, -y)];
    let line = Stroke::new(1.4, style::face(ui.ctx()).ink_2);
    ui.painter().add(egui::Shape::line(points.to_vec(), line));
}

/// Words that can be pressed, with no edge until the pointer is on them. `true` beside a bit has it
/// as a figure.
fn entry(
    ui: &mut Ui,
    mark: Option<Mark>,
    bits: &[(&str, bool)],
    drops: bool,
    open: bool,
) -> Response {
    let face = style::face(ui.ctx());
    let mut job = egui::text::LayoutJob::default();
    for (k, (words, figure)) in bits.iter().enumerate() {
        let role = if *figure { Role::Figures } else { Role::Body };
        let lead = if k == 0 { 0.0 } else { 7.0 };
        let ink = if *figure || open || bits.len() == 1 {
            face.ink
        } else {
            face.ink_2
        };
        job.append(
            words,
            lead,
            egui::TextFormat {
                font_id: role.font(),
                color: ink,
                valign: egui::Align::Center,
                ..Default::default()
            },
        );
    }
    let before = if mark.is_some() {
        icons::ROOM + 7.0
    } else {
        0.0
    };
    let after = if drops { 16.0 } else { 0.0 };
    let room = (ui.available_width() - before - after - 20.0).max(20.0);
    let words = egui::WidgetText::from(job).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        room,
        egui::TextStyle::Body,
    );
    let size = vec2(20.0 + before + words.size().x + after, TALL);
    let (rect, by) = ui.allocate_exact_size(size, Sense::click());
    wash(ui, rect, &by, open);
    let mut x = rect.left() + 10.0;
    if let Some(mark) = mark {
        let at = pos2(x + icons::ROOM / 2.0, rect.center().y);
        icons::draw(ui.painter(), mark, at, face.ink_2);
        x += before;
    }
    let at = pos2(x, rect.center().y - words.size().y / 2.0);
    ui.painter().galley(at, words, face.ink);
    if drops {
        chevron(ui, pos2(rect.right() - 12.0, rect.center().y), open);
    }
    let all: Vec<&str> = bits.iter().map(|(words, _)| *words).collect();
    named(by, &all.join(" "))
}

/// The page's main action, filled with ink. `off` says why it can't be pressed.
fn main_button(ui: &mut Ui, words: &str, sign: Sign, off: Option<&str>) -> Response {
    let face = style::face(ui.ctx());
    let galley = egui::WidgetText::from(text(Role::Action, words)).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Button,
    );
    let size = vec2(galley.size().x + 40.0, TALL);
    let sense = if off.is_none() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, by) = ui.allocate_exact_size(size, sense);
    let ground = match (off, by.hovered()) {
        (Some(_), _) => face.raised,
        (None, true) => face.ink_2,
        (None, false) => face.ink,
    };
    let ink = if off.is_some() { face.ink_2 } else { face.page };
    ui.painter().rect_filled(rect, 6.0, ground);
    let at = pos2(rect.left() + 17.0, rect.center().y);
    match sign {
        Sign::Dot => {
            ui.painter().circle_filled(at, 4.5, ink);
        }
        Sign::Square => {
            let square = Rect::from_center_size(at, vec2(8.5, 8.5));
            ui.painter().rect_filled(square, 1.0, ink);
        }
    }
    let at = pos2(rect.left() + 28.0, rect.center().y - galley.size().y / 2.0);
    ui.painter()
        .galley_with_override_text_color(at, galley, ink);
    if by.has_focus() {
        let ring = Stroke::new(1.5, face.ink);
        ui.painter()
            .rect_stroke(rect.expand(2.5), 8.0, ring, StrokeKind::Outside);
    }
    let by = named(by, words);
    match off {
        Some(why) => by.on_hover_text(why),
        None => by,
    }
}

/// An on and off switch called `name`.
fn switch(ui: &mut Ui, name: &str, on: bool) -> Response {
    let face = style::face(ui.ctx());
    let (rect, by) = ui.allocate_exact_size(vec2(32.0, TALL), Sense::click());
    let track = Rect::from_center_size(rect.center(), vec2(32.0, 18.0));
    let (ground, edge, knob) = if on {
        (face.ink, face.ink, face.page)
    } else {
        (Color32::TRANSPARENT, face.rule, face.ink_2)
    };
    ui.painter().rect(
        track,
        9.0,
        ground,
        Stroke::new(1.0, edge),
        StrokeKind::Inside,
    );
    let x = if on {
        track.right() - 9.0
    } else {
        track.left() + 9.0
    };
    ui.painter()
        .circle_filled(pos2(x, track.center().y), 5.5, knob);
    if by.has_focus() || by.hovered() {
        let ring = Stroke::new(1.0, face.ink_2);
        ui.painter()
            .rect_stroke(track.expand(2.0), 11.0, ring, StrokeKind::Outside);
    }
    by.widget_info(|| WidgetInfo::selected(egui::Role::Switch, ui.is_enabled(), on, name));
    by
}

/// One of a few short choices in a row.
fn pill(ui: &mut Ui, words: &str, on: bool) -> Response {
    let face = style::face(ui.ctx());
    let ink = if on { face.page } else { face.ink };
    let galley = egui::WidgetText::from(text(Role::Body, words)).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    let (rect, by) = ui.allocate_exact_size(vec2(galley.size().x + 20.0, 24.0), Sense::click());
    if on {
        ui.painter().rect_filled(rect, 12.0, face.ink);
    } else {
        wash(ui, rect, &by, false);
        ui.painter()
            .rect_stroke(rect, 12.0, Stroke::new(1.0, face.hair), StrokeKind::Inside);
    }
    let at = rect.center() - galley.size() / 2.0;
    ui.painter()
        .galley_with_override_text_color(at, galley, ink);
    by.widget_info(|| WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, words));
    by
}

/// One of several, with what it means under it.
fn option(ui: &mut Ui, p: &Palette, words: &str, says: &str, on: bool) -> Response {
    line(ui, p, words, says, on, |ui, at, ink| {
        ui.painter().circle_stroke(at, 6.0, Stroke::new(1.3, ink));
        if on {
            ui.painter().circle_filled(at, 3.2, ink);
        }
    })
}

/// Shown or not, with what it is under it.
fn tick(ui: &mut Ui, p: &Palette, words: &str, says: &str, on: bool) -> Response {
    line(ui, p, words, says, on, |ui, at, ink| {
        let square = Rect::from_center_size(at, vec2(12.0, 12.0));
        ui.painter()
            .rect_stroke(square, 2.0, Stroke::new(1.3, ink), StrokeKind::Inside);
        if on {
            icons::sized(ui.painter(), (Mark::Done, 10.0), at, ink);
        }
    })
}

fn line(
    ui: &mut Ui,
    p: &Palette,
    words: &str,
    says: &str,
    on: bool,
    sign: impl FnOnce(&Ui, egui::Pos2, Color32),
) -> Response {
    let wide = ui.available_width();
    let laid = |rich: egui::RichText| {
        egui::WidgetText::from(rich).into_galley(
            ui,
            Some(egui::TextWrapMode::Wrap),
            wide - 24.0,
            egui::TextStyle::Body,
        )
    };
    let (words_, says_) = (laid(text(Role::Body, words)), laid(text(Role::Label, says)));
    let tall = words_.size().y + says_.size().y + 14.0;
    let (rect, by) = ui.allocate_exact_size(vec2(wide, tall), Sense::click());
    wash(ui, rect.expand2(vec2(8.0, 0.0)), &by, false);
    let dim = |ink: Color32| {
        if ui.is_enabled() {
            ink
        } else {
            ink.gamma_multiply(0.5)
        }
    };
    let top = rect.top() + 6.0;
    let at = pos2(rect.left() + 8.0, top + words_.size().y / 2.0);
    sign(ui, at, dim(if on { p.ink } else { p.ink_2 }));
    let under = top + words_.size().y + 1.0;
    ui.painter()
        .galley_with_override_text_color(pos2(rect.left() + 24.0, top), words_, dim(p.ink));
    ui.painter().galley_with_override_text_color(
        pos2(rect.left() + 24.0, under),
        says_,
        dim(p.ink_2),
    );
    by.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), on, words));
    by
}

fn quiet(ui: &mut Ui, words: &str) {
    let ink = style::face(ui.ctx()).ink_2;
    ui.add(egui::Label::new(text(Role::Body, words).color(ink)).wrap());
}

/// A figure that leads to what it is of.
fn link(ui: &mut Ui, words: &str) -> Response {
    let face = style::face(ui.ctx());
    let rich = text(Role::Figures, words).color(face.ink);
    let by = ui.add(egui::Label::new(rich).sense(Sense::click()));
    let y = by.rect.bottom() - 0.5;
    let ink = if by.hovered() || by.has_focus() {
        face.ink
    } else {
        face.ink_2
    };
    ui.painter()
        .hline(by.rect.x_range(), y, Stroke::new(1.0, ink));
    by.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn figure(ui: &mut Ui, words: &str, strong: bool) {
    let face = style::face(ui.ctx());
    let ink = if strong { face.ink } else { face.ink_2 };
    ui.label(text(Role::Figures, words).color(ink));
}

/// 25,000 as "25k".
fn thousands(rate: u32) -> String {
    if rate.is_multiple_of(1000) {
        format!("{}k", rate / 1000)
    } else {
        rate.to_string()
    }
}
