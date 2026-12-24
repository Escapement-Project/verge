# Debugging over cJTAG

cJTAG is JTAG on two wires instead of four. On TI's CC13xx and CC26xx chips it leaves the program two
more pins. Verge speaks cJTAG, and NXP's firmware doesn't.

Your debugger has to speak it too. The cJTAG commands for CMSIS-DAP probes are still a proposal, so
no probe-rs release has them. There is a build of probe-rs that does. This page installs it beside
the probe-rs you may already have.

## What you need

- An MCU-Link or MCU-Link Pro running Verge v0.3.0 or later. `verge list` shows what yours runs.
- A chip with cJTAG. We've used it with one, TI's CC1312R1.
- [Rust](https://rustup.rs). On Linux, also the libudev headers: `libudev-dev` on Debian and Ubuntu,
  `systemd-devel` on Fedora.

## Wire it

cJTAG uses the same two pins as SWD, under other names. A standard 10-pin Cortex debug cable connects
everything. To wire it by hand, these are the pins of the probe's debug connector, J6 on the MCU-Link
and J7 on the Pro:

| Pin | Connect to |
| --- | --- |
| 1 | the target's supply, so the probe knows its voltage |
| 2 | TMSC, the pin also called TMS or SWDIO |
| 3 or 5 | ground |
| 4 | TCKC, the pin also called TCK or SWCLK |
| 10 | reset |

## Check it

verge can read a chip's memory over cJTAG, with nothing else installed:

```
verge read --chip CC1312R --protocol cjtag b32 0 4
```

It prints the first four words of the chip's flash. If it can't connect, check that the target has
power and that ground is connected, then try a slower clock with `--speed 1000`.

## Install probe-rs with cJTAG

```
cargo install --locked --git https://github.com/CordlessCoder/probe-rs --tag cmsisdap-cjtag-20261222 --root probe-rs-cjtag probe-rs-tools
```

This builds it into a new folder, `probe-rs-cjtag`, in the folder you run it from. A probe-rs you
installed before stays as it is.

## Load a program

Add `--protocol cjtag` to the probe-rs commands you know:

```
probe-rs-cjtag/bin/probe-rs download --chip CC1312R --protocol cjtag firmware.elf
probe-rs-cjtag/bin/probe-rs reset --chip CC1312R --protocol cjtag
```

Loading and verifying a program, resetting and halting the chip, and reading and writing its memory
all work on a CC1312R1. We haven't tried breakpoints, RTT logs or a GDB session over cJTAG, or any
other chip. If you do, [tell us how it went](https://github.com/Escapement-Project/verge/issues).

## Going further

- [Speeds and
  limits](https://github.com/Escapement-Project/mculink-verge/blob/HEAD/docs/wires.md#cjtag) has the
  cJTAG formats Verge offers and how fast each one is.
- [cJTAG targets](https://github.com/Escapement-Project/mculink-verge/blob/HEAD/docs/cjtag-targets.md)
  and [Host
  interface](https://github.com/Escapement-Project/mculink-verge/blob/HEAD/docs/host-interface.md#cjtag-0x95-0x96-and-0x97)
  are for writing a debugger's cJTAG support.
