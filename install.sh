#!/usr/bin/env bash
# Build and install gsr-gui into ~/.local (no root needed).
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release
bin="$HOME/.local/bin"
mkdir -p "$bin" "$HOME/.config/autostart" "$HOME/.local/share/applications"
for b in gsr-daemon gsr-ctl gsr-settings; do install -m755 "target/release/$b" "$bin/$b"; done
# The portal identifies the daemon by this id (needed for global shortcuts on KDE).
cat > "$HOME/.local/share/applications/io.github.kashanqq.GsrGui.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=GPU Screen Recorder GUI
Exec=$bin/gsr-daemon
Icon=media-record
NoDisplay=true
DESK
cat > "$HOME/.config/autostart/gsr-gui.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=GPU Screen Recorder GUI
Exec=$bin/gsr-daemon
Icon=media-record
X-GNOME-Autostart-enabled=true
DESK
echo "Installed to $bin. Make sure it is in PATH."
echo "KDE/GNOME: shortcuts are requested via the portal (Alt+F9 / Alt+F10 / Alt+Z)."
echo "Hyprland: see contrib/hyprland.lua"
