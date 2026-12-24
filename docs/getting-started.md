# Getting started

Verge is open CMSIS-DAP firmware for NXP's MCU-Link and MCU-Link Pro debug probes. It runs on the
standalone boards. It does not run on an MCU-Link built into an evaluation board.

You install it with verge, a command-line tool. verge also updates Verge, puts NXP's firmware back,
and drives the DIO pins of both probes. On a Pro it also switches the target supply and measures
energy. Its desktop app, verge-gui, does the same in a window.

## What you need

- A standalone MCU-Link or MCU-Link Pro, and a USB cable.
- verge, for Linux, Windows or macOS.
- NXP's LinkServer, installed, if you want to put NXP's firmware back later. verge takes NXP's image
  from it. The tool never downloads NXP's firmware, and the project does not distribute it.

## Install verge

Each verge release has one archive per system:

- Linux on x86_64, with glibc 2.35 or newer;
- Linux on 64-bit ARM, such as a Raspberry Pi with a 64-bit system, with glibc 2.35 or newer;
- Windows on x86_64;
- macOS, one program for both Apple silicon and Intel.

Each archive holds both programs: `verge`, and the desktop app `verge-gui` (`Verge.app` on macOS).
Each also holds `LICENSE` and `THIRD-PARTY-LICENSES.html`, the licence of every crate inside.
Beside each archive are a `.sha256` checksum and a minisign signature, made with the same key that
signs the firmware. To check an archive before you unpack it:

```
minisign -V -m verge-v0.3.0-x86_64-linux.tar.gz \
    -P RWRMeVBkfEs9OaKwx3TuHvAtEsmPjKFgKkqGmHxmqqPm/Lj5Uup2/eQX
```

To build verge from source instead, see [Building](../README.md#building) in its README.

### The desktop app on Linux

The Linux archive's `share` folder holds the app's menu entry and icons. Put `verge-gui` on your
`PATH`, then copy them into your home folder from inside the unpacked archive:

```
cp -r share/. ~/.local/share/
```

Your desktop's app menu then lists Verge.

### The desktop app on macOS

Apple hasn't notarized `Verge.app`, so macOS blocks it the first time you open it. To allow it, open
System Settings, then Privacy & Security, and choose Open Anyway beside the message about Verge.
After that it opens like any other app. Move it to Applications first if you want it there.

### USB permissions on Linux

On Linux, your user needs permission to open the probe. A udev rules file gives it to whoever is
logged in at the computer, and to members of the `plugdev` group. The file is in the archive, and [in
verge's
repository](https://github.com/Escapement-Project/verge/blob/HEAD/cli/package/linux/69-mculink-update.rules).
From the folder it's in:

```
sudo cp 69-mculink-update.rules /etc/udev/rules.d/
sudo udevadm control --reload
```

Then plug the probe in again. If you already use probe-rs, its rules cover debugging, but not
updating the probe.

Over SSH, or for the user a CI runner works as, it takes the group. Add the user to it, with that
user's name for `USER`:

```
sudo groupadd --force --system plugdev
sudo usermod --append --groups plugdev USER
sudo udevadm control --reload
sudo udevadm trigger
```

It counts from that user's next login, or once the runner has restarted.

## See what is attached

```
verge list
```

`verge list` lists every MCU-Link attached: its USB port and serial number, the firmware it runs,
its board, and how verge can update it. `verge` on its own does the same. `-v` adds what the
firmware says about itself. Nothing changes on the probe.

## Put Verge on the probe

```
verge update
```

`update` installs the latest Verge release on the probe. It checks the release's signature and
checksum before it writes anything. It asks before it downloads, showing the repository, the tag and
the size, and asks again before it flashes. `--yes` answers both questions for you.

A probe running NXP's firmware from V3.122 on updates without a jumper. So does a probe already
running Verge. Older NXP firmware needs the ISP jumper, fitted before you plug the probe in: J3 on the
standalone MCU-Link, J4 on the MCU-Link Pro. verge tells you which case you have, and [Updating and
recovery](updating.md) covers each one.

With more than one probe attached, name the one you mean with its serial number:

```
verge --serial EV3E7A91C2 update
```

At a terminal, verge asks which one instead.

## Check it

Run `verge list` again. The probe lists as running Verge, with its build, such as `Verge, build
v0.3.0`.

Any CMSIS-DAP host can use the probe. Verge keeps the USB vendor and product IDs NXP's firmware
uses, `0x1FC9:0x0143`, so a tool that knows the MCU-Link finds it. [Probes and
jumpers](https://github.com/Escapement-Project/mculink-verge/blob/HEAD/docs/probes.md#how-the-probe-shows-up)
says how it shows up in a listing. [Wires and
clocks](https://github.com/Escapement-Project/mculink-verge/blob/HEAD/docs/wires.md) says which
wires and clocks it offers.

## Put NXP's firmware back

```
verge update --stock
```

verge takes the newest `MCU-LINK_CMSIS-DAP_V*.s19` it finds in your LinkServer install: under `/opt`
or `/usr/local` on Linux, `/Applications` on macOS and `C:\NXP` on Windows. `--stock DIR` looks in a
directory you name instead, and `--file` takes an image file.

## Where next

- [The verge command](command.md): every command, and the doc for each.
- [The desktop app](desktop-app.md): updates and the bench, in a window.
- [Probes and
  jumpers](https://github.com/Escapement-Project/mculink-verge/blob/HEAD/docs/probes.md): what each
  probe has, and what each jumper turns off.
