# verge

verge puts [Verge](https://escapement-project.github.io/verge/), our open firmware, on NXP's
MCU-Link and MCU-Link Pro debug probes, and keeps it up to date. It comes as a command and as a
desktop app, for Windows, macOS and Linux. With a Pro, both also switch the power to your board and
measure what it draws.

## Get it

Download the archive for your computer from the [latest
release](https://github.com/Escapement-Project/verge/releases/latest), unpack it, and plug your
probe in. Then:

```
verge list      # what's plugged in. This changes nothing
verge update    # put the latest Verge on it
```

`verge update --stock` puts NXP's firmware back. [Install
Verge](https://escapement-project.github.io/verge/docs/getting-started/) goes through all of it,
with what Linux and macOS need the first time.

## Use it

- [Load and debug a program](docs/load-and-debug.md)
- [See your printouts](docs/printouts.md)
- [Measure your board's current](docs/measure-current.md)
- [Scripts and many probes](docs/scripts.md)
- [Debug over cJTAG](docs/debug-over-cjtag.md)
- [Use it from your own program](docs/own-program.md)
- [Something wrong? Get help](docs/help.md)

To look something up: [the verge command](docs/command.md), [the desktop app](docs/desktop-app.md)
and [energy readings in detail](docs/energy.md).

## Build it

With [Rust](https://rustup.rs) installed:

```
cargo build --release
```

That makes `target/release/verge`, the command, and `target/release/verge-gui`, the app. On Linux
you need the libudev headers first: `libudev-dev` on Debian and Ubuntu, `systemd-devel` on Fedora.

[CONTRIBUTING.md](CONTRIBUTING.md) says how the code is laid out, how to test it, and how to send a
change. [RELEASING.md](RELEASING.md) says how a release is made.

## Licence

Apache-2.0, in `LICENSE`. The app's fonts are under the SIL Open Font License, and its About window
shows their licence texts. Each release archive also has `THIRD-PARTY-LICENSES.html`, with the
licences of the libraries inside the programs.

Verge's icon in `gui/icons/` is one of the Escapement Project's marks, under CC BY 4.0 in
`gui/icons/CC-BY-4.0.txt`. Credit the Escapement Project. Use the marks to refer to the project or
its tools. Don't use them, changed or not, as another project's mark, or to suggest that the project
made or endorses something it didn't.
