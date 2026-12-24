# Use it from your own program

Your program can do anything verge does: find probes, power a board, set pins, record current. There
are three ways to go about it:

| | Good for |
| --- | --- |
| [Run the `verge` command](#run-the-verge-command) | a script in any language. Start here if you're not sure |
| [Use the Rust library](#use-the-rust-library) | a Rust program that wants the values, not text |
| [Send the commands yourself](#send-the-commands-yourself) | another language, when starting `verge` each time is too slow |

If you only want to load and debug programs, you don't need any of this. A debugger or a library
that works with CMSIS-DAP probes, such as [probe-rs](https://probe.rs) or [pyOCD](https://pyocd.io),
does that.

## Run the `verge` command

This Python script turns on the power to a board, records what the board draws for ten seconds, and
prints the average and the peak. It needs a Pro that powers the board, wired as in [Measure your
board's current](measure-current.md#if-the-pro-powers-your-board). If your board has its own supply,
leave out the line that turns the power on.

```python
import csv, io, subprocess, time

PROBE = "EV3E7A91C2"  # yours is in `verge list`

def verge(*args):
    command = ["verge", "--serial", PROBE, *args]
    done = subprocess.run(command, check=True,
                          stdout=subprocess.PIPE, text=True)
    return done.stdout

verge("power", "on")
time.sleep(1)  # let the board start
text = verge("energy", "record", "--for", "10s",
             "--csv", "--out", "-")

rows = csv.DictReader(io.StringIO(text))
milliamps = [int(row["nanoamps"]) / 1e6 for row in rows]
average = sum(milliamps) / len(milliamps)
print(f"{average:.3f} mA on average")
print(f"{max(milliamps):.3f} mA at most")
```

The recording comes out as CSV, which starts like this:

```text
sequence,time_ns,millivolts,nanoamps,range
1,0,3299,4997378,high
2,40000,3299,4997378,high
```

verge writes its messages to stderr, so they don't get mixed up with the data. If a command fails,
it exits with something other than 0, and `check=True` turns that into an exception. [Scripts and
many probes](scripts.md) has the exit codes, and [The verge command](command.md) every command.

A debugger can use the probe at the same time, except while you install firmware or restart the
probe.

## Use the Rust library

verge and the app are both built on
[verge-probe](https://github.com/Escapement-Project/verge-probe), so it does everything they do. It
gives you samples as numbers while they arrive, and it can debug the chip in the same program,
through probe-rs. [The verge-probe
library](https://github.com/Escapement-Project/verge-probe/blob/HEAD/docs/library.md) starts with
how to add it, and each of its examples is a whole program.

It also reaches the Pro's SPI and I2C, which verge has no command for. We haven't tried those on
hardware yet.

## Send the commands yourself

Every command is a few bytes over USB, and [Host
interface](https://github.com/Escapement-Project/mculink-verge/blob/HEAD/docs/host-interface.md) has
them all. Begin with these two parts:

- [How the probe identifies
  itself](https://github.com/Escapement-Project/mculink-verge/blob/HEAD/docs/host-interface.md#how-the-probe-identifies-itself).
  Look for its name, not its USB ID, which NXP's firmware has too.
- [Verge
  Aux](https://github.com/Escapement-Project/mculink-verge/blob/HEAD/docs/host-interface.md#the-auxiliary-interface-verge-aux),
  a USB interface of its own for pins, power and current. Debuggers leave it alone, so your program
  and a debugger don't get in each other's way.
