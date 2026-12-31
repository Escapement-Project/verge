//! The Bench page, arranged as tickwave's viewer is: the recording's rows with what they read beside
//! their names, all of it as a strip on top, and its figures in a shelf. The foot is the probe:
//! recording, the target's supply, the pins, and which probe it is. What a control needs explained
//! or asked stands in the sheet it opens.

use super::controls::*;
use super::*;
use egui::{Rect, Response, Sense, TextWrapMode, UiBuilder, WidgetInfo, pos2};
use escapement_tickwave_egui::icons::Mark;
use escapement_tickwave_egui::sheet::{self, Entry, Sheet, Stands};
use escapement_tickwave_egui::view::{Cache, Drawn, Query};
use escapement_tickwave_egui::{
    CursorTool, CursorTools, Goes, Overview, SmallRecording, TraceState,
};
use std::collections::HashMap;

/// The foot's height, as tickwave's.
const FOOT: f32 = 44.0;
/// The widest the list of recordings gets while none is open.
const LISTED: f32 = 720.0;
/// How tall a recording is in that list, and how wide it is drawn.
const LINE: f32 = 44.0;
const DRAWN: f32 = 300.0;
/// How long a window rests before Back goes to it.
const RESTS: f64 = 0.4;

/// Why this probe records no current.
fn pins_only(status: &Status) -> Option<&'static str> {
    Some(match status.board {
        _ if status.energy => return None,
        Some(BoardKind::Pro) => {
            "This Pro has no measuring circuit fitted, so it records its pins only."
        }
        _ => {
            "A standalone MCU-Link records its DIO pins. Measuring current and powering your board \
             need a Pro."
        }
    })
}

/// What drops down from a control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Open {
    /// The recording, by its name.
    Recording,
    Rows,
    /// How the next recording is made.
    Settings,
    Pins,
    Probe,
    Markers,
    /// Where A and B stand.
    Ends,
}

