# The desktop app

The desktop app, verge-gui, does what the `verge` command does, in a window. It comes in the same
download ([Install Verge](getting-started.md#download-verge)).

It has three views, picked at the top: **Probes** updates a probe, **Batch** updates many, and
**Bench** has the pins, the Pro's supply and the measurements.

The app looks light or dark as your desktop does. The switch at the top right changes that. Switch
back to what your desktop has, and the app follows it again.

## Probes

Pick a probe on the left, choose what to install, and press the button. The app asks before it
flashes, and shows each step.

- **Release** is the latest Verge. For another, type its tag and press Look up.
- **NXP's firmware** comes from your LinkServer install.
- **File** takes a firmware file from disk. You can also drop one on the window, except under
  Wayland.

Cancel stops at the next safe point, and closing the window waits for the update to finish. If a
step fails, the result says whether anything was flashed. Log, at the top, opens the log, and Copy
copies it, which is handy when you [ask for help](help.md#ask-us).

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

Bench works while a debugger uses the probe. Your recordings fill the window, and the bar along the
bottom is for the probe. The small probe has its DIO pins there. The Pro also has the supply for
your board and the current measurement, and a Pro without its measuring circuit has the pins and the
supply.

**Supply** powers your board from the Pro. Beside the switch is the voltage at your board, which the
Pro measures while it records. Switching it off during a recording asks first.

**Pins** draws the level of each pin. Press it to see them by name, and to make one an output and
switch it. Check first that your board isn't driving that pin. [`verge dio`](command.md#dio) says
how the pins differ between the two probes.

**The probe's name**, at the right end, is where you pick another probe. One that Bench can't use is
greyed out, with the reason. Restart the probe is there too, which does the same as unplugging it,
and so is Calibration, the points each current range was calibrated at.

If the connection fails or another program has the probe, the window says so at the top. Reconnect
tries again.

## Recording

Press Record. The recording shows as it comes in and is saved as it goes, until you press Stop.
Starting one clears the probe's energy total, and can cut the power through J9 for about 0.2 s.

Beside Record is how it records: how many samples a second, and [Auto range or High
range](energy.md#the-two-current-ranges). Press that to change it.

If another program already runs a capture, the button says Record what is running, and joins it at
that program's rate. Stopping your recording then leaves the capture running, because the app stops
only a capture it started. To end one that was left behind, run `verge energy stop`.

A recording includes the four DIO pins, unless a jumper on J15 turned them off. On a small probe,
and on a Pro without the measuring circuit, it has the pins alone.

### The graph

The graph has the current, with the DIO pins and any markers in rows of their own. + Row adds the
voltage and the power. The strip over it shows the whole recording in small, with a frame around the
part you see below. A recording you open is shown whole.

| To | Do this |
| --- | --- |
| zoom in time | scroll or pinch, or drag an end of the frame in the strip. With the keyboard on the graph, press ↑ and ↓ |
| move along time | drag, hold Shift and scroll, or press ← and → |
| see the whole recording | press the last of the three arrows beside the strip, or Home on the keyboard |
| go back to what you saw before | press the first of those arrows |
| follow the newest samples, or stop | press Follow, at the right end of the strip. Dragging stops it too |
| zoom or move the vertical axis | scroll or drag on the axis. A double click on it fits it again |
| go to a marker | pick it over the graph, or in the list that the number of markers opens |
| change a row's height | drag the handle under its name. A double click resets it |

Zoomed out, each column spans the lowest to the highest reading in its time, so a short pulse never
disappears. Pale columns are beside a stretch where samples were lost, which is shaded. Zoomed in on
single samples, a pale one is [under range](energy.md#the-two-current-ranges).

### The figures

Under the graph is a table of what your board drew. One row is for the whole recording and one for
the part you can see: how long it is, the average, the lowest and highest current, the voltage, the
power, the charge and the energy. They come from the samples, so zooming doesn't change them.
Figures, in the bar at the bottom, hides the table and brings it back.

If samples were lost, Unmeasured says how much time that was. It adds nothing to the charge or the
energy. Rest the pointer on a row's name to see the [current
range](energy.md#the-two-current-ranges) it was read on, once the recording has ended, and what the
[range jumpers](measure-current.md#set-the-range) were set to.

A recording of the pins alone has the number of times each pin changed instead.

### Measuring an interval

Hold Shift and drag across the graph, or drag along the time axis. You can also click where the
interval starts, and then where it ends. Flags A and B stand at the two ends, and the table has a
row for what's between them. Drag a flag to move that end. Over a pin's row an end snaps to a change
close by, so you can measure a pulse exactly.

To type the two times, press A to B, the name of that row. To measure from one marker to the next,
pick the first in the list of markers and press Measure from it to the next one. The cross beside
the flags takes both away.

### Wake-ups and battery life

The table also says how long a battery would last at the recording's average current. Type your
battery's capacity beside Battery. If your board sleeps and wakes over and over, you see what it
draws asleep and awake once the recording has ended, how many times it woke, how often, for how
long, and what charge each wake-up took. Press the time under Longest to go to the one that lasted
longest.

The app finds wake-ups in the current, so you don't need a pin for it. One starts where the current
rises above the recording's average, and ends halfway back to what your board draws in between.

These figures are for the whole recording, whatever part of it you look at, because a short stretch
says little about a battery. Put A and B around two whole wake-ups or more, and that stretch gets
figures of its own. So record a few rounds of waking and sleeping. A real battery gives somewhat
less, because it also loses charge by itself.

### Compare two recordings

To see what a change to your board or its firmware did, open the recording from before it, press its
name at the top left and choose Compare the next one with it. Then open the recording from after the
change. The table has both, one under the other, and says how much the average current went up or
down. Rest the pointer on Compared to see which recording that row is from.

Compare always sets one whole recording against another. Stop comparing, in the same place, lets go
of the older one.

### Keeping and exporting

Recordings stay in a `captures` folder in the data folder until you delete them. Bench lists them
while none is open, and repairs one that a crash cut short. With one open, press its name at the top
left. There you can go to another one, open a file from elsewhere, or do something with this one:

- **Save a copy as** writes a `.tickwave` file, which
  [tickwave](https://escapement-project.github.io/tickwave/) opens too.
- **Export** writes the recording, or what's between A and B, as CSV or for PulseView. [What's in a
  recording](energy.md#whats-in-a-recording) describes both. A recording of the DIO pins alone can't
  be exported.
- **Delete it** asks first.
