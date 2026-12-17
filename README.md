# MicaRail

A manual Rust + Slint shell preview for Niri. The floating panel, control center, calendar and settings run alongside the existing desktop. All use Wayland layer-shell, keyboard interactivity `none` and an exclusive zone of zero. They respect reserved space and can cover application content. No session files or startup entries are installed.

## Run

Build inside a Linux environment with a Rust toolchain compatible with the lockfile, a linker, pkg-config, Wayland client, xkbcommon, fontconfig and PAM development libraries. The optional sound widget needs `pactl` with a PulseAudio or pipewire-pulse server.

For a first look in a Niri session, run `./target/debug/micarail --demo --controls` after building. The default Drift layout puts the active workspace and application on the left, the clock in the center and system readings and controls on the right. To try it from an existing profile, choose **Designs → Drift** and **Widgets → Default layout**. Cancel restores your previous preferences.

From the project directory, create a private profile once and start the panel with settings open.

```sh
cp -n niri.toml panel.local.toml
cargo run --locked -j 1 -- --config panel.local.toml --settings
```

On subsequent starts, run `./target/debug/micarail --config panel.local.toml`. Close with Ctrl+C or send SIGTERM to the printed PID. Check `micarail-preview`, `micarail-controls`, `micarail-calendar` and `micarail-settings` with `niri msg layers`.

- Run `./target/debug/micarail --config mist.toml` for [Mist](mist.toml), a 30-pixel panel with translucent groups, a long date and the current application. Select **Colors → Widget style → Capsules** for the same surface treatment on an existing layout.
- Try `./target/debug/micarail --config twilight.toml` for the [Twilight profile](twilight.toml) and select **Behavior → Focus** and **Layout → Stacked** to try an expanding workspace label and a two-line clock. Copy the file before saving edits.
- With no file argument, MicaRail uses the [embedded Niri profile](niri.toml). Apply keeps changes for this session. No Noctalia settings are imported.
- Use `--config config.toml` for the [minimal preset](config.toml) with only workspaces and the clock. Copy it before saving personal changes.
- Use `--demo` for simulated workspaces, keyboard, overview, sound and system readings. Clicks and scrolling stay local. The clock still shows local time and the panel requires layer-shell.

## Control center

Start with `./target/debug/micarail --config orbit.toml --controls` to try [Orbit](orbit.toml). Use a copy of the profile for personal edits. Choose either `--controls` or `--settings` at startup.

Click the sliders icon or a system reading to toggle the control center. Click the time to open the calendar. The close button dismisses the surface. The control center shares the existing Niri stream, workspace model, clock and audio service with the panel.

Use **Controls** in the editor or set the following top-level TOML array to change the order of the cards. Omit a card to hide it. Each card can appear once.

```toml
cards = ["workspaces", "shortcuts", "audio", "system", "colors"]
```

- **Shortcuts** mirrors enabled overview and keyboard buttons.
- **Workspaces** shows the active application on each visible workspace. Click to switch. Drag the strip to see additional workspaces.
- **Audio** uses the volume widget. Click the speaker to mute or set the default output level by releasing the slider. Zero and mute are independent.
- **System** shows the enabled CPU, memory and battery readings, including their percentages when the panel uses icons only. A dash means no reading is available.
- **Colors** changes the panel palette and day mode for the session. Open Panel settings and save to keep these choices. Cancel in the editor returns to the theme active when the editor opened.

## Edit the panel

Choose Panel settings in the control center, right-click the settings icon, right-click an empty area of the panel or run `kill -USR1 PID` with the printed process ID. Changes appear immediately on the panel.

- **Designs** offers Drift, Pearl, Ember, Moonrise, Glacier, Candy, Linen and Terminal. Each look preserves widget placement.
- **Colors** adjusts the palette, light or dark mode, widget surfaces, active marker, opacity and border.
- **Layout** controls screen edge, clock layout, height, radius, margins, padding, widget gap, font and text size.
- **Widgets** assigns each module to Left, Center, Right or Off. The arrows move it within its zone. The number gives its position. Keep at least one widget enabled. **Default layout** and **Minimal** replace only the three widget lists.
- **Controls** reorders, hides or restores cards. Cards that depend on disabled widgets keep their position until those widgets return.
- **Icons** adjusts the size, weight and tint of panel symbols, the volume label and system percentages.
- **Behavior** selects full or compact width, workspace labels, empty workspace visibility, 12/24-hour time, date visibility and animation.

Cancel restores the previous panel settings. Save writes to the selected regular TOML file through a temporary file in the same directory. It checks for external edits before replacing the file. Close the editor before using `kill -HUP PID` to reload disk changes. An invalid reload keeps the last working panel. Reload with no file resets session edits to the embedded profile.

## Widgets

