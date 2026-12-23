# Feature map

The app has one window and an optional tray icon. Its app id is `io.github.SaiAnumula.x3`, which is also the launcher file's name. Only one instance runs, and launching it again shows the existing window.

## Window

The 960×680 window shrinks to 720×560. The 3D preview fills the window; the mouse sits centered in the space left of the right-hand column. Drag the model to rotate it; a flick keeps it turning briefly. It holds that angle until you hover a section, switch pages or change DPI. The preview draws only while something changes (a drag, a hover glide, a color or stage pulse), so an idle window uses no CPU. The background waves drift only while the model moves. If OpenGL 3.3 or GLES 3 is unavailable, a centered `3D preview unavailable` replaces the model and the controls still work.

| View | Control or selector | Behaviour |
|---|---|---|
| Top left | `.brand`, `.status` | `Attack Shark X3` followed by the latest write result or the connection state: `Sending…`, `Saved to mouse`, `Waiting for the mouse. Changes go out when it wakes.`, `Waiting for the mouse. Changes go out when it's connected.` (no receiver or cable), the title of the current `.alert` (`Power settings rejected`, `Device connection stopped`), `Connected` or `Not connected`. |
| Top left | `.battery`, `.meta` | Battery gauge and percentage (`Battery unknown` until a reading arrives), then the link (`2.4 GHz`, `USB`, `Asleep`, `Offline`, `Unavailable`). `Unavailable` means the mouse could not be opened, for example without the udev rule; hover the link for the reason. A replugged receiver or cable is picked up within about a second; one that stays plugged in but keeps dropping is retried after 2 to 32 seconds. The gauge is green above 50%, amber from 21% to 50%, and red at 20% or below the notification threshold. Hover for the age of the reading. The cable supplies no battery readings. |
| Column header | Gear button (`emblem-system-symbolic`) | Switches the column between the mouse controls and App settings. |
| Under the column header | `.alert.warning`, `.alert.error` | Stays on both pages. A rejected write (`DPI and sensor settings rejected`, `Power settings rejected`, `Polling rate rejected`) says whether that section went back to the last values the mouse accepted or, when those are unknown (a write replayed from an earlier run was refused), kept the refused values, and shows `Report 0x05 · status 2` as selectable text. × dismisses it; the next accepted write of that section also clears it. A stopped device thread shows `Device connection stopped` in red, with no ×. |
| Mouse | `.stages` rows (`.stage.s0`…`.stage.s7`, `.selected`) | The section header reads `Saves automatically`. Click a row to make it the starting stage, marked by the colored edge and a `.tag.start` `Start`; the preview's sensor light takes that stage's color. After the physical stage button is pressed, `.tag.live` `On mouse` marks the stage the mouse reported when no DPI write is pending, until the stages change, a DPI write is sent or confirmed, or the mouse disconnects. The number has no frame until hovered or focused, and the unit lives in the section title. Type a DPI and press Enter or move to another control; switching to another window keeps the typed value uncommitted. Values snap to multiples of 50 between 50 and 26,000. Stages stay sorted from lowest to highest: a committed value moves to its place, and the starting stage moves with its value. The physical stage button cycles them in this order. Colors stay with row positions. × (`.remove`, dimmed until the row is hovered or focused, reachable with Tab) removes a stage. **Add stage** appends one (up to eight) and focuses it. Edits go to the mouse 350 ms after the last change. |
| Mouse | `.dot` on each stage | Opens a palette of twelve colors and a `#rrggbb` field. Colors stay in the app; the X3 has no light to show them. |
| Mouse | 3D preview | Hover the stages to see the underside. The physical stage button updates the preview and the `On mouse` tag without changing the saved starting stage. |
| Mouse | Polling rate, Debounce, Lift-off distance, Angle snapping, Ripple control, Motion sync | Polling rate offers 125, 250, 500 and 1000 Hz. Hover Debounce to see the wheel and buttons. The other rows show the sensor and skates. |
| Mouse | Sleep and Deep sleep | Hover either timer or the battery line to see the USB-C port. |
| Mouse | `.bar` | Appears for unsaved sensor, polling or timer changes. Apply sends them. Discard restores the last applied values. Neither action reverts DPI edits. |
| App settings | `.swatch`, Move model on hover, Tray icon, Low battery notification, Notify below | Changes save immediately. The accent colors the controls and waves. Turning off **Move model on hover** keeps the camera still when the pointer crosses sections. |
| App settings | **Send all settings to mouse** (`AdwButtonRow` under MOUSE) | Sends the saved DPI stages, sensor switches, debounce, sleep timers and polling rate again. Unsaved changes in the Mouse page's `.bar` are not included. Writes the mouse doesn't confirm stay queued like any other edit. |

