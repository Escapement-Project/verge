//! The figures under the graph: a row for the recording, one for the part of it that is in view or
//! between A and B, and one for the recording it is compared with.

use super::controls::*;
use super::page::Open;
use super::*;
use escapement_tickwave_egui::icons::Mark;
use escapement_tickwave_egui::sheet::{Entry, Stands};

/// The figures of a stretch, by their names in `READINGS`.
const FIGURES: [&str; 8] = [
    "duration", "mean", "min", "peak", "voltage", "power", "charge", "energy",
];
/// How wide the shelf has to be to say it all in one table.
const ONE_TABLE: f32 = 1480.0;
const LIFE: &str = "At the average current over whole wake-up periods. A part of one at the end \
                    would count its wake-up for all of it, or miss it.";
const WAKES: &str = "Found in the current once the recording has ended. A wake-up starts where it \
                     passes the recording's average, and ends halfway back to what the board draws \
                     in between. These are averages over all of them.";

/// What a row of the shelf is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Of {
    Recording,
    /// The recording this one is compared with.
    Compared,
    /// The part the graph shows.
    InView,
    /// The part between the cursors.
    AToB,
}

impl Of {
    pub(super) fn words(self) -> &'static str {
        match self {
            Self::Recording => "Recording",
            Self::Compared => "Compared",
            Self::InView => "In view",
            Self::AToB => "A to B",
        }
    }
}

/// A row of the shelf: what the board did over a recording or a part of one.
#[derive(Clone)]
pub(super) struct Row {
    pub(super) of: Of,
    /// Which recording it is or which part, and on which range it was read.
    pub(super) about: String,
    /// The current on average.
    mean: Option<f64>,
    /// None where there is nothing to say of how the board sleeps.
    rhythm: Option<Rhythm>,
    figures: Vec<String>,
    /// The seconds no sample covers.
    unmeasured: Option<f64>,
}

impl Row {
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
        figure(ui, life.as_deref().unwrap_or("–"));
        let mut asked = None;
        for (name, value) in wakes {
            match rhythm.cycle {
                None => figure(ui, "…"),
                Some(None) => figure(ui, "–"),
                Some(Some(cycle)) if *name == "Longest" && shows => {
                    let says = format!("Shows it, at {:.2} s.", cycle.longest_at);
                    let words = value(&cycle);
                    let by = link(ui, Role::Figures, &words).on_hover_text(says);
                    if named(by, &format!("{words}, show the longest")).clicked() {
                        asked = Some(cycle);
                    }
                }
                Some(Some(cycle)) => figure(ui, &value(&cycle)),
            }
        }
        asked
    }
}

/// A recording of pins' figures: how `long` it is, and how often each pin changed.
fn pin_line(long: String, changes: Option<Vec<u64>>) -> Vec<String> {
    let changes = changes.unwrap_or_default();
    std::iter::once(long)
        .chain(changes.iter().map(ToString::to_string))
        .collect()
}

