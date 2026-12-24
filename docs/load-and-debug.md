# Load and debug a program

With Verge on it, the probe works like any other debug probe. Connect it to your board, tell your
debugger which chip you have, and load your program.

This page uses [probe-rs](https://probe.rs), a free debugger that runs in a terminal and in VS Code.
It's what we use ourselves. If you already have another one set up, skip to [Other
debuggers](#other-debuggers).

## Connect your board

Many boards have a small 10-pin debug connector, with pins 1.27 mm apart. If yours does, the probe's
ribbon cable is all you need. It goes from J6 on the small probe, or J7 on the Pro, to that
connector, with pin 1 to pin 1.

If yours doesn't, wire it by hand. Ordinary jumper wires don't fit the probe's connector, because
its pins are 1.27 mm apart too. Get a small adapter board that brings the 10 pins out to a normal
2.54 mm header, often sold as a Cortex debug or SWD breakout. The ribbon cable goes into the
adapter, and jumper wires go from there to your board:

| Pin on the probe | Connect it to |
| --- | --- |
| 1 | your board's supply, so the probe knows which voltage to use |
| 2 | SWDIO |
| 3 or 5 | GND |
| 4 | SWCLK |
| 10 | reset, which you can leave out |

The probe works with boards that run at 1.2 to 5 V. Leave pin 7 unconnected. The drawings of [the
small probe](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#mcu-link-J6) and [the
Pro](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#pro-J7) show where each pin
is.

Your board also needs power. The small probe can't give it any, so use the board's own supply or USB
cable. The Pro can power it through the debug cable: fit the jumper on
[J6](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#pro-J6), check that
[J5](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#pro-J5) is set to your
board's voltage, and run `verge power on`. Only do that if nothing else is powering the board.

## Get probe-rs

On Linux or a Mac:

```
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/probe-rs/probe-rs/releases/latest/download/probe-rs-tools-installer.sh | sh
```

On Windows, in PowerShell:

```
irm https://github.com/probe-rs/probe-rs/releases/latest/download/probe-rs-tools-installer.ps1 | iex
```

probe-rs has [other ways to install it](https://probe.rs/docs/getting-started/installation/),
Homebrew among them.

## See if your chip answers

```
probe-rs list
probe-rs info
```

The first should show the probe. The second asks the chip on the other end what it is, so if it
prints something about your chip, the wiring is right.

You'll also need the name probe-rs has for your chip. This lists them all, so search it for yours:

```
probe-rs chip list
```

## Load your program

Use the ELF file your build makes. It often ends in `.elf`, and Rust gives it no ending at all. With
your chip's name in place of `CHIP`:

```
probe-rs run --chip CHIP firmware.elf
```

That loads the program, starts it, and shows what it prints over RTT until you press Ctrl-C. To load
it and leave it running instead:

```
probe-rs download --chip CHIP firmware.elf
probe-rs reset --chip CHIP
```

Don't use `verge update` for this. It installs firmware on the probe itself, not on your board.

## Debug in VS Code

If you already use the Cortex-Debug extension with OpenOCD, you can keep it: [Other
debuggers](#other-debuggers) has the line to change. Otherwise, install the extension called
[probe-rs](https://marketplace.visualstudio.com/items?itemName=probe-rs.probe-rs-debugger), then put
this in `.vscode/launch.json`, with your chip and the path to your program:

```json
{
  "version": "0.2.0",
  "configurations": [
    {
      "type": "probe-rs-debug",
      "request": "launch",
      "name": "Debug on my board",
      "cwd": "${workspaceFolder}",
      "chip": "CHIP",
      "flashingConfig": { "flashingEnabled": true },
      "coreConfigs": [{ "programBinary": "build/firmware.elf" }]
    }
  ]
}
```

Press F5, and it loads the program and starts debugging. [probe-rs's own
page](https://probe.rs/docs/tools/debugger/) has the other settings.

## Debug with GDB

```
probe-rs gdb --chip CHIP
```

Leave that running, and in GDB connect with `target remote :1337`.

## Other debuggers

Verge speaks CMSIS-DAP, the same standard NXP's firmware uses. Any debugger that works with CMSIS-DAP
probes works with it, such as OpenOCD, pyOCD, Keil MDK and IAR Embedded Workbench. Set it up as you
would for any other CMSIS-DAP probe:

- **OpenOCD** needs `interface/cmsis-dap.cfg`. With Cortex-Debug in VS Code, that's the first entry
  in `configFiles`, before the one for your chip.
- **pyOCD** finds the probe by itself.
- **PlatformIO** needs `upload_protocol = cmsis-dap` and `debug_tool = cmsis-dap` in
  `platformio.ini`.
- **The Arduino IDE** depends on the package for your board. For an STM32, choose the upload method
  OpenOCD DapLink (SWD), which the STM32 package has from version 2.9.0. For a Raspberry Pi Pico,
  the Earle Philhower package calls it Picoprobe/Debugprobe (CMSIS-DAP).

Tools that only work with a J-Link won't work with Verge.

## If it doesn't connect

- Check that the board has power, and that its ground is connected to the probe's.
- Try a slower clock by adding `--speed 1000`. Long or loose wires often need it.
- If your program puts the chip to sleep or reuses the debug pins, the debugger may never get in.
  Connect pin 10 to the chip's reset and add `--connect-under-reset`.
- Close anything else that's using the probe, such as another debugger or an editor.

Still stuck? [Ask us](help.md#ask-us). If it's the probe that doesn't show up, and not your chip,
[Something wrong? Get help](help.md) goes through that.