Other problems show as toasts: `Not sent: …`, `Could not save settings: …`, `Could not save state: …`, `Tray icon unavailable: …`, and the unreadable-config messages under Files.

A low-battery notification, `Mouse battery low` / `Your X3 is at 10%.`, fires once each time the battery drops below the threshold. It comes from the app (`src/main.rs`), so it works with the tray icon off. **Notify below** goes from 15% to 95%, because the lowest level the mouse reports is 10%. A lower value in an older config file is raised to 15%.

## Tray (`src/tray.rs`)

The icon is `x3-mouse`, or the red `x3-mouse-low` when the battery is below the threshold. The tooltip reads `X3 · 70%`, `X3 · asleep`, `X3 · on cable` or `X3 · not connected`.

Left-clicking the icon opens the window. The right-click menu has a disabled `Battery: …` line, **Open settings** and **Quit**. While the tray is on, closing the window hides it and sends a DPI still being typed.

If the tray host (Waybar, for example) stops, or starts after x3, a hidden window stays hidden for 5 seconds (`TRAY_HOST_WAIT` in `src/main.rs`). If the icon still can't show by then, the window opens.

## Closing and quitting

**Quit** in the tray menu, and × while no tray icon shows, exit at once if every write is confirmed or no mouse is connected. Otherwise the window and icon disappear and the app exits when the mouse has answered, when it is unplugged, or after 15 seconds (`EXIT_WAIT` in `src/main.rs`). If the mouse refuses the change, the window returns with the alert. Launching x3 again before then calls off the exit and shows the window. A SIGTERM, such as at logout, ends the app without waiting.

## Files

- Settings live in `~/.config/x3/config.toml`, or under `$XDG_CONFIG_HOME` when it is set to an absolute path. A symlinked file stays a link, and saves go to its target, which x3 creates if it is missing. `[polling] hz` is 125, 250, 500 or 1000 (default 1000); any other value falls back to 1000. In `[app]`, `accent` accepts `purple` (default), `cyan`, `coral`, `emerald`, `amber` or `ice`. Older files use purple. `hover_pan` (default `true`) and `stage_colors` (eight `0xRRGGBB` integers) are optional; older files get the defaults, and a leftover `dpi_step` is ignored.
- If `config.toml` cannot be parsed, the app renames it to `config.toml.bad-<unix time>`, starts with defaults and shows a toast with the new path. If the rename fails, a toast says changes will not be saved until the file is fixed or removed, and saving stays off.
- The last battery reading and the exact bytes of any write the mouse has not confirmed live in `~/.local/state/x3/state.toml` (`$XDG_STATE_HOME` is honored the same way). The app replays those bytes on its next start. A config whose stages are out of order is sorted on load, and the sorted stages are sent to the mouse once.

## Verification

- `cargo test` covers the report bytes (including bytes the mouse accepted), descriptor parsing, the acknowledgement and queue logic, and the status text.
- `cargo run --example hw_check -- 10` checks the real mouse end to end. Add `--no-write` to only listen.
- `X3_DEBUG=1 x3` logs every frame sent and received.
