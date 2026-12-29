# MicaRail design notes

## Direction

The island clock and the active workspace share an accent fill. The time stays in place while the numbered stop travels along the rail. The current application name settles into place over 152 ms after a focus change and is hidden during overview. The Dock repeats the point and line for running and focused apps. A selected item keeps its input target throughout a transition.

A lighthouse links the scenic clock and the wide calendar. The clock switches from sun to moon at 18:00 and back at 06:00 local time. This is a time cue independent of the forecast. Hovering the clock sweeps the beam across the bay. The calendar keeps the daylight print and opens the forecast from the weather row. A personal photo takes precedence. The glass calendar retains its day ticks.

Quick controls use a 16 px tile radius for grouped actions. The record identifies the music and display shortcut and shifts on hover. It gives no indication of playback. The detail page uses the actual player state. Each audio device has its own mute control, route name, level and slider. The tray caption stays below the icons, and application commands open one level at a time. The two radio buttons open device lists. Their icon colors identify the actions independently of connection state.

Panel settings use a fixed sidebar and footer around a scrollable page. The window ranges from 680 × 560 to 780 × 600 logical pixels. When a centered window would overlap the panel on a short output, it shifts toward the free edge as far as the available height allows. Size sliders share bounds and a value with the fine adjustment buttons. Segmented choices wrap to extra rows when needed. The sidebar and segmented choices move a single beveled highlight under stationary labels. The light edge and tint come from the same rasterizer as the window. The Styles page fits all 15 presets into five rows at the minimum editor size. Each swatch draws the preset’s width, corner radius, group separation and active marker with its own palette. A check marks a matching preset. A custom layout can leave every preset unchecked. Only activation changes the draft.

The sidebar and About page share the [MicaRail icon](../assets/micarail.svg). About places the package version beneath the mark and reads system information once per settings window on a background thread. It groups hardware, graphics, memory and system facts and wraps long device names. The notification center keeps delivery status and Do not disturb in view while application groups scroll. Hiding the body of a pop-up leaves its title and actions accessible.

