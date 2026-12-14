# x3

Linux GTK4 / libadwaita 1.6 companion app (Rust 2024, OpenGL 3D mouse view, `ksni` tray) for the Attack Shark X3 mouse over 2.4 GHz receiver (`1d57:fa60`) or USB (`1d57:fa61`).

## Key context
- See `FEATURE_MAP.md` for views, controls, and layout map.
- The mouse cannot report its current settings; last-sent state is stored in `~/.config/x3/config.toml`, and unconfirmed writes queue until the mouse wakes.
- Bluetooth is unsupported; when both USB and receiver are attached, USB takes priority.

## Verification
- Run `cargo clippy --all-targets -- -D warnings && cargo test` before handing back.
- For UI/3D changes, verify visually before handing back and keep changes lean.
