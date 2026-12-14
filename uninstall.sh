#!/usr/bin/env bash
set -euo pipefail

units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
if [[ -f "$units/x3.service" ]]; then
    systemctl --user disable --now --quiet x3.service || true
    rm -f "$units/x3.service"
    systemctl --user daemon-reload || true
fi

data="${XDG_DATA_HOME:-$HOME/.local/share}"
rm -f "$data/applications/io.github.SaiAnumula.x3.desktop" \
    "$data/icons/hicolor/scalable/apps/x3-mouse.svg" \
    "$data/icons/hicolor/scalable/apps/x3-mouse-low.svg"

if cargo install --list | grep -c '^x3 ' >/dev/null; then
    cargo uninstall --quiet x3
fi

echo "Removed x3. Your settings are still in ${XDG_CONFIG_HOME:-$HOME/.config}/x3 and ${XDG_STATE_HOME:-$HOME/.local/state}/x3."
rule=/etc/udev/rules.d/70-x3-mouse.rules
if [[ -f "$rule" ]]; then
    echo "To remove the udev rule: sudo rm $rule && sudo udevadm control --reload-rules"
fi
