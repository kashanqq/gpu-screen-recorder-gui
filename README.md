# gsr-gui

Lightweight Wayland front-end for [gpu-screen-recorder](https://git.dec05eba.com/gpu-screen-recorder/about/).

- `gsr-daemon` — resident, ~5 MB RSS, 0% CPU idle: global shortcuts (XDG portal), tray indicator (only while recording), recorder process
- `gsr-settings` — thin overlay bar at the top: status, GPU use, expandable settings; exists only while open
- `gsr-ctl` — `toggle | save | settings | status | quit`, for any compositor's own key binds

| Shortcut | Action |
| --- | --- |
| Alt+F9 | start / stop recording (or replay buffer) |
| Alt+F10 | save replay |
| Alt+Z | open / close the bar |

## Requirements

`gpu-screen-recorder`, GTK 4.12+, `gtk4-layer-shell`, `libnotify` (`notify-send`), a Rust toolchain.

## Install

```bash
./install.sh
```

Installs into `~/.local/bin`. Hyprland (Lua config) key binds: `contrib/hyprland.lua`.

Config: `~/.config/gsr-gui/config.toml` (saved automatically from the bar).

Tested on Hyprland with NVIDIA. KDE and GNOME are untested; GNOME has no layer-shell, so the bar is a normal window there.

## License

[MIT](LICENSE)
