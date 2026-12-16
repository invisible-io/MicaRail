# MicaRail

A manual Rust + Slint panel for Niri. One floating top layer shows workspaces on the first output reported by SlintLu and a local date and clock. The current workspace has a filled accent. Click a number to focus that workspace by its stable Niri ID.

## Run

Use a Rust toolchain compatible with the lockfile and a Linux environment with a linker, pkg-config, Wayland client, xkbcommon, fontconfig and PAM development libraries. Run inside a Niri session with the existing shell still running.

```sh
cargo run --locked -j 1 -- --config config.toml
```

Without `--config`, the binary uses the embedded defaults and reads no shell configuration. Use `--demo` for explicitly labeled synthetic workspaces with local clicks and no Niri IPC. Demo still needs Wayland layer-shell.

Close with Ctrl+C or send SIGTERM to the printed PID. Nothing is installed or added to autostart. The surface uses the namespace `micarail-preview`, keyboard interactivity `none` and exclusive zone zero. It respects reserved space and can cover the top of an application. Check the surface with `niri msg layers`.

## Configure

Start from [config.toml](config.toml). All keys are required. Send `kill -HUP PID` with the printed process ID after saving. A failed read or validation leaves the current preview running. A successful reload recreates the layer and its enabled services.

- Each of `left`, `center` and `right` is an ordered array. Use `"workspaces"` and `"clock"` at most once each. Keep at least one widget. Remove a widget from all zones to disable it.
- Dimensions are logical pixels. Set `height` to 30–96 and `radius` to 0–half the height. Set `margin` (outer top and sides), `padding` (inner sides) and `gap` (between widgets in one zone) to 0–64.
- Choose an installed `font` family. Set `font_size` to 10–24, at most the height minus 18. The renderer can substitute a missing font.
- Choose `palette = "amber"` or `palette = "lavender"`. Set `motion = false` for immediate state changes.

The clock schedules a one-shot timer for the next minute. Workspaces use Niri's event stream. On disconnect the panel clears stale targets, displays “Niri offline” and retries with backoff. Reload after changing outputs. The preview has no overflow menu for crowded layouts.

## Implementation

[SlintLu](https://github.com/LunaDashWM/SlintLu/tree/d3831e48ef562612e4c42ebf56a781c12b5031ab) is a GPL-3.0-only library dependency. Review distribution obligations before shipping binaries. This revision predates automatic clipboard history. Its manifest specifies Slint 1.18. MicaRail pins the matching compiler and library, disables SlintLu default features, and uses the software renderer. The build script compiles [panel.slint](ui/panel.slint). The Wayland platform must support [layer-shell](https://wayland.app/protocols/wlr-layer-shell-unstable-v1) before any window is shown.

[Noctalia legacy-v4](https://github.com/noctalia-dev/noctalia/tree/legacy-v4) provided visual reference only. The panel uses original Slint components and system fonts. No QML, Quickshell or Noctalia assets are bundled.

```sh
cargo fmt --check
cargo check --locked -j 1
cargo clippy --all-targets --locked -j 1 -- -D warnings
cargo test --locked -j 1
```

See the [roadmap](docs/roadmap.md) for subsequent stages.
