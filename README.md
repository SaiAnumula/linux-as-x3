# x3

Battery, DPI, polling rate and click settings for the Attack Shark X3 wireless mouse on Linux. It's a GTK4/libadwaita window with an optional tray icon.

![The x3 window with the mouse preview on the left and the DPI stage and sensor settings on the right](docs/screenshot.png)

- Battery level over the 2.4 GHz receiver, with an optional low-battery notification.
- Up to 8 DPI stages (50 to 26,000 in steps of 50), sent to the mouse as soon as you change them.
- Polling rate (125, 250, 500 or 1000 Hz), click debounce (4 to 50 ms), lift-off distance, angle snapping, ripple control, motion sync and the sleep timers. These are sent when you click Apply.
- Works over the receiver (`1d57:fa60`) or the USB cable (`1d57:fa61`). When both are connected, x3 uses the cable. Bluetooth isn't supported.

The mouse has no way to report its settings, so x3 stores whatever it last sent in `~/.config/x3/config.toml` (or under `XDG_CONFIG_HOME` if set). The mouse confirms each write. If a write goes unconfirmed, for example because the mouse is asleep, x3 keeps it queued and resends it when the mouse wakes. Over the receiver, the mouse's confirmations come back garbled while it's moving, so a write sent mid-motion stays queued until the mouse is still. If the mouse refuses a write, x3 puts those settings back to the last ones the mouse accepted.

If the config file can't be parsed, x3 moves it to `config.toml.bad-<unix time>` next to the original and starts with defaults. The pending-write queue and last battery reading are in `~/.local/state/x3/state.toml` (or under `XDG_STATE_HOME`).

## Install

You need Rust 1.92 or newer (from [rustup](https://rustup.rs)), GTK 4, libadwaita 1.6 or newer, and the EGL headers:

```sh
sudo pacman -S --needed base-devel gtk4 libadwaita
sudo dnf install gcc pkgconf-pkg-config gtk4-devel libadwaita-devel libglvnd-devel
sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev libegl-dev
```

The lines are for Arch, Fedora, and Debian 13 or Ubuntu 25.04 and later. Ubuntu 24.04 ships libadwaita 1.5, which is too old.

Then clone, build and install:

```sh
git clone https://github.com/SaiAnumula/linux-as-x3.git
cd linux-as-x3
./install.sh
```

This installs `x3` with `cargo install`, along with the tray icons, a launcher entry and a systemd user service. Reading and writing the mouse also needs a udev rule, which takes root once:

```sh
sudo install -Dm644 data/70-x3-mouse.rules /etc/udev/rules.d/70-x3-mouse.rules
sudo udevadm control --reload-rules
sudo udevadm trigger --subsystem-match=hidraw
```

## Use

Run `x3` or open **X3 Mouse** from your launcher. Running `x3` again while it's open brings up the existing window.

If **Tray icon** is on, closing the window leaves x3 in the tray. Left-click the icon to open the window, or right-click it for the battery level, **Open settings** and **Quit**. The icon turns red when the battery is below the notification threshold.

The systemd user service, `x3.service`, starts `x3 --background` with the graphical session. That works on any desktop that starts `graphical-session.target` (KDE Plasma, GNOME, and Hyprland or Sway under uwsm). Reinstalling restarts it. To turn it off:

```sh
systemctl --user disable --now x3.service
```

**Quit** in the tray menu stops the service until the next login.

When the tray is off, `--background` opens the window as usual.

### Waybar and scripts

`x3 status --json` prints the saved settings and the last battery reading, then exits. It only reads x3's two files, so it works without a display and doesn't contact the mouse.

```sh
$ x3 status --json
{"battery_percent":70,"battery_at":1797000000,"start_dpi":800,"start_stage":2,"polling_hz":1000}
```

- `battery_at` is when the mouse reported that level, in Unix seconds. The battery values update only while x3 is running, and the file can be up to a minute behind the window.
- `start_dpi` and `start_stage` (counted from 1) are the stage marked **Start** in the window. x3 doesn't save the stage you pick with the button on the mouse.
- The DPI and polling values are x3's saved settings. The mouse may not have confirmed them yet.
- Values x3 has never saved are `null`. If a file can't be read, the command prints an error and exits with code 1, and leaves the file as it was.

This Waybar module needs `jq`. It shows the battery level, with the time of the reading in the tooltip. Add `"custom/x3"` to one of your module lists too.

```jsonc
"custom/x3": {
    "exec": "~/.cargo/bin/x3 status --json | jq -c 'select(.battery_percent and .battery_at) | {text: \"\\(.battery_percent)%\", tooltip: (.battery_at | strflocaltime(\"Read %F %H:%M\")), percentage: .battery_percent}'",
    "return-type": "json",
    "interval": 60,
    "format": "X3 {text}"
}
```

## Uninstall

```sh
./uninstall.sh
```

This stops the service and removes the binary, the launcher entry and the icons. It leaves your settings in `~/.config/x3` and `~/.local/state/x3`, and prints the command to remove the udev rule.

## Known limits

- Over the cable the mouse reports no battery level, so x3 shows the last reading from the receiver.
- The mouse can't report its current settings. If you change them with another tool, x3 doesn't know. Use **Send all settings to mouse** in App settings to send x3's saved settings again.
- Button remapping and macros aren't implemented, though the protocol supports them.

## Troubleshooting

Run with `X3_DEBUG=1` to log every report sent to and received from the mouse:

```sh
X3_DEBUG=1 x3
```

`cargo run --example hw_check -- 10` sends the saved DPI, power and polling settings and prints everything the mouse reports for 10 seconds. Add `--no-write` to only listen. The mouse answers only while it's awake. Over the receiver it also needs to be still, so nudge it to wake it and then let go.

## Credits

The report layouts are from [asctl](https://github.com/yourchocomate/attacksharkx3) by Habibur Rahman and [x3ctl](https://github.com/Elektrik1/x3ctl), both MIT licensed. Neither project's code is included here. This project measured the acknowledgement status byte and the write pacing on the hardware.

Not affiliated with Attack Shark.

## License

MIT
