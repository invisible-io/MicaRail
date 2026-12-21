# MicaRail design notes

## Direction

A transit line ties the shell together. The Vista and Fjord workspace indicators use numbered stops. The Dock repeats the point and line for running and focused apps. Weather uses a common temperature axis for three days, so neighboring ranges can be compared at a glance. Calendar artwork and album covers occupy one side of the view. Text stays on a predictable surface.

| Reference | Decision for MicaRail |
| --- | --- |
| [Noctalia gallery](https://noctalia.dev/shell), [bar](https://docs.noctalia.dev/noctalia/v5.7.0/bar/) and [Dock](https://docs.noctalia.dev/noctalia/v5.8.0/dock/) | Let people change the silhouette independently of widget order. Keep the existing legacy-v4 attribution separate from these newer visual references. |
| [Serpantinum by ilyamiro](https://github.com/ilyamiro/serpantinum), [preview](https://serpantinum.dev/img/previews/preview_4-1280.webp) and [configuration](https://serpantinum.dev/configure) | Use gaps to group related tools. Reserve expressive artwork for the calendar and clock. |
| [Apple materials](https://developer.apple.com/design/human-interface-guidelines/materials) and [Dock settings](https://support.apple.com/guide/mac-help/desktop-menu-bar-and-dock-mchlws12345m2/mac) | Use a restrained translucent rim on floating surfaces. Enlarge the artwork inside a stable pointer target. Keep a distinct running marker. |
| [GNOME popovers](https://developer.gnome.org/hig/patterns/containers/popovers.html), [Plasma 6](https://kde.org/announcements/megarelease/6/) and [COSMIC](https://system76.com/support/pop-basics) | Place transient controls near the originating group. Give each detail view a clear way back. Keep the panel and application shelf independently configurable. |

The glass treatment uses a tint, vertical lighting and one antialiased edge. It requires no compositor blur, background capture or continuously running animation. Solid treatments give text a consistent backing over patterned wallpapers.

## Color and typography

Each pair lists the surface followed by the accent in sRGB. Accent text must reach 4.5:1 on the opaque surface in both modes. Actual contrast over a wallpaper varies with opacity.

| Preset | Palette | Dark pair | Light pair | Layout |
| --- | --- | --- | --- | --- |
| Fjord | Arctic | `#122432` / `#93D9FF` | `#EAF4FA` / `#15597E` | Compact glass, numbered stops |
| Ink | Obsidian | `#171820` / `#D4C7FF` | `#F2F1F8` / `#57458A` | Opaque bar, workspace names |
| Boreal | Aurora | `#102827` / `#7AE2BB` | `#E8F7F1` / `#096048` | Separate groups, application icons |
| Paper | Swiss | `#242222` / `#FFAA98` | `#FAF9F6` / `#B32C18` | Light bar, filled selection |

[Theme](../ui/theme.slint) defines text, muted, active, danger, border and interaction colors. Selection uses shape as well as color. Body text starts at 14 logical pixels, with smaller secondary labels and semibold headings. Use Adwaita Sans or Inter for dense controls. Try IBM Plex Sans for headings or Noto Sans for multilingual labels. The editor filters a short list of installed families through Fontconfig for Russian coverage and falls back to sans-serif when none match. Additional installed families can be named in TOML. No fonts are bundled.

## Motion and cost

Give input priority. Workspace selection updates on press. Changing selection never waits on the animation. Sliders follow the pointer during a drag. Use 96 ms for short feedback and 116 ms for exits. Sheets normally travel six logical pixels in 184 ms. The panel settles over four pixels in 160 ms. The Dock moves 26 pixels in 184 ms. Wallpaper changes blend over 220 ms. Only the visible sheet needs to move. The outside-click layer stays still. Disabling motion also disables Dock zoom.

The [Serpantinum picker](https://github.com/ilyamiro/serpantinum/blob/master/docs/assets/previews/preview_1.png) inspired the centered image and slanted neighbors. MicaRail masks the edges of thumbnails on a worker and keeps the original image upright. The [Dash to Dock edge logic](https://github.com/ubuntu/dash-to-dock/blob/master/docking.js) and [overlap checks](https://github.com/ubuntu/dash-to-dock/blob/master/intellihide.js) informed the delay and return behavior. When Niri omits window coordinates, the Dock uses conservative timings.

The [Niri event stream](https://docs.rs/niri-ipc/26.4.0/niri_ipc/enum.Event.html) supplies the panel and Dock. The [layer-shell protocol](https://wayland.app/protocols/wlr-layer-shell-unstable-v1) lets the passive layers leave keyboard focus and the work area alone. Media polling runs only on the open page. The background cache stretches identical rows and columns at scale one. Scaled outputs keep physical-pixel corners. Split surfaces preserve the horizontal division and gradients preserve their vertical samples.

### Local measurements

One paired run on Niri used the same 1920 × 1200 output at scale 1, the Vista profile, demo services and motion enabled. Both processes used a locked dev build. The updated build also optimizes the application crate for size. Measurements came from each process's smaps_rollup and user plus system CPU ticks (100 per second).

| Stage | Original RSS / PSS in KiB | Updated RSS / PSS in KiB | Original / updated cumulative CPU ticks |
| --- | ---: | ---: | ---: |
| Panel after one second | 32900 / 26681 | 33004 / 26708 | 5 / 17 |
| Calendar open | 52872 / 37714 | 44192 / 32726 | 28 / 36 |
| Three month changes | 52896 / 37737 | 44212 / 32746 | 87 / 86 |

Panel memory was similar. Startup with motion consumed more CPU time. In a separate idle sample both versions accrued zero ticks over 2.5 seconds, which is below the resolution of this check. A live Fjord run with the Dock enabled measured 44976 KiB RSS after five seconds. The live profile uses different services, so it has no paired baseline. These samples do not establish release performance, frame timing or behavior on other displays.

## Masked input

Only use this prompt with a trusted parent and desktop session. The caller creates an unnamed Linux AF_UNIX SOCK_SEQPACKET socket pair, launches a direct child with one end as standard input and passes only `--secure-input`. Close unused ends. Read one packet into a buffer of at least 1024 bytes and wait for successful child exit. Reject EOF, truncation, an empty reply or failure. The packet contains UTF-8 bytes with no line terminator. Keep the receiving endpoint private and erase the receiving buffer promptly.

The prompt checks the peer's UID and parent PID, displays that PID, rejects Wayland tracing and disables process dumps and log output. Click the field and verify focus before typing. Escape, Cancel, a 90-second deadline or loss of focus after typing cancel the prompt. No clipboard or text editing history is provided. The input buffer requires [mlock](https://man7.org/linux/man-pages/man2/mlock.2.html) and erased ranges use [explicit_bzero](https://man7.org/linux/man-pages/man3/explicit_bzero.3.html).

The PID helps identify a caller but cannot establish its trustworthiness. The prompt does not replace PAM, a lock screen, pinentry or a trusted input path. It cannot protect against a hostile compositor or parent. Input events, transient toolkit copies, kernel buffers and the receiver are outside the locked buffer. Use synthetic input when testing.
