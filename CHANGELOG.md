# Changelog

All notable changes to verge and verge-gui are documented here. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.0.0/), and verge follows
[Semantic Versioning](https://semver.org/spec/v2.0.0.html): before 1.0, a minor version can break
compatibility.

## [Unreleased]

## [0.6.0] - 2026-12-31

### Added

- `verge energy show FILE` says what a recording holds: the average current, the current asleep and
  awake, how often the board wakes and what each pin did. `--battery 220mAh` adds how long that
  lasts, and `--max-mean 250uA` ends with exit status 4 if the average is over it. It warns about a
  recording that broke off, or that was read under range too often to trust.
- `verge energy record` ends with the figures for the current, if it wrote a tickwave recording.
- `verge batch --record list.csv` writes a list of the finished probes for a spreadsheet. In
  verge-gui, "Save list…" on the Batch page does the same.
- verge-gui notices when you plug a probe in or pull it out. The probe you had picked stays picked
  when it comes back.
- `verge update` and verge-gui's Probes page say when an update replaces NXP's firmware, how to go
  back, and that the serial number changes.
- In verge-gui you measure between two flags, A and B. Click where the interval starts and where it
  ends, or hold Shift and drag, and drag a flag to move it. Over a pin's row it snaps to a change
  close by, so you can measure a pulse exactly.
- verge-gui's graph can show the current, the voltage and the power at the same time.
- verge-gui lists the recordings on your computer with their length and a small picture of each.
- A recording of the DIO pins alone says in verge-gui how often each pin changed.

### Changed

- `verge energy record` and `watch` refuse `--rate` and `--range` while a capture runs. The capture
  keeps its own, so the recording had another rate than you asked for, and only `--range` was
  mentioned.
- Bench in verge-gui has a new layout. The graph has the whole width of the window, with a strip
  over it that shows all of the recording in small, and buttons that go back to what you saw before.
  The figures are a table under the graph, and what the probe does is along the bottom.
- Record in verge-gui starts at the first press. What it does to the probe is written where you set
  the rate.
- verge-gui works out battery life and wake-ups from the whole recording, whatever part of it the
  graph shows. They used to change with the zoom. The stretch between A and B has its own if the
  board wakes twice in it.
- The average of a recording covers whole wake-up periods, in `verge` and verge-gui. A recording
  that stopped partway through one counted a wake-up too many or too few, which moved the battery
  life.
- `verge batch` and verge-gui's Batch page say before they start that NXP's firmware is replaced,
  how to go back, and that serial numbers change.
- Compare in verge-gui sets whole recordings against each other, with the sleep, wake-ups and
  battery life of both.
- verge-gui shows the current asleep and awake, and the longest wake-up. Press its time to go to it.
- verge-gui opens a recording whole.
- verge-gui has one switch for day and night, in place of Day, Night and Desktop. It follows your
  desktop until you press it, and again once you switch back to what the desktop has.
- Buttons in verge-gui are filled, so they stand out from the text around them.
- `verge update` asks once, before it downloads anything. It asked again before the flash, and still
  does if the probe can't say which board it is.
- `verge batch` counts each probe once. It ends with status 1 and names the probes if any was
  skipped, failed or still has its jumper to come off. The record names the image that was flashed.
- verge-gui's button says "Install Verge v0.3.0" over NXP's firmware, and "Go back to v0.3.0" on a
  probe with a newer build. A batch says "Up to date" for a probe that already runs the image.
- When a flash fails, `verge` starts with how to flash the probe again. `verge list` names the
  command for a probe in ISP mode.

### Fixed

- A batch that tells you to fit the ISP jumper takes that probe when you plug it in again, tells you
  when to take the jumper off, and counts it once it runs the new firmware. It used to refuse it.
- A program for your own board is refused in plain words, with what to load it with. It was refused
  with addresses.
- After a flash with the jumper fitted, verge-gui gives the same steps as before it.
- Files saved or exported from verge-gui always have their ending. On Linux a recording saved
  without one couldn't be opened again. The dialogs suggest a name, with the times of A and B in it.
- Exporting over a file you chose to replace works. It said the file existed.
- If you unplug a probe while verge-gui records, it says so, and that the recording so far is kept. It
  showed a message about the bus.
- `verge energy record` fails if the voltage was 0 V from start to end, and says so if the Pro's
  supply is off. It used to report 0 J and succeed. `watch` says it on the screen, and verge-gui
  over the graph.
- `verge energy record` and `verge dio record` fail if the recording ended early, because the
  capture failed or another program ended it. They said so and exited with 0.
- `verge energy latest` and `total` fail if there is no capture to read.
- Opening a recording in verge-gui while `verge`, or a second window, was still recording it cut the
  recording short, and nothing said so. verge-gui now leaves the file alone and tells you.
- verge-gui leaves no empty band over the graph of a recording without markers.
- The log in verge-gui opens from the top of the window. Its button was cut off at the bottom edge.

## [0.5.0] - 2026-12-25

### Added

- `verge list` and verge-gui name each probe's serial ports and, on a Pro, the connector each is on.
- verge-gui shows the average current, the peak and the energy above the graph, for the part you see
  or select. It also says which current range read it, and what the range jumpers were set to.
- verge-gui finds the times your board woke up: how often, for how long, and the charge each took. It
  also works out how long a battery lasts at the average current.
- Compare in verge-gui keeps a recording's figures over the graph while you open another one, and says
  how much the average current changed.
- When a recording lost some DIO changes, verge-gui says when that was and for how long.

### Changed

- `verge list` exits with status 1 if no probe is attached, if it couldn't ask one what it runs, or
  if another program holds one.
- Times in a CSV count from the start of the recording, as they do in the graph. If the recording
  joined a capture that was already running, they used to count from the start of the capture.

### Fixed

- verge-gui keeps recording while the disk stalls. A stall of about a second used to end the
  recording.

## [0.4.0] - 2026-12-24

### Added

- An archive for Linux on 64-bit ARM, such as a Raspberry Pi with a 64-bit system.
- The Linux archives hold the udev rules that let your user open the probe, over SSH and on a CI
  runner too.

### Changed

- `--file`, and a file picked in verge-gui, has to be Verge or NXP's firmware. A program for your own
  chip used to replace the probe's firmware. `--force`, or "Flash anyway" in verge-gui, installs
  another firmware for the probe.
- Messages name the ISP jumper: J3 on the standalone MCU-Link, J4 on the MCU-Link Pro.

### Fixed

- When a capture is cut short, as when the probe is unplugged, the DIO pins' levels over its last
  samples are marked unknown. They used to read as known, though the last edges may not have
  arrived. This covers recordings, exports, and captures written straight to CSV or a sigrok session.

## [0.3.0] - 2026-12-23

cJTAG needs the Verge firmware v0.3.0. The rest works with v0.2.1 too.

### Added

- In verge-gui, dragging along the graph's time axis selects an interval, and so does dragging
  across the graph with Shift held.
- The graph takes the keyboard: ← and → move along time, ↑ and ↓ zoom, and Home shows the whole
  recording.
- The rows of a graph with a trace and DIO lanes have handles that set their heights.

### Changed

- Scrolling over verge-gui's graph zooms, where it moved along time. Drag the graph, or scroll with
  Shift held, to move.
- The graph's vertical axis moves and zooms only with Fit Y off.
- Markers show in a lane above the graph's rows, not as lines across them. The marker you pick has
  its line across the rows. You can pick one in the lane as well as in the list.
- In verge-gui, the ring around the control that has the keyboard's focus shows once you press a
  key, and hides when you click. A text field you type in always has it.

### Fixed

- Save as in verge-gui's Bench refuses the open recording's own file. Choosing it used to empty the
  recording.
- On macOS, verge-gui's window keeps updating while one of Bench's file dialogs is open.

## [0.2.0] - 2026-12-23

cJTAG needs the Verge firmware v0.3.0. The rest works with v0.2.1 too.

### Added

- verge-gui has Day, Night and Desktop beside About: Day and Night keep the window light or dark,
  and Desktop follows the desktop's setting. The choice is kept for the next launch.
- verge recognises a probe running the J-Link firmware that LinkServer ships for the MCU-Link, by
  its USB ID, and lists the ISP jumper as its way to an update. `verge isp enter` refuses it with
  the same advice, and a batch leaves it out.
- verge-gui's graph reads the row under the pointer. On the trace it gives the value there, or the
  range a column covers, with "under range" where those samples read under range. On a DIO lane
  it gives the pulse's level and width, then its period, duty and frequency.

### Changed

- `verge read --protocol cjtag` speaks the cJTAG commands of the Verge firmware v0.3.0. On an older
  build it stops and says to update the probe.

### Fixed

- verge-gui's About window shows its scroll bar at the window's edge, not beside the text.
- verge-gui's main view shows its scroll bar at the window's edge.

## [0.1.1] - 2026-12-01

Works with the Verge firmware v0.2.0, and with v0.1.0.

### Changed

- Help and docs show probe serial numbers starting with `EV`, as firmware v0.2.0 reports them.
- `verge dio record` and verge-gui's DIO panel no longer mention a bench tool's command marker.
  Firmware v0.2.0 has none.

## [0.1.0] - 2026-11-19

The first release.

[Unreleased]: https://github.com/Escapement-Project/verge/compare/v0.6.0...HEAD
[0.6.0]: https://github.com/Escapement-Project/verge/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/Escapement-Project/verge/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/Escapement-Project/verge/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/Escapement-Project/verge/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/Escapement-Project/verge/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/Escapement-Project/verge/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/Escapement-Project/verge/releases/tag/v0.1.0
