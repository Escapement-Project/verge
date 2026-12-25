# The verge command

Every command and what it does. The guides show them in use; this page is for looking one up.
`verge help COMMAND`, or `--help` after any command, lists every option.

| command | what it does |
| --- | --- |
| [`list`](#list) | lists the probes attached, and how each can update |
| [`update`](#update) | installs firmware on a probe |
| [`batch`](#batch) | updates probes one after another as you plug them in |
| [`isp`](#isp) | works with a probe that's waiting for firmware |
| [`restart`](#restart) | restarts a probe, as unplugging it would |
| [`release`](#release) | shows a Verge release, and how each probe compares to it |
| [`inspect`](#inspect) | says what a firmware file holds |
| [`read`](#read) | reads your chip's memory |
| [`power`](#power) | switches the Pro's supply for your board |
| [`dio`](#dio) | reads and drives the DIO pins |
| [`energy`](#energy) | measures current and energy with the Pro |

## Which probe a command acts on

A command acts on one probe. `--serial` names it by its serial number, before or after the command.
Without it, verge takes the only attached probe the command can act on. When several could be meant,
it lists them and asks at a terminal; elsewhere it stops and asks for `--serial`.

A Pro command, such as `energy`, looks only at Pros running Verge, so a standalone MCU-Link beside a
Pro needs no serial. `list` and `release` show only the probe `--serial` names.

## Options every command takes

| option | what it does |
| --- | --- |
| `--serial SERIAL` | the probe to act on, as above |
| `-v`, `--verbose` | say more about what is happening; twice for USB-level detail |
| `--repo OWNER/NAME` | the GitHub repository Verge releases come from; `VERGE_REPO` too. The default is `Escapement-Project/mculink-verge` |
| `--github-token TOKEN` | a GitHub token, for a private repository; `GITHUB_TOKEN` too. Public releases need none, and a token GitHub refuses stops the lookup, so unset an old one another tool left |

## Exit status

| status | what it means |
| --- | --- |
| 0 | it worked |
| 1 | it failed, the answer to its question was no, or a batch ended with a probe [still to do](#batch) |
| 2 | verge could not read the command line |
| 3 | the probe came back in ISP mode after a flash or a reset, so it does not run an image yet; the message says what to do |
| 4 | the average current is over the limit `verge energy show --max-mean` was given |
| 130 | Ctrl-C stopped an update or a question |

Ctrl-C is also how a recording, a watch or a batch ends. Ended that way, it exits with the status
that run gives.

## `list`

```
verge list
```

Lists every MCU-Link attached: its USB port, serial number, firmware, board and serial ports, and
how it can update. `verge` on its own does the same. `-v` adds what the firmware says about itself.
Nothing on the probe changes.

It exits with status 1 if no probe is attached, if verge couldn't ask one what it runs, or if
another program holds one. With `--serial`, only that probe counts. A probe in ISP mode is no
failure, since it's ready for firmware.

Two kinds of probe say less:

- One running the J-Link firmware that LinkServer ships. verge knows it by its USB ID and doesn't
  open it, so the board and the version are missing.
- One running NXP's V2.x firmware, which verge can't ask, so the status is 1. It's listed as
  probably running NXP's firmware.

## `update`

```text
verge update                    # the latest Verge release
verge update --release v0.3.0   # a release by its tag
verge update --file IMAGE       # an ELF or S-record file
verge update --stock            # NXP's firmware, from LinkServer
```

Installs firmware on the probe itself. To load a program onto your own chip, see [Load and debug a
program](load-and-debug.md).

| option | what it does |
| --- | --- |
| `--release TAG` | installs that release. The tag works with or without its `v` |
| `--file IMAGE` | installs a Verge build, or one of LinkServer's files. verge refuses any other file. If it's another firmware for the probe, `--force` installs it |
| `--stock [DIR]` | installs NXP's firmware: the newest `MCU-LINK_CMSIS-DAP_V*.s19` in your LinkServer install, or in `DIR`. verge looks under `/opt` and `/usr/local` on Linux, `/Applications` on a Mac and `C:\NXP` on Windows |
| `--yes` | answers verge's questions. Without it, a download needs a terminal to ask at. A release verge already has needs no download question |
| `--force` | installs a release even if the probe runs the same one or a newer one |

### How a probe gets ready

The probe has to restart into the bootloader in its chip's ROM, which is called ISP mode. What it
runs decides how:

| The probe runs | How it gets there |
| --- | --- |
| Verge | on its own, when verge asks |
| NXP's firmware, V3.122 or later | on its own, with the request LinkServer uses |
| daplink-rs, a Rust CMSIS-DAP firmware | on its own. verge recognises its MCU-Link build by name, and leaves other DAPLink probes alone |
| anything else | with [the ISP jumper](help.md#update-with-the-jumper) |

verge doesn't update a probe that a debugger is using. After flashing, it looks for the probe on the
same USB port, so leave it plugged in there.

### Which board an image is for

A Verge image says which boards it runs on, and verge checks that against the probe. It refuses a
board the image doesn't name, and one it doesn't know, such as the MCU-Link MR. NXP's firmware goes
on any board NXP supports. The files for the MCU-Link mini, `MCU-MINI_`, are refused.

If a running probe can't say which board it is, verge asks you at a terminal. `--yes` doesn't answer
that one.

### With debugging turned off

A jumper on [J5 on the small
probe](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#mcu-link-J5) or [J13 on the
Pro](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#pro-J13) hides the probe from
debuggers, and from most of verge's questions too. verge can still tell whose firmware it runs, but
not which build.

- Verge still updates without the ISP jumper. On Windows, take the debugging jumper off first. A
  small probe can't name its board in this state, so verge asks you to confirm it.
- NXP's firmware needs the debugging jumper off to update without the ISP jumper.
- A batch skips these probes.

### If you stop it

Ctrl-C stops at the next safe point, and verge says what it left behind:

| Stopped | The probe |
| --- | --- |
| before verge asks the probe to restart | hasn't changed |
| in ISP mode, before writing | still has its old firmware. `verge isp reset` starts it |
| while writing or checking | needs flashing again. The command verge prints does it |
| after checking | is starting its new firmware, and needs nothing |

A second Ctrl-C quits at once.

### If it ends with status 3

The probe isn't running its firmware yet:

- **It came back in ISP mode.** Something holds its ISP pin low: the ISP jumper, or another probe on
  its debug connector, whose pin 7 is wired to the same pin. Take it off and run `verge isp reset`.
  If you got here with `reset` alone, the probe may hold no firmware that starts, so flash it.
- **It never restarted.** Unplug it, take the ISP jumper off if it's fitted, and plug it in again.

## `batch`

```text
# The latest release, onto NXP's firmware and older Verge
verge batch
# Only NXP's firmware older than V3.172
verge batch --take stock --stock-below 3.172
# Your own build, onto any probe, stopping after 20
verge batch --file IMAGE --verge-any --count 20
# Probes that arrive with the ISP jumper fitted
verge batch --take isp --yes
```

Asks one question, then updates each probe you plug in. [Scripts and many
probes](scripts.md#set-up-a-box-of-probes) shows it in use. It takes the image options `update`
does, and:

| option | what it does |
| --- | --- |
| `--take KINDS` | which probes to update: `stock` for NXP's firmware, `verge`, and `isp` for any probe in ISP mode. The default is `stock,verge` |
| `--verge-any` | takes every build of Verge. Without it, a batch takes only builds older than the image, and those with no version. NXP's firmware and local files have no release version to compare, so with those, either add this or leave `verge` out of `--take` |
| `--stock-below VERSION` | takes only NXP firmware older than this |
| `--board BOARD` | `mcu-link`, the default, or `mcu-link-pro`. A probe in ISP mode can't say which it is, so `--take isp` takes any |
| `--include-attached` | also takes the probes already plugged in |
| `--count N` | stops after N successful updates. Skipped and failed probes don't count, and one flashed with its jumper fitted counts once it's back without it |
| `--record FILE` | where to write the record. The default is `verge-batch-<time>.jsonl` in the current folder, and a file that exists is added to. A name ending in `.csv` gets [a list](#the-record) instead |

Updates run one at a time, in the order the probes arrived. Each is handled once each time it's
plugged in, and a failure doesn't stop the rest. A probe that already runs the image is left alone,
and one running NXP's V2.x firmware is left out. A finished probe blinks its lights until you unplug
it or the batch ends.

A probe that needs [the ISP jumper](help.md#update-with-the-jumper) is skipped, and the batch says
so. Unplug it, fit the jumper and plug it in again, into any port. The batch flashes it, then asks
you to unplug it, take the jumper off and plug it in again at the same port. Once it's unplugged,
other probes get their turn. It's done when it's back and running the new firmware. Don't put a
probe that already runs the new firmware on that port first: the batch would take it for the one it
flashed.

A probe in ISP mode that the batch didn't ask for is refused, because in ISP mode any board with the
same chip looks alike. `--take isp` takes those too. With it, a probe you plug in again with its
jumper still on is flashed again and counted as another one.

If a probe doesn't come back after its update, the batch carries on. Should it turn up later with
its old firmware, it gets one more try.

The batch pauses while something else is in ISP mode, such as a probe whose update failed, because
it couldn't tell the two apart. It says so, and carries on once you unplug that one or flash it. Its
message has the `verge isp flash` command with the batch's image.

Ctrl-C stops taking new probes and lets the current update finish. A second one stops that update at
its next safe point, and a third quits at once. If it can't write the record, it finishes the
current update and stops.

The batch exits with status 1 if it leaves a probe that was skipped or failed, or whose jumper still
has to come off, and names each one. Probes whose turn hadn't come when it stopped don't count.

### The record

The record has one JSON object per line:

```text
{"time":"2026-10-20T14:34:58Z","port":"1-1","serial_before":"QK7RM2VTX8D41","firmware_before":"NXP's firmware V3.172","serial_after":"EV3E7A91C2","firmware_after":"Verge, build v0.3.0","image":"release v0.3.0 (mculink-verge-v0.3.0.s19)","result":"updated","reason":null,"seconds":4.6795}
```

`result` is `updated`, `current`, `skipped`, `failed`, `waiting`, `jumper-fitted` or
`not-restarted`, and `reason` explains it where there's something to explain. `image` is there when
the image was written, even if only in part.

One probe can have several lines. One that needed the jumper has a line for being skipped, one for
being flashed and one for being done. The last one has its serial and firmware from before the
jumper, but only if no other probe could have been the one plugged in. If several were waiting for
their jumper at once, or with `--take isp`, `serial_before` is null and `firmware_before` says it
was in ISP mode.

A file named `.csv` is a list to open in a spreadsheet: a header, then one line for each probe that
was updated or up to date already, with the same columns. Its serial is under `serial_after`. A probe
that gets another version later gets another line. A probe that isn't done isn't on it, and verge
names each one when the batch ends.

## `isp`

```text
verge isp enter   # restart a probe into ISP mode, without the jumper
verge isp flash   # install firmware on the probe in ISP mode
verge isp reset   # start the firmware it already holds
verge isp info    # show the bootloader's version
```

`flash` takes `update`'s image options and asks the same questions. `reset` and `info` write
nothing. The bootloader can take a few seconds to answer.

In ISP mode, every board with this chip, the LPC55S69, looks the same over USB. So:

- verge says so before it flashes a probe that was already in ISP mode, and lists the boards the
  image is for. It can't check which board the probe is, so check it yourself.
- `flash`, `reset` and `info` need exactly one probe in ISP mode. On Linux, `--port` picks one of
  several by the port `verge list` shows. On Windows and a Mac, unplug the others. With none, verge
  names the probes `enter` can send there.
- `update` and `batch` wait while another probe is in ISP mode.
- `enter` takes a Pro only with `--stock`, for NXP's firmware. To put Verge on a Pro, use
  `verge update`, which checks the board first.
- An MCU-Link mini in ISP mode stops `flash`, even with `--port`. It stops `reset` and `info` too,
  unless `--port` picks the other probe. verge doesn't work with the mini, so unplug it.

## `restart`

```
verge restart
```

Restarts a probe running Verge, as unplugging it would, and waits for it to come back. The request
goes to the probe's USB core rather than through CMSIS-DAP, so it works while a debugger holds the
probe, and when a CMSIS-DAP command never finishes. Everything the probe holds is lost: the DIO pins
go back to inputs, a Pro's target supply turns off and an energy capture ends.

## `release`

```text
verge release [TAG]
```

Shows a Verge release, the latest unless you give a tag, and how each attached probe compares to it.
A tag works with or without its `v`.

## `inspect`

```text
verge inspect FILE
```

Reads an ELF or S-record file and says what it puts into flash, including the boards a Verge image
declares. Touches no USB device.

## `read`

```text
verge read --chip CHIP [--protocol swd|jtag|cjtag] [--speed KHZ]
           [--cjtag-format FORMAT] [--time] WIDTH ADDRESS WORDS
```

Reads target memory through a probe over SWD, JTAG or cJTAG, as probe-rs's `read` does. It prints
probe-rs's hex table on stdout and nothing else: each line is an address and eight values, four for
`b64`. It picks among every probe probe-rs can drive, not only MCU-Links. Like probe-rs's `read`, it
resumes any halted core when it finishes.

| argument or option | what it does |
| --- | --- |
| `WIDTH` | the width of each value: `b8`, `b16`, `b32` or `b64` |
| `ADDRESS` | the first address: decimal, `0x` hexadecimal, `0o` octal or `0b` binary |
| `WORDS` | how many values to read |
| `--chip CHIP` | the target chip, as probe-rs names it |
| `--protocol` | the wire: `swd`, the default, `jtag` or `cjtag`. cJTAG needs a probe running Verge v0.3.0 or later |
| `--cjtag-format FORMAT` | with `cjtag`, the scan format to connect in: `oscan1`, the default, `oscan2`, `oscan5` or `oscan6`. Ask only for a format the target has: nothing checks it, and a target without the format has not been tried. [Speeds and limits](https://github.com/Escapement-Project/mculink-verge/blob/HEAD/docs/wires.md#cjtag) says what each format gains |
| `--speed KHZ` | the wire clock in kHz; the probe's default when left out |
| `--time` | print the attach and read times on stderr |

```
verge read --chip CC1312R --protocol cjtag b32 0 64
```

## `power`

```text
verge power       # is it on?
verge power on
verge power off
```

Switches the Pro's supply for your board: 3.3 V, or 1.8 V with a jumper on
[J5](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#pro-J5), up to 400 mA.
[J6](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#pro-J6) connects it to the
board. It's off whenever the Pro starts.

verge reports what the supply was told to do, not a measured voltage. Give your board a moment to
start before you connect to it.

## `dio`

```text
verge dio                # read the pins
verge dio --high 0,1,2   # make DIO0 to DIO2 outputs, driven high
verge dio --low all
verge dio --input all    # make them inputs again
```

Reads and drives four spare pins on the probe, while a debugger uses it or not. Inputs are pulled
down. The pins stay as you set them until the probe restarts, so one can hold a boot pin through a
reset of your chip.

| | Small probe | Pro |
| --- | --- | --- |
| Where | [J8](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#mcu-link-J8), four holes | [J19](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#pro-J19), pins 2 to 5 |
| Voltage | 3.3 V only, with no protection | the voltage on J19 pin 14, or 3.3 V with nothing there |
| Direction | each pin on its own | DIO0, DIO1 and DIO2 together, and DIO3 on its own |
| Turned off by | nothing | a jumper on [J15](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#pro-J15) when the Pro starts |

On the Pro, a change has to turn a whole group round, so `--high 0` alone is refused while DIO1 and
DIO2 are inputs. We haven't tried J19's pins on hardware yet.

## `dio record`

```text
verge dio record --out FILE [--for DURATION] [--pins PINS]
```

Records a standalone MCU-Link's DIO pins to a tickwave recording, which tickwave opens. Name the
file `.tickwave`; a `.sr` or `.csv` name is refused, since the file holds neither. Each pin `--pins`
names is a digital channel, all four unless you name some. The probe stamps an edge as its interrupt
takes it, a little after the edge itself, to 7 ns. There are no energy readings. A Pro without its
energy measurement circuit records the same way. Any other Pro records its pins beside its energy
capture, with [`verge energy record --dio`](#energy). `verge energy show` says what each pin did in
the file: its edges, how often it rose and how regularly.

The recording goes through Verge Aux, so a debugger can hold the probe meanwhile, and `verge dio`
can drive the pins through CMSIS-DAP while it runs. It runs until `--for` is up, or until Ctrl-C.
Where the probe lost edges, the recording marks the pins unknown. A crash loses about the last
second. The probe reports its time while the pins are quiet, so the recording a crash leaves covers
quiet stretches too, even before the first edge. Once recording ends, verge rewrites the file with
full-size blocks.

## `energy`

```text
verge energy start         # start a capture
verge energy latest        # the newest reading
verge energy total         # the energy since the start
verge energy stop          # stop it, and show the total
verge energy watch         # show it live, as graphs
verge energy record --out run.tickwave
verge energy show run.tickwave   # what a recording holds
verge energy calibration   # the points each current range was calibrated at
```

Measures what your board draws, through a Pro. [Measure your board's current](measure-current.md)
shows how to wire it.

| option | with | what it does |
| --- | --- | --- |
| `--rate RATE` | `start`, `watch`, `record` | samples a second, from 1 to 100,000, as `10000` or `10k`. The default is 25,000 |
| `--range RANGE` | `start`, `watch`, `record` | `auto`, the default, or `high`. [What each costs](energy.md#the-two-current-ranges) |
| `--for DURATION` | `watch`, `record` | stops after this long. Without it, `watch` runs until you press Q, Esc or Ctrl-C, and `record` until Ctrl-C |
| `--every DURATION` | `watch` | how often to read the probe. The default is 100 ms |
| `--window DURATION` | `watch` | how far back the graphs reach. The default is 30 s |
| `--out FILE` | `record` | the file. Its ending picks the format: `.tickwave`, `.sr` for PulseView, or `.csv` |
| `--csv`, `--tickwave` | `record` | the format, for a name that doesn't say. `--out - --csv` writes to stdout |
| `--dio PINS` | `record` | records the DIO pins too: `0,3`, `dio0` to `dio3`, or `all` |
| `--analog` | `record` | records the voltage on J19 pin 12 too, from 0 to 3.3 V. [What it can follow](energy.md#the-analog-input) |
| `--battery CAPACITY` | `show` | says how long a battery lasts at the average current. Takes `220mAh` or `2.5Ah` |
| `--max-mean CURRENT` | `show` | exits with status 4 if the average current is over this. Takes `250uA` or `1.5mA` |

The capture runs in the probe, so it goes on after `start` returns. `start` clears the total and
replaces a capture that's running. If the last calibration failed, or J18 has moved since, it
calibrates first. That cuts the power through J9 for about 0.2 s, so your board may restart.

`watch` and `record` join a capture that's already running, with the rate and range it has, and
leave it running when they end. They refuse `--rate` and `--range` then, and `record` refuses
`--analog` if the capture runs without it. They stop only a capture they started. Where there's no
terminal, `watch` prints a line for each reading instead of graphs. If the last capture ended with a
fault, `watch` shows its total, then starts a new one.

`show` reads a tickwave recording and needs no probe. It prints the length, the energy, the average
and the peak. If the board sleeps and wakes, it adds what the board draws asleep and awake, and how
often it wakes. If the DIO pins were recorded, each pin's edges and how much of the time it was high
follow. [How wake-ups are found](energy.md#how-wake-ups-are-found) has the details. `record` prints
the figures for the current too, after it writes a tickwave recording.

`record` fails if the voltage read 0 V throughout, because nothing fed your board and the current
says nothing. With `--dio` or `--analog` it succeeds, since those need no supply. `show` warns about
such a recording, and fails if you asked for `--battery` or `--max-mean`. It does the same if more
than a tenth of the recording was [under range](energy.md#the-two-current-ranges), and warns if the
recording broke off.

`record` also fails if the capture failed, or ended before the time you gave with `--for`. It keeps
what it has recorded.

## Where releases come from

verge takes Verge releases from `Escapement-Project/mculink-verge` on GitHub. Before it installs one
it checks the signature against the key built into it, the checksum, and GitHub's own digest of the
file where there is one. The signature also covers the file's name and the release's tag, so an old
image can't pass for a new release.

Downloads are kept in `~/.cache/verge` on Linux, `~/Library/Caches/verge` on a Mac and
`%LOCALAPPDATA%\verge` on Windows, and checked again each time. A copy that fails the check is
deleted, and verge asks before it downloads another. You can delete that folder whenever you like.
verge still needs GitHub to look a release up, even when it has the file.

`--repo` can name a repository of your own. A release there needs three files: one `.s19` image, its
checksum as `.s19.sha256` in `sha256sum`'s format, and its
[minisign](https://jedisct1.github.io/minisign/) signature as `.s19.minisig`, whose trusted comment
holds `file:` with the image's name and `tag:` with the release's tag. verge accepts only our key,
so for your own releases, build verge with yours: it's `RELEASE_KEY` in verge-probe's
`src/release.rs`.
