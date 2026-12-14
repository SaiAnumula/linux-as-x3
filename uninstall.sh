#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
if [[ -f "$units/x3.service" ]]; then
    if ! { command -v systemctl >/dev/null && systemctl --user disable --now --quiet x3.service 2>/dev/null; }; then
        echo "No systemd user session, so x3 wasn't stopped. It stops when you log out."
    fi
fi
# Without a user session, disable can't run, so the enable symlink is removed by hand.
rm -f "$units/x3.service" "$units/graphical-session.target.wants/x3.service"
if command -v systemctl >/dev/null; then
    systemctl --user daemon-reload 2>/dev/null || true
fi

data="${XDG_DATA_HOME:-$HOME/.local/share}"
rm -f "$data/applications/io.github.SaiAnumula.x3.desktop" \
    "$data/icons/hicolor/scalable/apps/x3-mouse.svg" \
    "$data/icons/hicolor/scalable/apps/x3-mouse-low.svg"

# install.sh runs `cargo install --path .` from this directory, and cargo lists
# that install as "x3 v<version> (<absolute path>):". Any other x3 crate isn't ours.
removed="service, launcher entry and icons"
if ! command -v cargo >/dev/null; then
    echo "cargo isn't on PATH, so the x3 binary wasn't removed. Run 'cargo uninstall x3' once it is."
elif ! list="$(cargo install --list)"; then
    echo "cargo couldn't list what it has installed, so the x3 binary wasn't removed."
elif ! installed="$(grep '^x3 v' <<< "$list")"; then
    echo "cargo has no x3 installed, so there was no binary to remove."
elif [[ "$installed" == "x3 v"*" ($(pwd -P)):" ]]; then
    cargo uninstall --quiet x3
    removed="binary, $removed"
else
    echo "The x3 that cargo has installed isn't from this checkout, so it was left in place: ${installed%:}"
fi

echo "x3's $removed are gone. Your settings are still in ${XDG_CONFIG_HOME:-$HOME/.config}/x3 and ${XDG_STATE_HOME:-$HOME/.local/state}/x3."
rule=/etc/udev/rules.d/70-x3-mouse.rules
if [[ -f "$rule" ]]; then
    echo "To remove the udev rule: sudo rm $rule && sudo udevadm control --reload-rules"
fi
