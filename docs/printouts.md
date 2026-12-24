# See your printouts

Your program prints something, and you want to read it. Where to look depends on how it prints:

| Your program prints | Look at |
| --- | --- |
| to a serial port, as `printf` and `Serial.print` often do | [the serial port](#the-serial-port) |
| over RTT, as Rust's defmt usually does | [RTT](#rtt) |
| over SWO, also called ITM | [SWO](#swo) |

If you're free to choose, RTT is the easiest. It goes over the debug cable, so there's nothing more
to connect.

## The serial port

The probe has a serial port built in, so you don't need a separate USB adapter. Connect it to your
board:

| Your board's | Small probe, J7 | Pro, J19 |
| --- | --- | --- |
| TX | pin 1 | pin 8, the violet wire |
| RX | pin 2 | pin 9, the grey wire |
| GND | pin 3 | pin 1 or 11, the black wires |

The small probe's own labels are easy to read the wrong way round. "TX to Target" is the pin that
goes to your board's TX. The drawings show both connectors: [the small
probe's](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#mcu-link-J7) and [the
Pro's](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#pro-J19).

If your board doesn't run at 3.3 V, the probe needs to know its voltage. The small probe takes it
from the debug cable, so leave that connected. On the Pro, connect J19 pin 14 to your board's
supply.

Now find the port on your computer:

| Your computer | The port |
| --- | --- |
| Windows | a COM port, under Ports in Device Manager |
| Mac | `/dev/cu.usbmodem` and some digits |
| Linux | `/dev/ttyACM0`, or a higher number if you have other devices |

Open it in any serial terminal, such as PuTTY, at the speed your program uses. On Linux or a Mac,
this will do:

```
screen /dev/ttyACM0 115200
```

If Linux says permission denied, add yourself to the group that owns the port and log in again. It's
`dialout` on Debian and Ubuntu, and `uucp` on Arch.

The Pro has a second serial port, on J26, so you may see two. J19's usually comes first. J26 works
at 3.3 V only: your board's TX goes to pin 4, its RX to pin 5 and its GND to pin 1. NXP's manual has
pins 4 and 5 the other way round.

If nothing shows up, or only garbage:

- Check that TX and RX aren't swapped, and that GND is connected.
- Check the speed. Garbage usually means it's wrong.
- Check that there's no jumper on J4 on the small probe, or J14 on the Pro. It turns the serial port
  off.

## RTT

`probe-rs run` shows RTT output as soon as it has loaded your program:

```
probe-rs run --chip CHIP firmware.elf
```

To read from a program that's already running, without loading it again:

```
probe-rs attach --chip CHIP firmware.elf
```

In VS Code, add `"rttEnabled": true` next to `programBinary` in [your
`launch.json`](load-and-debug.md#debug-in-vs-code).

## SWO

SWO uses one more wire of the debug connector, pin 6. The ribbon cable already has it. Your chip has
to send it in UART mode, sometimes called NRZ, because the probe can't read the other kind,
Manchester.

If your program already sets SWO up, this reads it for 10 seconds:

```
probe-rs itm --chip CHIP swo 10000 CLOCK 1000000
```

`CLOCK` is the clock that feeds your chip's trace output, in Hz, and the last number is the speed to
send at. The chip's manual says which clock it is.

[Speeds and
limits](https://github.com/Escapement-Project/mculink-verge/blob/HEAD/docs/wires.md#the-serial-ports)
says how fast SWO and the serial ports can go.
