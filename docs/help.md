# Something wrong? Get help

Start with this. It only looks, so it can't make anything worse:

```
verge list
```

Find what it says below. If nothing here helps, [ask us](#ask-us).

## What verge list says

| It says | What to do |
| --- | --- |
| nothing about your probe | Try another USB cable and another port. Some cables only carry power. |
| `This user may not open the probe` | On Linux, [give yourself permission](getting-started.md#usb-permissions-on-linux). |
| `held by another program`, or `another program has it open` | Close your debugger, and your editor if it has one built in. Then look again. |
| `in ISP mode` | The probe is waiting for firmware. Run `verge isp flash`. |
| `ISP jumper` and no other way to update | [Update it with the jumper](#update-with-the-jumper). |
| `Verge` and a build | The probe is fine. If your debugger can't reach your chip, see [If it doesn't connect](load-and-debug.md#if-it-doesnt-connect). |

## An update stopped halfway

You haven't lost the probe. The part of it that accepts new firmware can't be overwritten, so you
can always try again.

verge prints the command that finishes the job, so run that. If it's gone from your screen, plug the
probe in and run `verge list`. If the probe is in ISP mode, `verge isp flash` puts the latest Verge
on it.

If the probe doesn't show up at all, or it shows up and then stops working, use the jumper.

## Update with the jumper

This works whatever is on the probe, even if it doesn't start.

1. Unplug the probe.
2. Put a jumper on [J3 on the small
   probe](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#mcu-link-J3), or [J4 on
   the Pro](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#pro-J4). The small
   probe has a J4 too, but that one does something else.
3. Plug the probe in. `verge list` now says it's in ISP mode.
4. Run `verge isp flash`, or `verge isp flash --stock` for NXP's firmware.
5. Unplug the probe, take the jumper off, and plug it in again.

If it's still in ISP mode after that, something is holding the same pin low. Check that the jumper
is really off. If another probe is connected to this one's debug pins, disconnect it.

## The debugger can't find the probe

If `verge list` shows the probe but your debugger doesn't:

- Check that there's no jumper on [J5 on the small
  probe](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#mcu-link-J5), or [J13 on
  the Pro](https://escapement-project.github.io/verge/docs/pins-and-jumpers/#pro-J13). It turns
  debugging off.
- If your settings name the probe by its serial number, check the number. It changes when you switch
  between NXP's firmware and Verge.
- Run `verge restart`, which does the same as unplugging the probe and plugging it in again. On a
  Pro, it also turns off the power to your board.

## Ask us

Open an issue on [verge's page on GitHub](https://github.com/Escapement-Project/verge/issues/new).
It's the right place even if you're not sure which part is at fault. Tell us:

- what you did, and what you expected to happen
- what `verge -vv list` prints, and the whole message if there was an error
- what `verge --version` prints, and whether you're on Windows, a Mac or Linux
- which chip or board you're connecting to, if the problem is there

Issues are public, and the listing includes your probe's serial number. Leave that out if you'd
rather not share it.
