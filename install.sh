#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

cargo install --quiet --locked --path .

# Where cargo just put the binary. Launchers and systemd don't read the shell's
# PATH, so the desktop entry and the service get the full path.
bin="${CARGO_INSTALL_ROOT:-${CARGO_HOME:-$HOME/.cargo}}/bin/x3"
if [[ ! -x "$bin" ]]; then
    echo "x3 was built but isn't at $bin. If you set install.root in cargo's config, set CARGO_INSTALL_ROOT to the same path and run this again." >&2
    exit 1
fi
bin="$(realpath -- "$bin")"
if [[ "$bin" == *[\\\"\$\`]* ]]; then
    echo "The path $bin contains a quote, backslash, \$ or backtick, which a launcher entry can't hold. Install to another path with CARGO_INSTALL_ROOT." >&2
    exit 1
fi
# Both file formats expand %, so a literal one is written as %%.
exec_path="\"${bin//%/%%}\""

# Prints file $1 with each line starting with $2 replaced by $3.
replace_line() {
    local line
    while IFS= read -r line; do
        [[ "$line" == "$2"* ]] && line="$3"
        printf '%s\n' "$line"
    done < "$1"
}

data="${XDG_DATA_HOME:-$HOME/.local/share}"
install -Dm644 data/icons/x3-mouse.svg "$data/icons/hicolor/scalable/apps/x3-mouse.svg"
install -Dm644 data/icons/x3-mouse-low.svg "$data/icons/hicolor/scalable/apps/x3-mouse-low.svg"
desktop="$data/applications/io.github.SaiAnumula.x3.desktop"
mkdir -p "$(dirname "$desktop")"
replace_line data/io.github.SaiAnumula.x3.desktop Exec= "Exec=$exec_path" > "$desktop"

units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
mkdir -p "$units"
updating=
[[ -e "$units/x3.service" ]] && updating=1
replace_line data/x3.service ExecStart= "ExecStart=$exec_path --background" > "$units/x3.service"
if command -v systemctl >/dev/null && systemctl --user daemon-reload 2>/dev/null; then
    if [[ -z "$updating" ]]; then
        systemctl --user enable --quiet x3.service
    fi
    if ! systemctl --user is-enabled --quiet x3.service; then
        systemctl --user try-restart x3.service
        echo "x3 still doesn't start with your desktop. To turn that on: systemctl --user enable --now x3.service"
    elif systemctl --user is-active --quiet graphical-session.target; then
        systemctl --user restart x3.service
    fi
else
    echo "No systemd user session, so x3 won't start with your desktop. Run 'x3 --background' from your session's autostart instead."
fi

rule=/etc/udev/rules.d/70-x3-mouse.rules
if ! cmp -s data/70-x3-mouse.rules "$rule"; then
    echo "The mouse needs a udev rule for access. Install it with:"
    echo "  sudo install -Dm644 data/70-x3-mouse.rules $rule && sudo udevadm control --reload-rules && sudo udevadm trigger --subsystem-match=hidraw"
fi
echo "Installed x3 to $bin"