| Key | Behavior |
| --- | --- |
| `settings` | Opens quick controls on click and the editor on right-click, even while Niri IPC is offline. |
| `overview` | Toggles Niri overview and reflects the current state. |
| `workspaces` | Click to focus by stable workspace ID. Scroll to cycle through visible workspaces with wraparound. Named workspaces fall back to their number. Urgent workspaces are marked. |
| `application` | Shows the icon and name of the active application on the selected output. Hides on empty workspaces. Window titles are never displayed. |
| `layout` | Shows the first two letters of the Niri layout name. Click to switch to the next layout. |
| `volume` | Shows the default output volume. Click to toggle mute or scroll in five-point steps within 0–100%. Reload after an audio server disconnect. |
| `cpu` | Shows busy CPU time across all cores over the last sampling interval. The first reading needs two samples. |
| `memory` | Shows the percentage of RAM in use based on total and available memory. |
| `battery` | Shows the first available system battery and a bolt while charging. Hides on the panel without a valid reading. |
| `mode` | Switches MicaRail between light and dark. Open settings and save to keep the change in a profile. |
| `clock` | Shows local time and schedules the next update at the minute boundary. With settings closed, click the clock to toggle the month calendar. Use the arrows or scroll over the grid to change months. Today returns to the current month. The week starts on Monday. |

The system widgets share one background worker. Enabled CPU and memory widgets read Linux `/proc/stat` and `/proc/meminfo` every two seconds. Battery readings use `/sys/class/power_supply` every 30 seconds. Disabling all three stops the worker. Demo mode skips the worker entirely.

Live clicks on Niri and audio controls affect the running session. Cancel only rolls back panel preferences. Niri widgets share one reconnecting event stream. On disconnect, stale targets disappear and “Niri offline” appears. Removing all Niri widgets stops the stream. Removing the volume widget stops its `pactl subscribe` process.

## TOML reference

- Set `left`, `center` and `right` to ordered arrays of unique widget keys. Choose `edge = "top"` or `"bottom"`. Optional `output = "DP-1"` selects one connector reported by `niri msg outputs`. The first output is used by default. Reload after display changes.
- Set `compact = true` to center a content-sized layer. Its three groups follow one another in order. With `compact = false` (default), the middle group stays centered when space permits. It shifts sideways to avoid the outer groups. Drag horizontally if all three groups together exceed the available width.
- Dimensions are logical pixels. Set `height` to 30–96 and `radius` to 0–half the height. Set `margin` (outer edge and sides), `padding` (inner sides) and `gap` (between widgets in one zone) to 0–64.
- Choose an installed `font` family. Set `font_size` to 10–24, at most the height minus 18. The renderer can substitute a missing font.
- Choose `palette` from `amber`, `lavender`, `sky`, `mint`, `rose`, `coral`, `lime` and `slate`. Set `light = true` for the day variant.
- Choose `treatment` from `soft`, `plain`, `tiles` and `capsules`. Capsules draws separate outlines over the panel surface. The full layer still accepts pointer input between widgets. Set `marker` to `fill`, `ring` or `line`. Set `opacity` to 50–100 and `border` to true or false.
- Set `icon_size` to 14–24, `bold_icons` to true or false and `icon_tint` to `neutral`, `accent` or `color`. Set `volume_label` to `auto`, `icon` or `percent`. Set `metric_labels = false` to hide system percentages on the bar.
- Set `motion = false` for immediate changes. Motion follows workspace changes, hover, setting changes and tab navigation. There is no idle animation.
- Use `labels = "numbers"`, `"names"`, `"dots"`, `"apps"` or `"focus"`. Apps shows the active application icon for each workspace. A hollow dot marks an empty workspace. Missing icons use a category glyph or a window outline. Focus expands only the active name or number. With `hide_empty = true`, active, named and urgent workspaces remain visible. Set `show_date` and `twelve_hour` independently. Set `stacked_clock = true` to put the date below the time when visible.

MicaRail looks up PNG and SVG icons in installed XDG desktop entries and icon directories, including matches by `StartupWMClass`. It never launches a desktop entry. The index lasts for the process lifetime. Restart after installing new applications. To override an ambiguous Niri application ID, put this optional table **after** the top-level keys. Use exact IDs as keys and installed icon names as values.

```toml
[app_icons]
"org.example.Editor" = "text-editor"
```

The preview targets one output. The settings editor needs 680 × 560 logical pixels. On small displays try dots, compact system icons or the minimal widget layout.

## Implementation

[SlintLu](https://github.com/LunaDashWM/SlintLu/tree/d3831e48ef562612e4c42ebf56a781c12b5031ab) is a GPL-3.0-only library dependency. Review distribution obligations before shipping binaries. This revision predates automatic clipboard history. Its manifest specifies Slint 1.18. MicaRail pins the matching compiler and library, disables SlintLu default features, and uses the software renderer. The build script compiles [panel.slint](ui/panel.slint). The Wayland platform must support [layer-shell](https://wayland.app/protocols/wlr-layer-shell-unstable-v1) before any window is shown.

[Noctalia legacy-v4](https://github.com/noctalia-dev/noctalia/tree/legacy-v4) informed the workspace, clock and calendar behavior. See the [port notes](docs/roadmap.md#legacy-v4-port) and [MIT notice](docs/licenses/noctalia-v4.txt). MicaRail uses compiled Slint components and system fonts. No QML, Quickshell or Noctalia assets are bundled.

```sh
cargo fmt --check
cargo check --locked -j 1
cargo clippy --all-targets --locked -j 1 -- -D warnings
cargo test --locked -j 1
```

See the [roadmap](docs/roadmap.md) for subsequent stages.
