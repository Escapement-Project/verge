# Energy readings in detail

How the Pro measures, how far to trust the numbers, and what's in a recording. To wire it up and
take a reading, start with [Measure your board's current](measure-current.md).

## What the probe measures

The probe measures the current that flows from J9 pin 1 to pin 3, whatever supplies it, and the
voltage on your board's side. It reads both together as one sample, at a steady rate of 1 to 100,000
a second, and adds each sample's energy to a running total.

The capture runs in the probe, not in verge, from `start` until `stop`, the next start or a restart.
verge talks to it over a second USB interface, Verge Aux, which debuggers leave alone. That's why
you can measure and debug at the same time.

The total counts only the time the probe was measuring. It leaves out short pauses, such as when the
probe times a new debug connection at a fast clock. A stopped capture keeps its total until the next
start or a restart.

## How accurate it is

The probe's 3.0 V reference sets the scale of every reading: within 0.5%, and another 100 ppm for
each °C. On top of that:

| J16 to J18 set to | Low range | High range |
| --- | --- | --- |
| 350 mA | 1% | 5% |
| 50 mA | 1% | 1% |

Those are NXP's figures. A sleeping board is read on the low range, so 1% is the figure for its
current.

On the Pro we measured, the high range of the 350 mA setting is where to be careful:

- Under 2 mA, the high range reads 3 to 4% high. That's no concern in an `auto` capture, which reads
  such currents on the low range.
- A board at 1.8 V reads about 3% high, because the probe calibrates at 3.3 V. In the 50 mA setting
  it's 0.35%.
- Its scale can shift from one start to the next, and the contact of J17's jumper is part of it. The
  probe calibrates as it starts, so restart it after moving J16 to J18.
- Rarely, that calibration comes out high: once in more than twenty starts, by 19%.
  `verge energy calibration` shows it as every high-range code up by the same factor, with no jumper
  moved. Restart the probe to calibrate again.

## The two current ranges

The probe has a sensitive low range and a high range. `--range` says how a capture uses them.

**`auto`**, the default, switches between them as the current moves. The low range reads down to
tens of nA, which is what a sleeping board needs. But each switch disturbs the reading:

- When the current falls, the probe moves to the low range within about 2 ms. That range lowers your
  board's supply by up to about 90 mV, so for about a millisecond the board partly runs from its own
  capacitors and the reading dips too low. A board can also draw a little differently at the lower
  voltage.
- When the current rises again, those capacitors recharge in a few microseconds, and the total
  misses most of that.
- If a board keeps switching the probe back up, the probe waits longer before each switch down, up
  to about a second. It then reads such a board mostly on the high range.

**`high`** stays on the high range. Nothing switches, so the reading follows what the board draws,
but small currents aren't reliable: under about 0.65 mA in the 350 mA setting, and under about 90 µA
in the 50 mA setting. The second figure is worked out from the first, not measured.

Use `high` to see the shape of a load that stays above that. Use `auto` for a board that sleeps
below it.

Either way, a sample read on the high range below that limit is marked under range. An `auto`
capture has a few after each fall, before it switches down.

## The analog input

`verge energy record --analog`, or Analog input in the [desktop app](desktop-app.md#recording), also
records the voltage on [J19 pin
12](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#pro-J19), from 0 to 3.3 V, so
you can see what a signal on your board did as the current changed.

- It loads your signal with 100 kΩ. A source of 1 kΩ reads 1% low, and one of 10 kΩ reads 9% low.
- It draws 33 µA from a 3.3 V signal. If J9 feeds that signal, the 33 µA is part of the current you
  measure, which spoils a sleep reading.
- It follows signals up to about 6 kHz, however fast you sample.
- It's read just after the voltage and current: 29 µs after at 25,000 samples a second, and 220 µs
  after at 1,000.
- At 62,500 and 100,000 samples a second, the probe averages half as many readings of the voltage
  and current to make room for it, so those two are noisier.
- While the current is read on the high range, the signal moves that reading a little: by up to 20 µA
  at 100,000 samples a second, and 2 µA at 25,000.
- With nothing connected it reads 0 V, and it may not read the last tens of millivolts above that.
- It isn't calibrated.

## How wake-ups are found

`verge energy show`, `verge energy record` and the desktop app find your board's wake-ups in the
current alone. A wake-up starts where the current rises above the recording's average. It ends once
the current has come halfway back to what the board draws between wake-ups. One that the start or
the end of the recording cuts in two isn't counted.

`asleep` is the average between the wake-ups, and `awake` the average during them.

If your board wakes at least twice, the average of a recording covers a whole number of its periods,
and leaves out the part of one at the end. Otherwise 60.7 s of a board that wakes every 2 s could
count one wake-up too many, and the battery life would come out too short. The energy and the charge
are those of the whole recording.

## What's in a recording

`verge energy record` saves every sample. The file's ending picks the format, and verge refuses an
option that contradicts it, such as `--csv` with `run.sr`. A name with none of these endings gets a
tickwave recording.

### `.tickwave`

Holds the voltage, the current and the power, each sample's range and under-range mark, the DIO pins
you asked for, and the markers. With `--analog`, it has the analog input as `AIN`. A crash loses
about the last second at most.

### `.sr`, for PulseView

Has two analog channels, `V` in volts and `mA` in milliamps. The format has no units, so PulseView
calls both volts. With `--analog`, a third one, `AIN`, has the analog input in volts. It also has
logic channels:

| Channel | High where |
| --- | --- |
| `GAP` | the probe measured nothing for a moment. The last sample repeats, so the time axis stays true |
| `UNDER` | the sample is marked under range |
| `DIO_GAP` | the DIO pins' levels aren't known |

Each DIO pin is a logic channel of its own, and a pulse shorter than a sample is stretched to one. A
sample taken while the range switched holds the current that makes the recording add up to the
probe's total.

Markers are in a `markers.csv` inside the file. PulseView doesn't draw them, and saving the file
again there drops them, so keep the original.

### `.csv`

Has one line for each sample: its sequence number, its time in ns since the recording's start,
millivolts, nanoamps, and the range: `low`, `high`, or `under` for one marked under range. With
`--analog`, `analog_microvolts` follows, the analog input in microvolts.

With `--dio`, the levels of the pins follow, then `dio_gap`. Each edge is a line of its own, in time
order. Where the levels aren't known, `dio_gap` is 1 and the levels are empty.

`--out - --csv` writes to stdout and keeps verge's own messages on stderr.

### Lost edges

If the probe loses edges of the DIO pins, the recording shows the levels as unknown until it knows
them again. A recording that's cut short, for example because the probe was unplugged, ends with
about 10 ms of unknown levels.

### Markers

A program that debugs your board can mark moments in a capture, with a number and a label ([Host
interface](https://github.com/Escapement-Project/mculink-verge/blob/HEAD/docs/host-interface.md#markers-0x94)).
Each keeps its own time.

In CSV a marker is a line of its own, in time order. verge adds them when the recording ends, by
writing a new file beside the old one and swapping them, so it has to be able to write in that
folder. A CSV sent to stdout has no markers, and verge warns at the first one it leaves out.

In a sigrok session, `session_time_ns` in `markers.csv` is the marker's time from the first sample,
and is negative for one before it. `marker_lost` reports markers the probe lost. With no time, that
applies to the whole capture. Labels are UTF-8, with backslashes and control characters escaped.

## For your own program

[Host
interface](https://github.com/Escapement-Project/mculink-verge/blob/HEAD/docs/host-interface.md)
describes the commands and the stream: vendor command `0x90`, whose mode 14 holds the high range,
and the energy stream on Verge Aux.