/// What the page keeps from frame to frame.
pub(super) struct Page {
    pub(super) open: Option<Open>,
    /// The quantities with a row.
    rows: Vec<Quantity>,
    pub(super) traces: Vec<TraceState>,
    pub(super) shelf: bool,
    /// How tall the shelf's figures were, which it keeps while the next recording's are read.
    pub(super) figures: f32,
    /// Whether A to B has a row of wake-ups.
    pub(super) part_sleeps: bool,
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
            figures: 0.0,
            part_sleeps: false,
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
        if self.page.shelf && self.viewer.is_some() && self.channels.is_some() {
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
    pub(super) fn sheet(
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
            crate::app::at_the_end(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if self.channels.is_some() {
                    self.markers_entry(ui);
                    self.life(ui);
                    apart(ui);
                }
                self.probe(ui, units, chosen, selected);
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
        if !status.energy {
            return;
        }
        if status.capturing {
            let rate = status
                .running_rate
                .map(|rate| format!(" at {}/s", thousands(rate)));
            let words = format!("Started elsewhere{}", rate.unwrap_or_default());
            ui.add_space(8.0);
            ui.label(text(Role::Body, words).color(face.ink_2));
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
        let by = valued(by, "How to record", &words);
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
        let words = laid(ui, words, TextWrapMode::Extend, 0.0);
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
        let says = says.trim_end();
        let by = valued(by, "Pins", &says.replace('\n', ", ")).on_hover_text(says);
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
                quiet(ui, &format!("{why} A recording has none either."));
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
        let by = valued(by, "Figures", life.as_deref().unwrap_or_default());
        if by.on_hover_text(says).clicked() {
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
        // In a small window the count stands alone.
        let bits = [(&*count, true), (words, false)];
        let shown = if ui.available_width() < 370.0 { 1 } else { 2 };
        let by = entry(ui, Some(Mark::Note), &bits[..shown], true, open);
        let by = named(by, &format!("{count} {words}"));
        self.sheet(
            ui,
            &by,
            Open::Markers,
            "Markers",
            Stands::Under,
            |b, ui, p| {
                b.markers_sheet(ui, p);
            },
        );
    }

    fn markers_sheet(&mut self, ui: &mut Ui, p: &Palette) {
        let (Some(answer), Some(channels)) = (self.answer_now(), self.channels.as_ref()) else {
            return;
        };
        let Some(page) = answer.markers.list.as_ref() else {
            return;
        };
        let losses = self.marker_losses();
        if losses > 0 {
            let words = format!(
                "The probe lost markers {}. Some are missing.",
                times(losses)
            );
            edged(ui, style::Status::Attention, &words);
            ui.add_space(space::S);
        }
        let mut picked = None;
        ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for marker in &page.entries {
                let a = &marker.annotation;
                // The probe lost markers just before this one.
                if a.kind.as_deref() == Some("marker-after-loss") {
                    let words = text(Role::Label, "Markers lost here").color(p.attention_ink);
                    ui.label(words);
                }
                let at = marker_time(channels.seconds(marker.cursor.tick));
                let number = a.values.as_ref().and_then(|v| v.get("number")).cloned();
                let on = self.marker_selected == Some(marker.cursor);
                let says: Vec<String> = number.into_iter().chain(a.label.clone()).collect();
                if marker_line(ui, &at, &says.join(" · "), on).clicked() {
                    picked = Some((marker.cursor, a.id.clone()));
                }
            }
        });
        if let Some((cursor, id)) = picked {
            self.pick_marker(cursor, id, self.window_width());
        }
        let next = page.next;
        let successor = answer
            .markers
            .successor
            .as_ref()
            .filter(|(of, _)| Some(*of) == self.marker_selected);
        ui.add_space(space::S);
        sheet::group(ui, p, |ui| {
            let off = match (self.marker_selected, successor) {
                (None, _) => Some("Pick a marker first."),
                (_, Some((_, None))) => Some("It is the last one."),
                _ => None,
            };
            let measure = Entry::new(Mark::Ruler, "Measure from it to the next one").off(off);
            if measure.show(ui, p)
                && let (Some(start), Some((_, Some(end)))) = (self.marker_selected, successor)
            {
                self.select(start.tick..end.cursor.tick);
            }
            if next.is_some() {
                let words = format!("Show the next {MARKER_PAGE}");
                if Entry::new(Mark::After, &words).show(ui, p) {
                    self.marker_after = next;
                }
            }
            if self.marker_after.is_some()
                && Entry::new(Mark::Before, "Back to the first ones").show(ui, p)
            {
                self.marker_after = None;
            }
        });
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
        let by = valued(by, "Probe", &name);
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
        let status = self.status.as_ref().filter(|s| s.connected);
        if let Some(why) = status.and_then(pins_only) {
            quiet(ui, why);
            ui.add_space(space::S);
        }
        if let Some(EnergyTotal::Total(total) | EnergyTotal::Failed(total)) =
            status.and_then(|s| s.total.as_ref())
        {
            let energy = si(total.energy_nanojoules as f64 * 1e-9, "J");
            let samples = total.integrated_pairs;
            let words = format!("It has counted {energy} over {samples} samples since the start.");
            quiet(ui, &words);
            ui.add_space(space::S);
        }
        sheet::group(ui, p, |ui| {
            if unit.takes_restart() && !self.stopped {
                let off = recording.then_some("Stop recording first.");
                let restart = Entry::new(Mark::Reset, "Restart the probe…").off(off);
                if restart.show(ui, p) {
                    self.asking = Some(Question::Restart);
                }
            }
            if let Some(status) = status.filter(|s| s.energy) {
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
        // As wide as the names and the graph are.
        let margin = Margin {
            left: 10,
            ..Margin::symmetric(0, 10)
        };
        Frame::new().inner_margin(margin).show(ui, |ui| {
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
        tools.measure = Some(self.page.shelf);
        let mut overview = Overview::default();
        overview.leads = self.page.trail.leads();
        let height = ui.available_height();
        let (before, width) = (self.state.window.clone(), self.window_width());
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
            // The graph zooms in on it. Here it moves to the middle, as from the list.
            self.state.window = before;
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
        if let Some(path) = &self.path {
            let read = (self.whole.as_ref().zip(self.channels.as_ref()))
                .map(|(whole, channels)| how(whole.read_on, channels))
                .filter(|how| !how.is_empty())
                .map_or_else(String::new, |how| format!("\n{how}"));
            quiet(ui, &format!("{}{read}", path.display()));
            ui.add_space(space::S);
        }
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
            self.compared = self.whole_row().filter(|_| !comparing);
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
            let words = text(Role::Body, &*name).color(face.ink);
            let words = laid(ui, words, TextWrapMode::Truncate, wide - drawn - 90.0);
            let at = pos2(rect.left(), rect.center().y - words.size().y / 2.0);
            ui.painter().galley(at, words, face.ink);
            let at = Rect::from_min_max(pos2(rect.right() - drawn, rect.top()), rect.max);
            if let Some(small) = small {
                small.paint(ui, at.shrink2(vec2(0.0, 8.0)), p);
            }
            let by = by.on_hover_text(path.display().to_string());
            by.widget_info(|| WidgetInfo::labeled(egui::Role::Button, idle, &*name));
            if by.clicked() {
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
                    if let Some(why) = status.and_then(pins_only) {
                        quiet(ui, why);
                        ui.add_space(space::S);
                    }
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
            let them = match change.mask.count_ones() {
                1 => "it",
                _ => "them",
            };
            let words = format!(
                "Check that your target isn't driving {them} too. The probe can't detect \
                 that.{lower}"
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
