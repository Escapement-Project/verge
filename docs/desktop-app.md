# The desktop app

The desktop app, verge-gui, does what the `verge` command does, in a window. It comes in the same
download ([Install Verge](getting-started.md#download-verge)).

It has three views, picked at the top: **Probes** updates a probe, **Batch** updates many, and
**Bench** has the pins, the Pro's supply and the measurements. Day, Night and Desktop at the top
right set how it looks.

## Probes

Pick a probe on the left, choose what to install, and press the button. The app asks before it
flashes, and shows each step.

- **Release** is the latest Verge. For another, type its tag and press Look up.
- **NXP's firmware** comes from your LinkServer install.
- **File** takes a firmware file from disk. You can also drop one on the window, except under
  Wayland.

Cancel stops at the next safe point, and closing the window waits for the update to finish. If a
step fails, the result says whether anything was flashed. Show, along the bottom, opens the log, and
Copy copies it, which is handy when you [ask for help](help.md#ask-us).

Probes show up when you plug them in. Press Rescan after you close a program that was using one.

Two more buttons do what [`verge isp`](command.md#isp) does. Enter ISP mode restarts the probe ready
for firmware; a Pro does that only with NXP's firmware chosen. Reset out of ISP mode starts the
firmware it holds. Take the ISP jumper off first.

## Batch

Choose the firmware, the kinds of probe and the board, then arm it and plug probes in. The options
are those of [`verge batch`](command.md#batch). If it can't start, the reason is under the field
it's about.

Stop takes no new probes. The one being updated finishes, unless you also press Cancel the probe
under way. If a probe fails and stays in ISP mode, stop the batch and flash that one under Probes.

Save list… writes a CSV file for a spreadsheet, with one line for each probe finished since you
opened the app, whichever batch it was in.

The record of each batch goes in the app's data folder unless you pick another place:

| Computer | The data folder |
| --- | --- |
| Linux | `~/.local/share/verge` |
| Mac | `~/Library/Application Support/verge` |
| Windows | `%APPDATA%\verge` |

## Bench

Works while a debugger uses the probe. A probe that Bench can't use is greyed out, with the reason.
The small probe has the DIO pins here. The Pro also has the supply for your board, and the current
measurement. A Pro without its measuring circuit has only the pins and the supply.

**Supply** shows two things: whether the supply was told to be on, and the voltage the Pro measures,
if it has the measuring circuit. Switching it off during a capture asks first. **Calibration** shows
the points each current range was calibrated at.

**DIO** shows each pin's direction and level. Before you make a pin an output, check that your board
isn't driving it. [`verge dio`](command.md#dio) says how the pins differ between the two probes.

**Restart** does the same as unplugging the probe. **Reconnect** opens it again if the connection
failed or another program had it.

## Recording

Start recording begins a capture and saves it as it goes. That clears the probe's energy total, and
can cut the power through J9 for about 0.2 s. [Auto range and High
range](energy.md#the-two-current-ranges) choose how it uses the Pro's two current ranges.

Turn on Analog input to record the voltage on J19 pin 12 as well. [The analog
input](energy.md#the-analog-input) says what it can follow. If the button is greyed out, the probe
needs a newer Verge.

If another program already runs a capture, Record running capture joins it at that program's rate.
Stopping that recording leaves the capture running, because the app stops only a capture it started.
To end one that was left behind, run `verge energy stop`.

A recording includes the four DIO pins, unless a jumper on J15 turned them off. On a small probe,
and on a Pro without the measuring circuit, it has the pins alone.

### The graph

The graph shows current, voltage or power, with the DIO pins and any markers in rows of their own.
The analog input has a row too, `AIN`, if you recorded it. A recording you open is shown whole.

Above it are the main figures for the part you can see: its length, the average and peak current,
and the energy. Select an interval and they're for that interval. Beside them is the [current
range](energy.md#the-two-current-ranges) it was read on, once the recording has ended, and what the
[range jumpers](measure-current.md#set-the-range) were set to.

| To | Do this |
| --- | --- |
| zoom in time | scroll or pinch. With the keyboard on the graph, press ↑ and ↓ |
| move along time | drag, hold Shift and scroll, or press ← and → |
| see the whole recording | press All, or Home on the keyboard |
| see 1, 10 or 60 seconds | press 1s, 10s or 60s |
| follow the newest samples, or stop | press Live, at the right end of the time axis. Dragging or selecting stops it too |
| zoom or move the vertical axis | scroll or drag on the axis. Fit Y, or a double click on it, fits it again |
| go to a marker | pick it in its row or in the list |
| change a row's height | drag the handle beside its name. A double click resets it |

Zoomed out, each column spans the lowest to the highest reading in its time, so a short pulse never
disappears. Pale columns are beside a stretch where samples were lost, which is shaded. Zoomed in on
single samples, a pale one is [under range](energy.md#the-two-current-ranges).

### Measuring an interval

Drag along the time axis, or hold Shift and drag across the graph. With Select on, any drag selects.
The panel then shows the duration, the lowest, mean and highest current, the voltage, the power, the
charge and the energy, and how much of the interval wasn't measured. That part adds nothing to the
charge or the energy. The analog input adds its lowest, mean and highest voltage. The same figures
for all you can see are beside them. The numbers come from the samples, so zooming doesn't change
them.

You can type the interval's ends exactly, or use Select to next marker to select from one marker to
the next.

### Wake-ups and battery life

Once a recording has ended, the panel says how long a battery would last at its average current.
Type your battery's capacity beside Battery. If your board sleeps and wakes over and over, it also
says what the board draws asleep and awake, how many times it woke, how often, for how long, and
what charge each wake-up took. Show the longest takes you to the one that lasted longest.

The app finds wake-ups in the current, so you don't need a pin for it. One starts where the current
rises above the recording's average, and ends halfway back to what your board draws in between.

These figures are for the whole recording, whatever part of it you look at, because a short stretch
says little about a battery. Select a stretch that holds two whole wake-ups or more, and its own
figures appear beside them. So record a few rounds of waking and sleeping. A real battery gives
somewhat less, because it also loses charge by itself.

### Compare two recordings

To see what a change to your board or its firmware did, open the recording from before it and press
Compare. Then open the recording from after the change. Both sets of figures are there, over the
graph and in the panel, with how much the average current went up or down. Hover over the older line
to see which recording it came from.

Compare always sets one whole recording against another. Press it again to let go of the older one.

### Keeping and exporting

Recordings stay in a `captures` folder in the data folder until you press Discard, which deletes the
open one after asking. Kept on disk, under the graph, lists them, and repairs one that a crash cut
short. Save as copies a recording somewhere else, as a `.tickwave` file that
[tickwave](https://escapement-project.github.io/tickwave/) opens too, and Open reads one back.

Export writes the recording, or the interval you selected, as CSV or for PulseView. [What's in a
recording](energy.md#whats-in-a-recording) describes both. A recording of the DIO pins alone can't
be exported.
