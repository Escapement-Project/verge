# Scripts and many probes

Everything verge does at a prompt it can also do in a script, whether that's a test job with a probe
on the shelf or a box of new probes to set up.

## Say which probe

With one probe attached, verge uses it. With several, name the one you want by its serial number,
which `verge list` prints:

```
verge --serial EV3E7A91C2 update --yes
```

In a script it's worth always doing this. Then the job fails if somebody unplugs that probe, instead
of using a different one.

## Answer its questions beforehand

verge asks before it downloads or flashes anything. In a script there's nobody to answer, so it
stops with an error rather than wait. `--yes` answers for you.

There's one question `--yes` doesn't answer. If a probe can't say which board it is, somebody has to
confirm it at a terminal.

## Check that the probe is there

```
verge --serial EV3E7A91C2 list
```

This fails if that probe isn't attached, if you don't have permission to open it, or if another
program is using it. What it prints says which. Without `--serial`, it fails if there's no probe at
all, or if any of them can't be used.

The list also names the probe's serial port, such as `/dev/ttyACM0` or `COM5`. That can change when
you plug things in again, so have your script read it from there each time.

## Know if it worked

| verge exits with | It means |
| --- | --- |
| 0 | it worked |
| 1 | it didn't, the answer to a question was no, or a batch left a probe that needs you |
| 2 | it didn't understand the command |
| 3 | the probe isn't running its firmware yet, and the message says what to do |
| 4 | a recording's average current is over [the limit you set](#a-limit-on-the-current) |
| 130 | Ctrl-C stopped an update or a question |

## A test job

This checks the probe, loads a program with probe-rs and runs it:

```sh
#!/bin/sh
set -eu
SERIAL=EV3E7A91C2

state=$(verge --serial "$SERIAL" list)
echo "$state"
case $state in
  *"could not ask"*|*"held by another program"*) exit 1 ;;
esac

timeout 60 probe-rs run --probe "1fc9:0143:$SERIAL" --chip CHIP firmware.elf
```

`probe-rs run` keeps going for as long as your program does, so give it a time limit. `timeout`
stops it with exit code 124.

On Linux, the user the job runs as needs [permission to use the
probe](getting-started.md#usb-permissions-on-linux). A CI runner isn't logged in at the computer, so
it has to be in the `plugdev` group.

If a probe stops answering, `verge restart` does the same as unplugging it and plugging it in again.
On a Pro that also turns off the power to your board, so follow it with `verge power on` if you use
that.

## A limit on the current

With a Pro wired up to [measure your board](measure-current.md), a test can fail when a change makes
the board draw more:

```sh
verge energy record --out run.tickwave --for 60s
verge energy show run.tickwave --max-mean 300uA
```

`show` exits with 4 if the average is over the limit, so you can tell that from a recording that
went wrong. Both commands fail if nothing powered the board, so a supply left off doesn't pass as a
very low current. `record` fails if it ended before the 60 seconds were over.

verge doesn't overwrite a recording. Delete the old one first, or give each its own name.

## Set up a box of probes

```
verge batch
```

Answer one question, then plug the probes in, one after another or several on a hub. verge updates
each one as it arrives and blinks its lights when it's done, so you know which to unplug. Press
Ctrl-C when the box is empty.

```text
1-1      QK7RM2VTX8D41 → EV3E7A91C2  NXP's firmware V3.172 → Verge, build v0.3.0  UPDATED in 4.7 s
1-1      blinking: unplug it when you like
1-3      EV3E7AC4F5      Verge, build v0.3.0  CURRENT
```

It takes the small probe and the Pro. For only one of them, add `--board mcu-link` or
`--board mcu-link-pro`. Probes with NXP firmware older than V3.122 are skipped, because they need
[a jumper](help.md#update-with-the-jumper) first. Fit it, plug the probe in again, and the batch
takes it from there: it says when to take the jumper off.

At the end verge counts the probes, and names any that still need something.

verge writes what happened to each probe to a file, as lines of JSON. For a list of the finished
probes that opens in a spreadsheet, name a `.csv` file: `verge batch --record lab.csv`. [The verge
command](command.md#batch) has the other options.

## Keep every probe on the same version

`update` and `batch` install the latest Verge unless you name a release:

```
verge batch --release v0.3.0
```

`verge list` shows the version each probe runs. To put an older release on a probe that has a newer
one, use `verge update --release v0.3.0 --force`.