impl Bench {
    pub(super) fn shelf(&mut self, ui: &mut Ui) {
        let face = style::face(ui.ctx());
        let edge = ui.max_rect().expand2(vec2(20.0, 12.0));
        ui.painter()
            .hline(edge.x_range(), edge.top(), Stroke::new(1.0, face.hair));
        let rows = self.shelf_rows();
        let (Some(whole), Some(channels)) = (rows.first(), &self.channels) else {
            ui.set_min_height(self.page.figures);
            quiet(ui, "Reading…");
            return;
        };
        let names: Vec<String> = if channels.i.is_some() {
            FIGURES.map(sentence_case).to_vec()
        } else {
            // Counted once the recording is finished.
            let pins = channels.pins.iter().filter(|_| self.live.is_none());
            let changes = pins.map(|pin| format!("{pin} changes"));
            std::iter::once("Duration".to_owned())
                .chain(changes)
                .collect()
        };
        // Wake-ups have their columns once there are any, and so has time that wasn't measured. A
        // window that follows a recording runs a little ahead of it.
        let sleeps = channels.i.is_some();
        let wakes =
            (rows.iter()).any(|row| row.rhythm.is_some_and(|r| r.cycle.flatten().is_some()));
        let missing = |row: &Row| row.unmeasured.is_some_and(|s| s > 0.0);
        let holes = missing(whole) || (self.live.is_none() && rows.iter().any(missing));
        // The part's row of wake-ups comes and goes only between drags, for the same reason.
        if !ui.input(|i| i.pointer.any_down()) {
            let part = rows.iter().find(|row| row.of == Of::AToB);
            self.page.part_sleeps = part.is_some_and(|row| row.rhythm.is_some());
        }
        let part_sleeps = self.page.part_sleeps;
        let sleeping = |row: &Row| match row.of {
            Of::AToB => part_sleeps,
            _ => row.rhythm.is_some(),
        };
        let note = (rows.iter().find(|row| row.of == Of::Compared))
            .and_then(|kept| Some(change(whole.mean? / kept.mean?)));
        let mut longest = None;
        let mut ends = None;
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
                            let name = label(ui, "Battery").on_hover_text(LIFE);
                            let field = egui::DragValue::new(battery).range(1.0..=1e6);
                            ui.add(field.max_decimals(1).suffix(" mAh"))
                                .labelled_by(name.id);
                        });
                        for (name, _) in RHYTHM.iter().filter(|_| wakes) {
                            label(ui, name).on_hover_text(WAKES);
                        }
                    }
                    if figures {
                        for name in &names {
                            label(ui, name);
                        }
                        if holes {
                            label(ui, "Unmeasured");
                        }
                    }
                    ui.end_row();
                    for row in rows.iter().filter(|row| figures || sleeping(row)) {
                        let words = row.of.words();
                        let whose = if row.of == Of::AToB && figures {
                            let by = named(link(ui, Role::Label, words), words);
                            ends = Some(by.clone());
                            by
                        } else {
                            label(ui, words)
                        };
                        if !row.about.is_empty() {
                            whose.on_hover_text(&row.about);
                        }
                        if sleeps {
                            let shows = row.of != Of::Compared;
                            if let Some(cycle) = row.sleeps(ui, *battery, shows, wakes) {
                                longest = Some(cycle);
                            }
                        }
                        if figures {
                            for words in &row.figures {
                                figure(ui, words);
                            }
                            if holes {
                                let (words, ink) = match row.unmeasured {
                                    Some(s) if s > 0.0 => (si(s, "s"), face.attention_ink),
                                    Some(_) => ("none".to_owned(), face.ink_2),
                                    None => (String::new(), face.ink),
                                };
                                ui.label(text(Role::Figures, words).color(ink));
                            }
                            if let Some(note) = note.as_ref().filter(|_| row.of == Of::Compared) {
                                ui.label(text(Role::Label, note).color(face.ink_2));
                            }
                        }
                        ui.end_row();
                    }
                });
        };
        if !wakes || ui.available_width() >= ONE_TABLE {
            table(ui, sleeps, true);
        } else {
            table(ui, true, false);
            ui.add_space(space::S);
            table(ui, false, true);
        }
        self.page.figures = ui.min_rect().height();
        if let Some(cycle) = longest {
            self.show_longest(&cycle);
        }
        if let Some(by) = ends {
            self.sheet(ui, &by, Open::Ends, "A and B", Stands::Under, |b, ui, p| {
                b.ends_sheet(ui, p);
            });
        }
    }

    /// The shelf's rows, the whole recording first; none until it is read.
    pub(super) fn shelf_rows(&mut self) -> Vec<Row> {
        let (Some(answer), Some(whole)) = (self.answer_now(), self.whole_row()) else {
            return Vec::new();
        };
        let mut rows = vec![whole];
        let pairs = self.channels.as_ref().is_some_and(|c| c.i.is_some());
        rows.extend(self.compared.clone().filter(|_| pairs).map(|kept| Row {
            of: Of::Compared,
            ..kept
        }));
        // One part, whichever: a row that came with B would move the graph under the drag that
        // places it.
        if let [Some(a), Some(b)] = self.cursors.ticks() {
            let part = a.min(b)..a.max(b);
            let read = answer.statistics.get(1).filter(|s| s.interval == part);
            rows.extend(self.part(Of::AToB, &part, read));
        } else if let Some(window) = answer.statistics.first() {
            // What the window shows beside the recording is no part of it.
            let all = answer.extent.clone().unwrap_or(window.interval.clone());
            let from = window.interval.start.max(all.start);
            let seen = from..window.interval.end.min(all.end).max(from);
            let mut part = self.part(Of::InView, &seen, Some(window));
            if let Some(part) = &mut part
                && seen == all
            {
                part.figures.fill(String::new());
                part.figures[0] = "all of it".to_owned();
                part.unmeasured = None;
            }
            rows.extend(part);
        }
        rows
    }

    /// The row of `part` of the recording, from what was `read` of it.
    fn part(&mut self, of: Of, part: &Range<i64>, read: Option<&Statistics>) -> Option<Row> {
        let range = self.read_on(part);
        let changes = self.pin_changes(part);
        let channels = self.channels.as_ref()?;
        let long = si(channels.seconds(part.end - part.start), "s");
        let reading = read.map(|s| Reading::new(s, channels));
        let current = reading.as_ref().and_then(|r| r.current);
        let figures = if channels.i.is_none() {
            pin_line(long, changes)
        } else if part.is_empty() {
            vec!["–".to_owned(); FIGURES.len()]
        } else {
            let value = |name| {
                if name == "duration" {
                    return long.clone();
                }
                let value = READINGS.iter().find(|(n, _)| *n == name);
                let value = value.expect("a reading's name").1;
                reading.as_ref().map_or_else(|| "…".to_owned(), value)
            };
            FIGURES.map(value).to_vec()
        };
        let [from, to] = [part.start, part.end].map(|at| marker_time(channels.seconds(at)));
        let how = how(range, channels);
        Some(Row {
            of,
            about: [format!("{from} to {to}"), how].join("\n"),
            mean: current.and_then(ChannelStatistics::mean),
            rhythm: (of == Of::AToB).then(|| self.rhythm_of(part)).flatten(),
            figures,
            // Time outside the recording counts too: the duration is all of the part.
            unmeasured: current.map(|c| c.unmeasured(part, part).as_f64() / channels.rate),
        })
    }

    /// The whole recording's row.
    pub(super) fn whole_row(&mut self) -> Option<Row> {
        let about = self.name();
        if self.channels.as_ref()?.i.is_none() {
            let extent = self.answer_now()?.extent.clone()?;
            let changes = self.pin_changes(&extent);
            let channels = self.channels.as_ref()?;
            let long = si(channels.seconds(extent.end - extent.start), "s");
            return Some(Row {
                of: Of::Recording,
                about,
                mean: None,
                rhythm: None,
                figures: pin_line(long, changes),
                unmeasured: None,
            });
        }
        let (whole, channels) = (self.whole.as_ref()?, self.channels.as_ref()?);
        let over = |of: f64| (whole.measured > 0.0).then_some(of / whole.measured);
        let words = |value: Option<f64>, unit| value.map_or("…".to_owned(), |v| si(v, unit));
        let long = channels.seconds(whole.ticks.end - whole.ticks.start);
        let missing = long - whole.measured;
        Some(Row {
            of: Of::Recording,
            about: [about, how(whole.read_on, channels)].join("\n"),
            mean: whole.mean(),
            rhythm: self.rhythm(),
            figures: vec![
                si(long, "s"),
                words(whole.mean(), "A"),
                words(whole.least, "A"),
                words(whole.peak, "A"),
                words(over(whole.volt_seconds), "V"),
                words(over(whole.joules), "W"),
                si(whole.coulombs, "C"),
                si(whole.joules, "J"),
            ],
            // Less than a tick is what the sums round off.
            unmeasured: Some(if missing * channels.rate < 1.0 {
                0.0
            } else {
                missing
            }),
        })
    }

    /// Where A and B stand, to be typed exactly.
    pub(super) fn ends_sheet(&mut self, ui: &mut Ui, p: &Palette) {
        let (Some(channels), [Some(a), Some(b)]) = (&self.channels, self.cursors.ticks()) else {
            return;
        };
        let mut ends = [a.min(b), a.max(b)].map(|at| channels.seconds(at));
        let mut typed = false;
        egui::Grid::new("bench-ends")
            .num_columns(2)
            .spacing(vec2(space::M, space::S))
            .show(ui, |ui| {
                for (name, end) in ["From", "To"].into_iter().zip(&mut ends) {
                    let name = label(ui, name);
                    let field = egui::DragValue::new(end).speed(0.001).max_decimals(6);
                    let field = ui.add(field.suffix(" s")).labelled_by(name.id);
                    typed |= field.changed();
                    ui.end_row();
                }
            });
        if typed {
            let [a, b] = ends.map(|at| channels.ticks(at));
            place(&mut self.cursors, a.min(b)..a.max(b));
        }
        ui.add_space(space::S);
        let part = self.cursors.stretch();
        let none = part.is_none().then_some("A and B stand at the same time.");
        if Entry::new(Mark::Find, "Zoom to it").off(none).show(ui, p)
            && let Some(part) = part
        {
            self.state.window = Window::At(part);
        }
        if Entry::new(Mark::Shut, "Take A and B away").show(ui, p) {
            self.cursors.clear();
        }
    }
}