| Reference | Decision for MicaRail |
| --- | --- |
| [Noctalia gallery](https://noctalia.dev/shell), [bar](https://docs.noctalia.dev/noctalia/v5.7.0/bar/) and [Dock](https://docs.noctalia.dev/noctalia/v5.8.0/dock/) | Let people change the silhouette independently of widget order. Keep the existing legacy-v4 attribution separate from these newer visual references. |
| [DarkShadowShell](https://github.com/shadowww-dev/DarkShadowShell) | Keep grouped settings compact, with aligned controls and visible values. |
| [Serpantinum by ilyamiro](https://github.com/ilyamiro/serpantinum), [preview](https://serpantinum.dev/img/previews/preview_4-1280.webp) and [configuration](https://serpantinum.dev/configure) | Use gaps to group related tools. Reserve expressive artwork for the calendar and clock. |
| [Hover.dev tabs](https://www.hover.dev/components/tabs) and [toggles](https://www.hover.dev/components/toggles) | Move one highlight between fixed controls. Use the same easing for a row selection and a toggle thumb. MicaRail implements both in Slint. |
| [Apple materials](https://developer.apple.com/design/human-interface-guidelines/materials) and [Dock settings](https://support.apple.com/guide/mac-help/desktop-menu-bar-and-dock-mchlws12345m2/mac) | Use a restrained translucent rim on floating surfaces. Enlarge the artwork inside a stable pointer target. Keep a distinct running marker. |
| [GNOME popovers](https://developer.gnome.org/hig/patterns/containers/popovers.html), [Plasma 6](https://kde.org/announcements/megarelease/6/) and [COSMIC](https://system76.com/support/pop-basics) | Place transient controls near the originating group. Give each detail view a clear way back. Keep the panel and application shelf independently configurable. |

The glass treatment uses a tint, vertical lighting and one antialiased edge. The settings sidebar uses the palette accent for all section icons. The settings surface uses its own rounded tint and highlighted rim. A rectangular compositor blur would extend into the transparent corners. No desktop capture or idle animation is needed. Solid treatments give text a consistent backing over patterned wallpapers.

## Color and typography

Each pair lists the surface followed by the accent in sRGB. Accent text must reach 4.5:1 on the opaque surface in both modes. Actual contrast over a wallpaper varies with opacity.

| Preset | Palette | Dark pair | Light pair | Layout |
| --- | --- | --- | --- | --- |
| Beacon | Abyss | `#000C18` / `#DDBB88` | `#EFF5FF` / `#225588` | Compact islands, numbered stops, coastal clock |
| Fjord | Arctic | `#122432` / `#93D9FF` | `#EAF4FA` / `#15597E` | Compact glass, numbered stops |
| Ink | Obsidian | `#171820` / `#D4C7FF` | `#F2F1F8` / `#57458A` | Opaque bar, workspace names |
| Boreal | Aurora | `#102827` / `#7AE2BB` | `#E8F7F1` / `#096048` | Separate groups, application icons |
| Paper | Swiss | `#242222` / `#FFAA98` | `#FAF9F6` / `#B32C18` | Light bar, filled selection |

[Theme](../ui/theme.slint) defines text, muted, active, danger, border and interaction colors. Selection uses shape as well as color. Body text starts at 14 logical pixels, with smaller secondary labels and semibold headings. Use Adwaita Sans or Inter for dense controls. Try IBM Plex Sans for headings or Noto Sans for multilingual labels. The editor filters a short list of installed families through Fontconfig for Russian coverage and falls back to sans-serif when none match. Additional installed families can be named in TOML. No fonts are bundled.

## Motion and cost

Give input priority. Workspace selection updates on press. Changing selection never waits on the animation. Sliders follow the pointer during a drag. The Slint Motion global defines 128 ms for feedback, 152 ms for short transitions, 206 ms for selections and toggle travel, 124 ms for exits and a 30 ms stagger capped at three steps. Main sheets travel ten logical pixels in 224 ms from the panel edge. A detail page moves in from the right over 14 px. The lighthouse sweep lasts 440 ms. The panel settles over four pixels in 224 ms. The Dock enters over eight pixels in 224 ms. Each app keeps a 64-pixel slot. Magnification falls off smoothly over 92 pixels from the pointer. The icon follows in 88 ms and rises up to five pixels. The first preview waits 360 ms. Once open, it switches directly after 92 ms over a different app. The 245 ms grace period lets the pointer cross into the preview.

Applications ease wheel steps over 152 ms. The displayed rows determine the visible range for artwork and launch checks. Small deltas, drags and keyboard navigation take effect directly. The calendar and wallpaper picker accumulate small scroll deltas toward one page turn, resetting on direction reversal.

Wallpaper changes blend over 220 ms. Only the visible sheet needs to move. The outside-click layer stays still. Disabling motion also disables Dock zoom.

The [Serpantinum picker](https://github.com/ilyamiro/serpantinum/blob/master/docs/assets/previews/preview_1.png) inspired the centered image and slanted neighbors. MicaRail masks the edges of thumbnails on a worker and keeps the original image upright. The [Dash to Dock edge logic](https://github.com/ubuntu/dash-to-dock/blob/master/docking.js) and [overlap checks](https://github.com/ubuntu/dash-to-dock/blob/master/intellihide.js) informed the delay and return behavior. When Niri omits window coordinates, the Dock uses conservative timings.

The [Niri event stream](https://docs.rs/niri-ipc/26.4.0/niri_ipc/enum.Event.html) supplies the panel and Dock. The [layer-shell protocol](https://wayland.app/protocols/wlr-layer-shell-unstable-v1) keeps the passive layers from taking keyboard focus. The panel can reserve its edge in live sessions. Other layers then account for the compositor inset when placing pop-ups. Media polling runs only on the open page. The background cache stretches identical rows and columns at scale one. Scaled outputs keep physical-pixel corners. Split surfaces keep the full sidebar and the right edge, stretching the uniform columns between them. Gradients preserve their vertical samples. A new editor tint replaces the previous one in the cache, including on scaled outputs.

### Local measurements

One paired run on Niri used the same 1920 × 1200 output at scale 1, the Vista profile, demo services and motion enabled. Both processes used a locked dev build. The updated build also optimizes the application crate for size. Measurements came from each process's smaps_rollup and user plus system CPU ticks (100 per second).

| Stage | Original RSS / PSS in KiB | Updated RSS / PSS in KiB | Original / updated cumulative CPU ticks |
| --- | ---: | ---: | ---: |
| Panel after one second | 32900 / 26681 | 33004 / 26708 | 5 / 17 |
| Calendar open | 52872 / 37714 | 44192 / 32726 | 28 / 36 |
| Three month changes | 52896 / 37737 | 44212 / 32746 | 87 / 86 |

Panel memory was similar. Startup with motion consumed more CPU time. In a separate idle sample both versions accrued zero ticks over 2.5 seconds, which is below the resolution of this check. A live Fjord run with the Dock enabled measured 44976 KiB RSS after five seconds. The live profile uses different services, so it has no paired baseline. These samples do not establish release performance, frame timing or behavior on other displays.

### Panel settings memory

The comparison used release builds of `d7eac6e` and the updated shell with `--demo --session` on a simulated Wayland output at 1920 × 1200, scale 1. Each process opened settings via SIGUSR1, clicked 23 color swatches and closed the editor. Samples came from `/proc/PID/smaps_rollup` after 550 ms at each step. The table shows medians of three runs per build in KiB. The middle pair ran in reverse order.

| Stage | Original RSS / PSS / Anonymous | Updated RSS / PSS / Anonymous |
| --- | ---: | ---: |
| Panel | 24208 / 18595 / 3528 | 24660 / 18985 / 3532 |
| Settings open | 29788 / 23954 / 5892 | 29896 / 24033 / 4668 |
| After palette changes | 41176 / 35342 / 17028 | 31180 / 25317 / 5760 |
| Settings closed | 39412 / 33578 / 17028 | 29348 / 23485 / 5760 |

Median RSS was 452 KiB higher before opening the editor and 10064 KiB lower after closing it. The largest saving came from releasing old background rasters. The release build also optimizes the application crate for size in a single code generation unit. Its executable shrank from 46.5 to 35.7 MB. These samples exclude live desktop services and compositor memory.

## Masked input

Only use this prompt with a trusted parent and desktop session. The caller creates an unnamed Linux AF_UNIX SOCK_SEQPACKET socket pair, launches a direct child with one end as standard input and passes only `--secure-input`. Close unused ends. Read one packet into a buffer of at least 1024 bytes and wait for successful child exit. Reject EOF, truncation, an empty reply or failure. The packet contains UTF-8 bytes with no line terminator. Keep the receiving endpoint private and erase the receiving buffer promptly.

The prompt checks the peer's UID and parent PID, displays that PID, rejects Wayland tracing and disables process dumps and log output. Click the field and verify focus before typing. Escape, Cancel, a 90-second deadline or loss of focus after typing cancel the prompt. No clipboard or text editing history is provided. The input buffer requires [mlock](https://man7.org/linux/man-pages/man2/mlock.2.html) and erased ranges use [explicit_bzero](https://man7.org/linux/man-pages/man3/explicit_bzero.3.html).

The PID helps identify a caller but cannot establish its trustworthiness. The prompt does not replace PAM, a lock screen, pinentry or a trusted input path. It cannot protect against a hostile compositor or parent. Input events, transient toolkit copies, kernel buffers and the receiver are outside the locked buffer. Use synthetic input when testing.

## Editor palettes

Choose a palette independently of the layout. Dark variants adapt editor palettes to shell controls. Secondary text and status colors are tuned for legibility. Light variants are MicaRail adaptations. Ratios below compare solid sRGB colors with the base surface. Glass overlays, photos and the underlying desktop affect the final contrast.

| Source | Surface | Ink | Secondary | Accent | Mint | Peach | Danger | Ink / secondary / accent |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| [Night Owl](https://github.com/sdras/night-owl-vscode-theme/blob/master/themes/Night%20Owl-color-theme.json) | 011627 | d6deeb | abc1d5 | 82aaff | addb67 | ffcb8b | ff9a96 | 13.54 / 9.88 / 7.98 |
| [Nord](https://www.nordtheme.com/docs/colors-and-palettes/) | 2e3440 | d8dee9 | c3cfdf | 88c0d0 | a3be8c | ebcb8b | ffa4ac | 9.25 / 7.92 / 6.24 |
| [Tokyo Night](https://github.com/folke/tokyonight.nvim/tree/main/lua/tokyonight/colors) | 1a1b26 | c0caf5 | a9b8e3 | 7aa2f7 | 9ece6a | e0af68 | f78ca4 | 10.59 / 8.67 / 6.79 |
| [Rosé Pine](https://github.com/rose-pine/neovim/blob/main/lua/rose-pine/palette.lua) | 191724 | e0def4 | b9b5d2 | c4a7e7 | 9ccfd8 | f6c177 | eb8098 | 13.39 / 8.91 / 8.43 |
| [Tomorrow Night Blue](https://github.com/chriskempson/tomorrow-theme/blob/master/vim/colors/Tomorrow-Night-Blue.vim) | 002451 | ffffff | c0d6ed | bbdaff | d1f1a9 | ffeead | ff9da4 | 15.32 / 10.27 / 10.64 |
| Abyss | 000c18 | b9d1ff | 91afe0 | ddbb88 | 65ce86 | ffeebb | ff93a8 | 12.79 / 8.83 / 10.83 |
| Catppuccin | 1e1e2e | cdd6f4 | bac2de | cba6f7 | a6e3a1 | fab387 | f38ba8 | 11.34 / 9.26 / 8.07 |
| Gruvbox | 282828 | ebdbb2 | d5c4a1 | fabd2f | b8d36a | fead57 | ff9990 | 10.75 / 8.59 / 8.69 |
| Dracula | 282a36 | f8f8f2 | c2c6e4 | bd93f9 | 50fa7b | ffb86c | ff9292 | 13.36 / 8.47 / 5.90 |
| Solarized | 002b36 | eee8d5 | afc5c6 | 6bbcff | b0c454 | f0b858 | ff9890 | 12.25 / 8.31 / 7.34 |
| Everforest | 2d353b | d3c6aa | bcc6ba | a7c080 | a7c080 | e6bd79 | ffa6a1 | 7.38 / 7.08 / 6.23 |

[VS Code Abyss](https://github.com/microsoft/vscode/blob/main/extensions/theme-abyss/themes/abyss-color-theme.json) supplies the base and cursor accent. MicaRail brightens the blue foreground and muted text on that base for small labels. Light modes use ink 18212b, muted 45505e, success 006954, warning a34525 and danger ab233a. The contrast test includes solid accent buttons with their own label colors.

Theme derives raised surfaces from ink at 7%, separators at 14%, glass rims at 20%, pressed fills from accent at 30%, and selected fills at 16% in dark mode or 11% in light mode. Hover uses a neutral overlay. Sheet opacity applies to these fills. Focus uses the palette accent.

## Motion review

| Area | Previous behavior | Current behavior |
| --- | --- | --- |
| Panel, clock, readouts, Dock and workspace strip | Several local timings and a separate Dock curve | Shared feedback and arrival curves. Workspace requests still fire on press. |
| Quick controls and window list | Window rows changed immediately, sheets used different timings | Row backgrounds ease out over 128 ms. Sheets enter in 224 ms and fade back in 152 ms. |
| Settings, style gallery, widget editor and launcher | Several hover states changed abruptly | Background feedback uses 128 ms. The settings selection uses 206 ms. Opening the calendar photo editor uses the shared detail transition and returning reveals the month from the left. Dragging and search stay immediate. |
| Calendar, photo editor and weather | Fixed navigation timings and immediate city highlighting | Shared sheet entrance and row feedback. City labels enter at 30 ms intervals for up to three steps. |
| Notifications and tray | Toast removal left a sudden gap. New tray items needed visual continuity. | Toasts enter from the selected corner over 36 px in 224 ms, with a 30 ms stagger capped at three steps. Dismissal collapses the toast and its gap over 124 ms. History rows collapse over 124 ms. Tray entries share the capped stagger. |
| Wi-Fi, Bluetooth, audio, display, capture and session controls | Buttons and switches used separate timings | Shared button and toggle timings. Sliders follow the pointer. Device deadlines and scan polling remain independent. |
| Wallpaper and recording | Wallpaper had independent blend and cleanup durations | Cleanup follows the 220 ms blend. Recording crop and stop controls respond immediately. |
| Event list and editor | New surfaces | Shared sheet entrance, 128 ms row feedback and a 152 ms all-day switch. |

The motion preference removes transition durations and list delays. Network timeouts, notification lifetime, hover activation and scan cadence remain independent of animation timing.
