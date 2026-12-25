# Measure your board's current

If your board runs from a battery, you'll want to know where the current goes. Wire the MCU-Link Pro
in line with the board's supply and it records current and voltage while you carry on debugging. You
can watch the graph live, or save the recording and look through it later.

You need the Pro for this, with [Verge installed on it](getting-started.md). The small probe can't
measure current.

## How it works

The Pro measures the current that goes in at pin 1 of its connector J9 and comes out at pin 3. So
everything your board draws has to go through J9, and there can't be another way in. A USB cable or
a battery that's still connected would feed the board past the measurement.

J9 takes 1.6 to 3.6 V. How you wire it depends on what powers your board. The drawing shows
[J9](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#pro-J9) and the jumpers
around it.

## Set the range

Three jumpers, J16, J17 and J18, set how much current the Pro can measure. Do this first, with the
Pro unplugged, and always move all three together:

| Your board draws at most | J16, J17 and J18 |
| --- | --- |
| 350 mA | on pins 1 and 2, as the Pro is sold |
| 50 mA | on pins 2 and 3, for a finer reading |

The Pro calibrates as it starts, so it has to start with them in place.

## If the Pro powers your board

This is the easier one. It works for a board that needs 3.3 V or 1.8 V.

1. Unplug everything, and take the jumper off J6.
2. For 1.8 V, put a jumper on J5. For 3.3 V, leave it off.
3. Connect J6 pin 1 to J9 pin 1, and J9 pin 3 to J6 pin 2. J9 now sits where the jumper was.
4. Connect your board to J7 with the debug cable. The cable carries the power as well, so take off
   the board's own USB cable and any battery.
5. Plug the Pro into your computer and run `verge power on`. The supply is off whenever the Pro
   starts.

If your board doesn't take power from its debug connector, connect J9 pin 3 to the board's supply
pin instead of to J6.

## If your board has its own supply

1. Unplug everything, and take the jumper off J6. With it on, the Pro would power the board as well.
2. Connect your supply's + to J9 pin 1, and J9 pin 3 to your board's supply pin.
3. Connect the supply's −, your board's GND and J9 pin 2 together.
4. Plug the Pro into your computer first, then switch your supply on. The other way round, your
   supply can end up powering the Pro through its measuring circuit.

## Watch it

In the desktop app, choose Bench. In a terminal:

```
verge energy watch
```

You get the current and the power as graphs, with the total energy so far. Press Q to leave. A
debugger can use the probe at the same time.

## Save a recording

```
verge energy record --out run.tickwave --for 60s
```

Open the file in [tickwave](https://escapement-project.github.io/tickwave/), our viewer, to zoom in
on any part of it. Leave out `--for` to record until you press Ctrl-C. If you'd rather use a
spreadsheet or your own script, name the file `run.csv`. PulseView opens it if you name it `run.sr`.

## Work out how long a battery will last

Record long enough to cover everything your board does: a few rounds of waking up, working and going
back to sleep. When the recording ends, verge sums it up. Later, `verge energy show` does it again,
and with your battery's capacity it says how long that would last:

```
verge energy show run.tickwave --battery 220mAh
```

```text
  average    265 µA, 874 µW at 3.30 V
  peak       24.8 mA
  asleep     38.0 µA
  awake      8.77 mA for 52.0 ms, 456 µC each time
  wake-ups   30, every 2.00 s
  battery    34.6 days on 220 mAh, at this average
```

The average is what decides the battery's life, and the other lines show where it comes from. This
board draws only 38 µA asleep. But every two seconds it wakes for 52 ms, and that's most of the 265
µA. A real battery lasts somewhat less, because it also loses charge by itself.

The [desktop app](desktop-app.md#wake-ups-and-battery-life) gives the same figures beside the graph.

## Before you trust a sleep reading

A sleeping board draws so little that small things get in the way:

- **End the debug session, then turn the board's power off and on.** A debugger can keep parts of
  the chip awake that would otherwise be off.
- **Leave the range on automatic,** which is how it starts. The Pro then switches to its sensitive
  range when the current drops.
- **Look at the average, not one sample.** For about a millisecond after the current drops, the
  board partly runs from its own capacitors, so the reading dips below what it really uses.

The `asleep` line is what your board draws between its wake-ups. For any other stretch, open the
recording in the desktop app and drag along the time axis over it.

NXP gives the sensitive range an accuracy of 1%, on top of 0.5% for the probe's own reference.
[Energy readings in detail](energy.md) says how far to trust the larger currents, and what the marks
in a recording mean.
