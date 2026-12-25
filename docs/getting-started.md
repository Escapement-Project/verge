# Install Verge

Verge replaces the firmware NXP puts on the MCU-Link and MCU-Link Pro. You install it with verge, a
small program for your computer. It comes as a command and as a desktop app, and either one will do.

**You can't lose the probe this way.** The part of its chip that accepts new firmware can't be
overwritten, so if an update goes wrong you can always start again, at worst by fitting a jumper.
And if you'd rather have NXP's firmware after all, you can [put it back](#go-back-to-nxps-firmware).

It works on the two probes NXP sells on their own. If your MCU-Link is part of an evaluation board,
Verge won't run on it.

## Download verge

Get the archive for your computer from [verge's latest
release](https://github.com/Escapement-Project/verge/releases/latest) and unpack it wherever you
like:

| Your computer | The file to get |
| --- | --- |
| Windows | the one ending in `x86_64-windows.zip` |
| Mac | the one ending in `universal-macos.tar.gz` |
| Linux PC | the one ending in `x86_64-linux.tar.gz` |
| Raspberry Pi, or another 64-bit ARM Linux | the one ending in `aarch64-linux.tar.gz` |

We haven't tried the Mac version with a real probe yet, so if you use it, [tell us](help.md#ask-us)
how it went.

If you'd rather build it yourself, [verge's README](../README.md) says how.

There's nothing to install: `verge` is the command and `verge-gui` is the app (`Verge.app` on a
Mac). Windows and macOS already have the drivers the probe needs. On Linux, you also need to [give
yourself permission to use the probe](#usb-permissions-on-linux), once. On a Mac, the app is
[blocked the first time you open it](#the-app-on-a-mac).

## Put it on the probe

Plug the probe in, and close any debugger that's using it. In the app, pick the probe, press Install
and then Confirm. Or, in a terminal, first see what verge finds:

```
verge list
```

```text
1-1      QK7RM2VTX8D41  NXP's firmware V3.172
         board          standalone MCU-Link
```

Below that it says how the probe can be updated. This only looks, so nothing on the probe changes.
When you're ready:

```
verge update
```

verge downloads the latest Verge, checks that it's really ours, and asks before it writes anything.
Leave the probe plugged in until it's done.

If the probe runs NXP firmware older than V3.122, verge asks you to fit a jumper first and tells you
which one. You can see where it is on the drawing of [the small
probe](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#mcu-link-J3) or [the
Pro](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#pro-J4).

## Check that it worked

Run `verge list` again, and the probe shows up as running Verge. Your debugger should find it as it
did before, because Verge looks like the same kind of probe to your computer.

One thing does change: the probe gets a new serial number, which starts with `EV`. If a script or a
debugger setting picks the probe by its old number, give it the new one from `verge list`.

## Go back to NXP's firmware

We don't hand out NXP's firmware, so verge takes it from
[LinkServer](https://www.nxp.com/linkserver), NXP's own software for these probes. You don't need it
until you want to go back. Install it, then run:

```
verge update --stock
```

Afterwards `verge list` shows NXP's firmware again. The serial number changes with it, so anything
that picks the probe by its number needs the new one.

If you're done with verge as well, delete the folder you unpacked. On Linux, also delete the
permissions file you copied.

## If something goes wrong

Run `verge list` first. It says what state the probe is in and what to do next. If that doesn't get
you there, [Something wrong? Get help](help.md) goes through each case.

## The details

### USB permissions on Linux

On Linux, your user needs permission to open the probe. A udev rules file gives it to whoever is
logged in at the computer, and to members of the `plugdev` group. The file is in the archive, and
[in verge's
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

### The app on a Mac

Apple hasn't notarized `Verge.app`, so macOS blocks it the first time. Open System Settings, then
Privacy & Security, and choose Open Anyway beside the message about Verge. After that it opens like
any other app. If you want it in Applications, move it there first.

### The app in your Linux menu

To have Verge in your desktop's app menu, put `verge-gui` on your `PATH` and copy the menu entry and
icons from the unpacked archive:

```
cp -r share/. ~/.local/share/
```

The Linux programs need glibc 2.35 or newer.

### Check the download yourself

verge checks the firmware for you. If you also want to check verge itself, each archive has a
`.sha256` file and a [minisign](https://jedisct1.github.io/minisign/) signature beside it. With the
name of your archive in place of this one:

```
minisign -V -m verge-v0.5.0-x86_64-linux.tar.gz \
    -P RWRMeVBkfEs9OaKwx3TuHvAtEsmPjKFgKkqGmHxmqqPm/Lj5Uup2/eQX
```
