# MicaRail user guide

MicaRail is a Rust + Slint shell for Niri. It uses Wayland layer-shell and leaves the work area unchanged by default. The panel can reserve space on its output. The floating panel and pointer-operated Dock leave keyboard focus with the active application. F6 in quick controls requests on-demand keyboard navigation in the Dock. Settings, quick controls, calendar and application menus use `OnDemand` keyboard input. Once a menu has focus, Escape backs out one level. In settings it cancels changes. The calendar and application menus have a transparent overlay that covers the usable area of the selected output and consumes the first outside click. No session files or startup entries are installed.

## Run

Build inside a Linux environment with a Rust toolchain compatible with the lockfile, a linker, pkg-config, Wayland client, xkbcommon, fontconfig and PAM development libraries. The optional sound widget needs `pactl` with a PulseAudio or pipewire-pulse server.

### Live Niri session

```sh
cargo build --locked -j 1
./target/debug/micarail --controls
```

This uses real compositor events and actions. The default Vista design places applications and workspaces on the left, the clock in the center and system controls on the right. Each group has its own surface. The active workspace appears as a numbered stop on a line. Click the time for the calendar or the sliders for quick controls.

Select **Styles → Beacon** for compact islands, a gold clock on the Abyss palette and a lighthouse in quick controls. **Styles → Vista** spreads the islands across the output. Both keep your widget order. **Widgets → Default layout** also restores the three default groups. Choose **Styles → Drift** for a continuous bar with expanding workspace names. Cancel restores your previous preferences.

### Niri startup and window placement

To start MicaRail at login, merge **one** [startup command](niri.kdl) into your Niri configuration. Use the first form if `micarail` is on the session's PATH. For a local build, use the commented form with absolute paths to the binary and the desired TOML profile. Omit `--controls` and `--settings` to start with menus closed. Check for an existing shell launcher before enabling another one. Validate the merged configuration with `niri validate`. [Niri runs this command at session startup](https://github.com/niri-wm/niri/wiki/Configuration:-Miscellaneous#spawn-at-startup).

For a single-file switch from Noctalia, copy [micarail.kdl](micarail.kdl) alongside your Niri configuration. Back up the current configuration first. Remove the old shell startup command, its theme include and any bindings that call the old shell. Add `include "micarail.kdl"` at the top level, using only one MicaRail startup command across all files. The example uses Mod+D for applications, Mod+Comma for settings and optional media keys for WirePlumber and brightnessctl. Its Arctic window colors are static. Validate with `niri validate` and start a new session. To switch back, restore the backup and start another session.

Choose **Layout → Reserve space for the panel** or put `reserve_space = true` above the first table in the MicaRail TOML file. The panel asks Niri to keep its height and outer margin free along the selected edge, including for a compact panel. The default is `false`. Demo mode never reserves space. Leave the corresponding [Niri strut](https://github.com/niri-wm/niri/wiki/Configuration:-Layout#struts) at zero to avoid a second inset.

With reservation enabled, **Window gap** (`window_gap`) adjusts the space between the panel and tiled windows by −8 to +64 logical pixels. The default of 0 keeps Niri’s own gap. For example, with `gaps 8` in Niri, set `window_gap = -8` to bring windows flush with the panel or `window_gap = 4` for 12 pixels of space.

Use [Niri's maximize actions](https://github.com/niri-wm/niri/wiki/Fullscreen-and-Maximize) to fill the work area while keeping the panel accessible. A true fullscreen window, such as a browser in F11 mode, can cover the panel. This setting does not draw a frame around the desktop.

### Simulation

```sh
./target/debug/micarail --demo --session --controls
```

Demo simulates workspaces, sound, keyboard, overview, system readings and weather. It always shows the same sample forecast for a nonempty city. It still needs layer-shell and displays installed applications. Launch and power actions are disabled. `--session` keeps edits in memory. Omitting it allows writes even in demo mode.

### Customize Vista

| Setting | Editor | Effect |
| --- | --- | --- |
| `treatment = "islands"` | Colors → Widget style | Draw a surface behind each populated group. Padding applies to each group. |
| `labels = "track"` | Behavior → Workspace labels | Show numbers on focus or hover. Occupied stops are solid, empty stops hollow and urgent stops square. |
| `scenic = true` | Colors → Landscape | Show a large digital clock above a coastal scene. Hover over the time to move the lighthouse beam. |
| `gauges = true` | Controls → Show gauges with system readings | Pair readings with gauges in five percentage point increments. |
| `calendar_landscape = true` | Behavior → Calendar | Keep today's date beside the month grid. Below 588 logical pixels plus side margins the grid appears alone. |
| `week_start = "sunday"` | Behavior → Week starts on | Start each row on Sunday. The default is `"monday"`. The footer always shows today's ISO week. |
| `motion = false` | Behavior → Animate state changes | Disable transitions, including sheet entrances and the workspace line. |

These settings are independent. Older profiles without the new fields keep the compact calendar, analog dial, numeric readings and Monday start. The landscape follows the selected palette in both light and dark modes.

The gaps between islands are transparent parts of one Wayland layer and still receive pointer input. Choose **Layout → Panel width → Compact** to limit the layer to the grouped content.

## Profiles and Cove

Start with `cargo run --locked -j 1 -- --settings`. The first run creates `$XDG_CONFIG_HOME/micarail/config.toml`, falling back to `~/.config/micarail/config.toml` when the variable is missing or relative. The file starts with the [Vista settings](../niri.toml). Subsequent starts reuse it. Save changes in the editor to keep them across restarts. Favorites and city changes save immediately, including in demo mode.

Choose **Styles → Cove** for a centered rail with application icons, a two-pane library and a calendar with a tick for each day of the current month. The longer peach tick marks today. The library sidebar groups installed applications by their desktop categories. Select a group to narrow your search. The Glass style uses translucent gradients, so it needs no compositor blur. The sun over the ridgeline tracks the current day. Use **Colors → Shell opacity** to raise background contrast over busy wallpapers. The design keeps the current widgets and application layout. To try it without saving changes, run the following command and choose **Styles → Cove**.

```sh
./target/debug/micarail --session --settings
```

`--config FILE` uses that file directly and bypasses the default profile. Keep using that option on subsequent starts for the same file. Close with Ctrl+C or send SIGTERM to the printed PID. Check `micarail-preview`, `micarail-controls`, `micarail-calendar`, `micarail-launcher`, `micarail-dismiss` and `micarail-settings` with `niri msg layers`.

- Run `./target/debug/micarail --config mist.toml` for [Mist](../mist.toml), a 30-pixel panel with translucent groups, a long date and the current application. Select **Colors → Widget style → Capsules** for the same surface treatment on an existing layout.
- Try `./target/debug/micarail --config twilight.toml` for the [Twilight profile](../twilight.toml) and select **Behavior → Workspace labels → Focus** and **Behavior → Clock layout → Stacked** to try an expanding workspace label and a two-line clock. Copy the file before saving edits.
- Use `--session` for the embedded Vista profile without creating or writing a configuration file. Apply keeps changes for this session. No Noctalia settings are imported.
- Use `--config config.toml` for the [minimal preset](../config.toml) with only workspaces and the clock. Copy it before saving personal changes.

## Check for updates

In **Panel settings → About**, choose **Check now**. MicaRail uses `curl`
to read the public GitHub release list on demand. The check compares the
running version with the highest published Linux x86-64 version that
includes both the binary and its checksum. Beta releases count. No profile
or hardware details are sent. The demo disables checks and installation.

If MicaRail is running from its regular per-user installation
(`~/.local/bin/micarail`, or the same `MICARAIL_BIN_DIR` used by the
installer), choose **Install update** for the reported newer version. This
requests the exact release from the official repository over HTTPS,
downloads the executable and its SHA-256 checksum, and verifies the
checksum, architecture and embedded release version before replacing the
installed executable. It does not download or execute a shell script. The
checksum verifies integrity against the published asset; it is not a
separate cryptographic signature. No elevated permissions are needed.

Progress and errors are shown in About. The previous executable is retained
as `micarail.previous` and MicaRail asks you to restart after installation;
it does not restart your session. If recovery cannot finish, the temporary
`.micarail-update-*` directory beside the executable is retained. Avoid
running `install.sh` concurrently with an in-app update. A source checkout
or unsupported installation offers **View releases** instead, opening
[GitHub Releases](https://github.com/invisible-io/MicaRail/releases).

The About version belongs to the running process and can differ from the
installed file until restart. `micarail --version` reports the binary
version without starting Wayland.

## Keyboard shortcuts

The optional [Niri bindings](niri.kdl) use **Mod+Space** to toggle Applications and **Mod+Comma** to open Panel settings. They require a single running instance and a version of procps `pkill` with `--require-handler`. Choose unused keys in your own configuration. MicaRail installs no global shortcuts.

| Where | Keys | Action |
| --- | --- | --- |
| Quick controls, home page | Ctrl+Space, Ctrl+Shift+Space, Ctrl+Comma | Open applications, favorites or settings |
| Panel settings | F6, then ↑ / ↓ or Home / End | Focus the sidebar and switch sections |
| Panel settings | Ctrl+Tab, Ctrl+Shift+Tab | Next or previous section |
| Panel settings | Tab, Shift+Tab, Page Up, Page Down | Move between controls or scroll the page |
| Styles | Arrows, Home, End, then Enter or Space | Move the cursor, then apply a preset to the draft |
| Colors | Arrows on the palette | Change the draft color |
| Size sliders | ← / →, Shift+← / →, Home / End | Adjust by one, by five or to either limit |
| Panel settings | Ctrl+S or Ctrl+Enter, Escape | Save or apply, or cancel. Finish an open proxy form before saving. |
| Applications | Ctrl+L | Select the search text or return from favorites to search |
| Applications | Ctrl+1 through Ctrl+9 | Launch a numbered result. Hold Ctrl to see numbers on fully visible rows. |
| Applications | Ctrl+Home / End, Alt+← / → | Jump to the first or last result, or move sideways in a filtered grid |
| Applications | Ctrl+Tab, Ctrl+Shift+Tab | Next or previous category |

## Applications and favorites

Click the launcher icon (a grid or the Cove monogram) to search installed applications. The pin beside the grid opens favorites directly. Both buttons also appear at the top of the control center, including with older profiles. To add either to an existing panel, select it under **Widgets → Hidden** and choose a column.

- Type to search, then press Enter or click a result to launch it. Switch between list and grid with the two view buttons. Choose **Layout → Applications** to set the starting view or set `launcher_grid = true` for the grid. Scroll with the wheel, drag the results or drag the scrollbar. Ctrl+Tab cycles categories, including on narrow displays without a sidebar. Use arrow keys to select a result and Page Up or Page Down to move a screen at a time.
- Click a pin or use Ctrl+D to pin or unpin a result. Right-click or press Shift+F10 for Dock pins, favorite ordering and one-time proxy choices. Tab switches between the list and the favorites grid. Escape or an outside click closes the menu.
- Send `kill -USR2 PID` to the running preview to toggle search. This also works without either widget on the panel.

Favorites follow pin order. In `--session` mode they last for this session. With a profile you can also edit the top-level list of unique desktop entry IDs and reload. Missing entries stay visible in the grid so you can unpin them.

```toml
pinned_apps = ["firefox.desktop", "org.gnome.Nautilus.desktop"]
```

### Application proxies

In **Settings → Proxies**, choose **Add profile**. For one address, choose the server type, enter a host and port, then **Test proxy** and **Use profile**. The name defaults to the host and port. Test runs curl against `example.com` (HTTP for a separate HTTP slot, HTTPS otherwise) with a four-second connect timeout and an eight-second transfer limit per endpoint. Use **Separate addresses** for any subset of HTTP, HTTPS and SOCKS5. Enter full URLs without credentials. A web destination can use an HTTP or HTTPS proxy. SOCKS5 supplies the ALL_PROXY fallback. Clients decide which variables they support. Omitted web slots can use that fallback.

In **Groups**, enter a group name and pick its profile. Select an existing group to change its profile. In **Applications**, choose a group or set an individual rule. Choosing a group replaces the previous membership and clears the individual rule. **Inherit** removes the individual rule. **Leave group** clears both. **Save changes** commits staged edits. Exclusions accept hosts, wildcards such as `*.local` and CIDR networks.

The [commented TOML example](proxies.toml) uses the existing `[proxies]` table. The `[proxy]` alias is also accepted. Existing `kind`, `host`, `port` and `bypass` settings remain valid. The name `direct` is reserved. Legacy host-and-port profiles with this name are renamed in memory, keeping their assignments. One-time choices take precedence over individual rules, then group, default and direct. Explicit direct clears proxy variables in both cases. Without any configuration, launches retain the desktop environment. Dock and Applications use the same resolver. Focusing an existing window leaves its environment untouched. A malformed configuration blocks launches at startup. Fix the file and reload with SIGHUP. Failed reloads keep the last valid configuration.

- This is best effort. MicaRail sets [proxy variables](https://everything.curl.dev/usingcurl/proxies/env.html) on the child process, using `socks5h` for remote DNS where supported. Apps and their subprocesses can read credentials in that environment. Only assign trusted apps. Exclusions and CIDR support vary.
- Recognized Chromium, Chrome, Brave, Electron and Code executables also receive [Chromium flags](https://chromium.googlesource.com/chromium/src/+/main/net/docs/proxy.md) without credentials. A browser may prompt separately. Chromium does not support SOCKS5 authentication. [Firefox](https://support.mozilla.org/en-US/kb/connection-settings-firefox), sandboxed apps, wrappers and single-instance launchers may ignore the selection. MicaRail leaves their own preferences intact. [Proxychains](https://github.com/rofl0r/proxychains-ng) detection is informational.
- Profile data uses `[proxies]`, `[[proxies.profiles]]` and `[proxies.apps]` with desktop IDs as keys. Enter passwords in the editor. Only a reference goes into TOML. Persistent saves try [secret-tool](https://manpages.debian.org/testing/libsecret-tools/secret-tool.1.en.html) through `timeout`. If storage fails, a private **unencrypted** 0600 file beside the profile holds the credential. The editor warns about file storage. Keep that file private. Session-only credentials stay in memory.

## Dock and Fjord

**Settings → Dock** keeps the two favorites lists synchronized by default. Turn off sync to initialize independent Dock pins from Applications. The separate list survives later sync changes. TOML keys are `sync_dock`, `dock_favorites` and `pinned_apps`.

With `dock_previews = true`, hover an icon to list its windows by title and icon. Use `preview_single = true` to include single windows. Click a title to focus or the close button to request closure. Scroll to move the selection. In keyboard mode use Up and Down, Enter to focus, Delete to close or Escape to dismiss. Without Niri IPC the Dock hides previews and keeps pinned launchers available. The list uses [Niri IPC actions](https://docs.rs/niri-ipc/26.4.0/niri_ipc/enum.Action.html). It requires no screenshots or clipboard access.

The [Fjord profile](../tests/fixtures/fjord.toml) combines a compact Arctic panel with a floating Dock and grid launcher. Try a temporary copy so edits stay separate from the example.

```sh
mkdir -p .cache
trial=$(mktemp -d "$PWD/.cache/fjord.XXXXXX")
cp tests/fixtures/fjord.toml "$trial/config.toml"
./target/debug/micarail --config "$trial/config.toml" --settings
```

On an existing profile choose **Styles → Fjord** and turn on **Dock** separately. Styles preserve favorite apps, widgets, fonts and motion preferences. See the [design notes](design.md) for palettes, references and motion timings.

- Set `dock = true` to enable the Dock. Move to the center of the chosen screen edge to reveal it. Pause on the four-pixel strip for a moment. Move onto the icons to keep the Dock open. If the pointer rests at the screen edge, the Dock retracts after 1.1–1.5 seconds and waits for you to leave the edge before it can reopen. A short grace period lets you return after leaving the icons. It closes sooner near overlapping windows. It uses the top layer and suppresses the edge trigger when Niri reports a window covering the display. Turn off **Auto-hide Dock** or set `dock_auto_hide = false` for a permanent shelf. By default it sits opposite the panel. Set `dock_edge = "top"` or `"bottom"` to choose a fixed edge. Set `dock_zoom = false` to disable magnification independently of other transitions.
- Click the MicaRail monogram for Applications. Click an app to focus a window or launch the app. Clicking the active app asks Niri to focus the previous window. This does not minimize the window. Middle-click opens another instance if the app supports it. Right-click to change Dock or Applications favorites. Drag pinned apps to change their order. Scroll horizontally or use the wheel when space runs out. From the main quick controls page, press **F6** to enter an enabled Dock. Use Left and Right, Enter or Space to activate, P to toggle a pin, Shift with Left or Right to reorder pins, and Escape to leave.
- A dot indicates an open window. A wider mark identifies the active app. A short red mark signals an urgent window. Matches use desktop IDs and startup classes. Unknown windows can be focused even when no launch entry is available.

## Control center

Run `./target/debug/micarail --session --controls` to try the controls without saving changes. Choose either `--controls` or `--settings` at startup.

Click the sliders icon or a system reading to toggle the control center. When the main page is taller than the available space, scroll or press Page Up and Page Down to reach the other controls. Click the time to open the calendar. Press Escape, click outside the calendar or use its close button to dismiss it. The control center shares the existing Niri stream, workspace model, clock and audio service with the panel.

Use **Controls** in the editor or set the following top-level TOML array to change the order of the cards. Omit a card to hide it. Each card can appear once.

```toml
cards = ["workspaces", "shortcuts", "audio", "system", "colors"]
```

- **Shortcuts** mirrors enabled overview and keyboard buttons.
- **Workspaces** shows the active application on each visible workspace. Press a workspace to highlight it immediately on both the panel and the card. If the strip overflows, release to select or drag to scroll without switching. The marker returns to Niri's last confirmed workspace if the request is not confirmed promptly. Scroll over a workspace to cycle workspaces. Click the active workspace again or click the application widget to cycle its windows. With multiple windows, choose one directly in the row below the control center strip. Drag the row to reach more windows. Numbers distinguish windows of the same application. Window selection uses [Niri window IDs](https://docs.rs/niri-ipc/26.4.0/niri_ipc/enum.Action.html#variant.FocusWindow) and follows the compositor's active window events.
- **Audio** uses the volume widget. Click the speaker to mute or set the default output level by releasing the slider. Use Left and Right on the focused slider to adjust the level by five percentage points. Zero and mute are independent.
- **System** shows the enabled CPU, memory and battery readings, including their percentages when the panel uses icons only. A dash means no reading is available.
- **Colors** changes the panel palette and day mode for the session. Open Panel settings and save to keep these choices. Cancel in the editor returns to the theme active when the editor opened.

### Music, display and screenshots

Open **Music and display** for the active [MPRIS player](https://specifications.freedesktop.org/mpris/latest/Player_Interface.html). MicaRail reads metadata, position and local PNG or JPEG artwork while the page is open. It skips remote images. A YouTube tab can appear here when the browser publishes a media session. Playing sessions take priority over paused ones. The Play button starts or resumes playback; the Pause button pauses the displayed player. The icon follows the actual MPRIS playback status. Previous and Next depend on player support. When the player reports a seekable, identifiable track with a known duration, click or drag the timeline to seek. Focus the timeline and use Left and Right for five-second steps from a known current position, or Home and End for the beginning and end. The preview shows the requested position while seeking; the confirmed position follows the player. If a browser temporarily omits timing properties, the timeline keeps its place: recent confirmed same-track readings appear with an approximate marker, or a dash indicates unavailable data. Seeking requires fresh capability and track information; a recently confirmed duration may be reused for up to eight seconds when that exact track temporarily omits it. Live media and tracks without a known duration cannot be scrubbed, and unseekable tracks retain a read-only progress bar. Volume controls the default system output and affects other apps using it. The page shows available outputs and microphones. Use the arrows to change the default device when alternatives exist. The speaker and microphone buttons toggle mute. Applications pinned to a specific device may keep using it. The Volume widget also enables the quick volume card. Audio commands run off the UI thread with a timeout; closing or replacing a panel cancels its audio requests.

Display brightness uses Linux backlight readings and a logind request on slider release. The displayed value comes from the device. Missing backlight support disables the control. Permission failures leave the measured level visible. Keyboard backlight appears when Linux reports a usable `kbd_backlight` LED. Drag, scroll or use Left and Right to select a hardware step, including zero. If logind accepts a change but the LED still reports its old level, the slider keeps the requested step and marks it as unconfirmed. A changed reading takes precedence. External monitor DDC controls are outside this integration. Rapid absolute level changes replace superseded pending values without jumping past device switches or media commands. If the command queue is full, the page reports that the request was not accepted; retry after the pending commands finish. Closing the page cancels queued device commands that have not started.

Choose **Screenshot**, enter an existing absolute destination folder, then select **Full screen** for the panel's output or **Select area** for an interactive selection. MicaRail hides controls, runs `grim` (plus `slurp` for area selection), creates a new PNG and reports the result. The initial folder is `$HOME/Pictures` when available, otherwise `$HOME`. Demo mode disables capture and device changes.

### Capture video

Open **Capture video**, choose **Screen**, **Window** or **Area** and specify an existing folder. The initial destination is shared with screenshots. Select a source in the desktop dialog. Review the first frame and drag the crop for **Area** before starting. Cancel or press Escape in the preview to discard the stream. Move to the top center of the panel display and click **Stop recording** to finish the private H.264 MKV file. The indicator can appear in a screen recording. Stop before reloading or quitting.

Recording requires the [ScreenCast portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html), PipeWire, GStreamer (`gst-inspect-1.0`, `gst-launch-1.0`, `pipewiresrc`, `videoconvert`, `y4menc`, `fdsink`) and FFmpeg with libx264. Source and cursor choices depend on portal support. Screen and area recordings can exclude the MicaRail panel with its widgets and the Dock independently. To isolate one application window, choose **Window**. Capture records video only.

### Wi-Fi and Bluetooth

Open **Wi-Fi** or **Bluetooth** in quick controls to read the current adapter state. Select a row for details and actions. The open list refreshes every 12 seconds, with at most one background refresh outstanding. A slow read does not invalidate itself on the next timer tick or replace the status of a newer action. **Scan** requests fresh results. Escape closes a confirmation or editor first, then the selected item, then the radio page. Demo mode disables live radio access.

- Wi-Fi uses [NetworkManager](https://networkmanager.dev/docs/api/latest/nmcli.html), `nmcli` and the coreutils `timeout` utility. It prefers a connected Wi-Fi adapter and sorts visible access points by signal. For personal networks, supply a password or leave the field blank to reuse a saved connection. MicaRail sends password input through a pipe. NetworkManager manages the saved profile. Enterprise enrollment and hidden networks require a separate network editor.
- Open the connected network to disconnect, forget its profile, or change IPv4 DNS, addressing and MAC privacy. Profile changes take effect on the next connection. If manual DNS or IPv4 input is rejected, the editor retains the draft and reports the error so it can be corrected. The optional `iw` tool can identify the Wi-Fi generation from the negotiated transmit rate. The access point's advertised maximum rate is not a measurement of current throughput.
- Bluetooth uses [BlueZ](https://bluez.readthedocs.io/en/latest/device-api/) on the system bus. The first powered adapter is preferred. Enabling checks the matching [rfkill](https://docs.kernel.org/driver-api/rfkill.html) entry and tries to release a software block before confirming power with BlueZ. A hardware block requires the physical switch. Discovery runs for six seconds. Pairing prompts use the desktop's default BlueZ agent. Battery charge appears when the device exposes Battery1. Removing a paired device requires confirmation.

### Wallpapers

Choose **Wallpapers → Choose folder** in quick controls. The desktop file chooser supplies your own local PNG and JPEG files. Browse in a loop with the arrow keys, the wheel or a side preview. The gallery prepares the selected image in the background. Once its preview is ready, press **Enter** or click **Apply** to set it on the panel output. The profile stores the absolute folder and applied image paths as `wallpaper_folder` and `wallpaper_file`. At startup MicaRail restores the image, falling back to the first readable file in the folder if needed. **Restore** removes the background and clears the saved file while retaining the folder. Thumbnails stay in memory. Use `--session` for temporary choices. To rescan changed files, choose the folder again. Demo mode allows browsing only.

### Notifications

Open **Notifications** in quick controls. The history and toast backgrounds use at least 96% opacity to protect text contrast over wallpaper. The badge counts unread messages until the center opens. History groups the latest 100 messages by application in memory. Select the application heading to collapse a group. Expand a long message to read its full text. Transient messages skip history. Use the close button on a row or **Clear all** to remove messages. **Do not disturb** suppresses toasts while keeping local history for this session.

Live sessions request the [notification bus name](https://specifications.freedesktop.org/notification/latest/protocol.html) without replacing the current daemon. Check delivery status in the center or under **Settings → Notifications**. Local reminders work independently of bus ownership. Use `--notifications` to require ownership at startup.

**Settings → Notifications** lets you move pop-ups from the upper right to the upper left (`notifications_left = true`), hide their message bodies (`notification_body = false`) and change the default duration for normal messages (`notification_seconds = 6`, range 2–30). Application timeouts take precedence. Hiding the body keeps the application, title and actions visible. The history still shows saved text.

Pop-ups slide in from the selected corner. When a message closes, the remaining messages move up to fill the gap. Turning off motion makes both changes immediate. A named icon from the installed theme takes precedence over the built-in symbol. Pop-ups do not load file paths sent by applications.

Up to four toasts appear at once. Further messages wait for space. Hover pauses the timeout. The body invokes the default action when present. The first additional action appears as a button. Actions expire with the toast. Critical messages with the server default timeout remain until closed or displaced at the history limit.

### System tray

Quick controls host [StatusNotifierItem](https://specifications.freedesktop.org/status-notifier-item/latest/) applications on the session bus. Use the tray icon beside Favorites in the header to show or hide it, or change **Settings → Controls** (`show_tray`). Hover or focus an icon to read its name below the strip. Click to activate it or open its menu with right-click or Shift+F10. Open a submenu with a click, Enter or Right Arrow. Escape returns one level at a time. If an application supplies no pixels, MicaRail looks for a named PNG or SVG in its icon directory and then in installed themes. An initial identifies missing artwork. Select **+N** to see additional applications. MicaRail uses the existing watcher when available. Passive items stay hidden. The tray reports a missing session bus or unavailable host. Simulation leaves the tray offline.

### Calendar events

Click a date, then **Add event**. Enter a title, local date, start and end times or select **All day**. Description and reminder minutes are optional. Zero minutes schedules a reminder at the start. All-day events start at midnight and occupy the entire date. Times must fall on the same day. Adjacent events are allowed. Select an existing event to edit it or confirm deletion. The month grid shows up to three dots and a count for additional events.

Events are stored in a private JSON file next to the profile, for example `config.toml.events.json`. A sibling lock serializes saves between MicaRail instances. If the file changed since the last read, the edit is not saved against the old event index; reopen the event from the refreshed list. Avoid editing the file externally while a save is in progress. A malformed file is preserved under a timestamped backup name before an empty calendar is opened. Files over 4 MiB cannot be loaded or saved. In `--session` mode events last only for that session. Reminders use the internal notification center while the shell is running. No external calendar or background scheduler is used.

Press Tab to focus the date grid, use Left and Right for adjacent dates and Up and Down for a week, and press Enter or Space to open the focused day. Page Up and Page Down change months; Home returns to today. Tab reaches existing events and the weather card.

### Calendar photos

Click the photo icon below the month and enter an absolute PNG or JPEG path. A wide calendar shows one centered crop per profile. Inputs are limited to 24 MiB, 20 megapixels and 8192 pixels per side. The private 416 × 632 RGBA copy lives beside the profile as `PROFILE.micarail-photo`. It contains no source path or EXIF metadata. **Replace photo** saves a new copy only after decoding and preparing it successfully. **Remove calendar copy** deletes the managed copy, including a damaged one. MicaRail leaves the original alone. With `--session` the crop lives in memory. Photo changes take effect immediately.

### Masked input for a local parent

`--secure-input` runs a separate, single-use prompt for an explicitly integrated parent process. It cannot answer arbitrary system dialogs. See the [caller contract and trust boundaries](design.md#masked-input) before integrating it.

## Weather and power

Open the calendar and select the cloud or the weather tile. Enter a city or postal code and press Enter or **Find**. Choose a result by country, region and coordinates. Use Up and Down to move through candidates and Enter to accept the highlighted place. After selecting a second location, use the **Saved cities** list icon beside the city field to switch back without another search. **Remove city** removes the active location and leaves the other saved choices available. Add **Weather** from **Widgets → Hidden** to see the temperature on the panel. You can also set `weather_city = "Berlin"` in the profile. **Remove city** clears the setting and stops future requests.

Choose **°C** or **°F** in the forecast header to save the unit immediately, or use **Panel settings → Behavior → Temperature** to preview it before saving. The top-level `temperature_unit` setting accepts `"celsius"` (default) or `"fahrenheit"`. The panel, calendar, forecast and CPU temperature share this choice. Changing units converts cached readings locally, including offline forecasts.

Weather is optional and needs `curl`. No location request runs until you submit a search or configure a city. [Open-Meteo geocoding](https://open-meteo.com/en/docs/geocoding-api) returns up to five candidates. The chosen `weather_place` table stores coordinates, region, time zone and country code alongside `weather_city`. Restarts fetch the [forecast](https://open-meteo.com/en/docs) directly by coordinates. Older city-only profiles use the first match until you choose a place. A manual change to the city name ignores mismatched saved coordinates. The city goes to the geocoding service and the resulting coordinates go to the forecast service. MicaRail refreshes at startup, on reload, on city save and every 30 minutes. If a forecast request fails, MicaRail retries after 3, 10, 30, 60 and 120 seconds, then every 5 minutes until it succeeds. This also covers a network that connects after login. Manual city searches are never repeated automatically. Forecasts use the city's local day. The panel clock and month grid use system time. An offline update keeps the last forecast in memory with a warning in the weather view and a tilde before the temperature on the panel and calendar. The timestamp is the observation time in the forecast time zone. Weather data by [Open-Meteo](https://open-meteo.com/) under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

Open **Power** in quick controls. Choose Suspend (1), Restart (2), Shut down (3), Lock (4), Log out (5) or Restart to UEFI (6). Each action requires separate confirmation. Escape goes back. Save your work before ending the session. Use `--demo --session` to explore without issuing commands.

Lock asks `loginctl` to lock the current session and checks its locked hint. A compatible screen locker must be running. Log out ends the current Niri session through IPC. The remaining actions use `systemctl --no-ask-password` with current permissions. Restart to UEFI requires firmware support. MicaRail never retries a refused firmware request as an ordinary reboot.

## Edit the panel

Choose Panel settings in the control center, right-click the settings icon, right-click an empty area of the panel or run `kill -USR1 PID` with the printed process ID. Changes appear immediately on the panel. Use Ctrl+Tab or Ctrl+Shift+Tab to switch sections and Page Up or Page Down to scroll. Save and Cancel stay in view.

- **Styles** shows the palette, width, silhouette and selection marker of each preset. Click or press Enter or Space to apply Vista, Fjord, Ink, Boreal, Paper, Cove, Drift, Pearl, Ember, Moonrise, Glacier, Candy, Linen, Terminal and Beacon. Each look preserves widget placement.
- **Colors** adjusts the palette, light or dark mode, widget surfaces, active marker, opacity and border.
- **Layout** controls screen edge, width, reserved space, application view, height, radius, margins, padding and widget gap.
- **Typography** sets the body and heading fonts and panel text size. Use **Restore default fonts** to reset both.
- **Dock** controls visibility, screen edge and icon magnification.
- **Widgets** shows the Left, Center and Right columns in panel order. Select a widget and use the arrows to reorder it, choose a column to move it or choose Hide. Scroll a column to see more than six widgets. Keep at least one widget enabled. **Default layout** and **Minimal** replace only the three widget lists.
- **Controls** reorders, hides or restores cards. Cards that depend on disabled widgets keep their position until those widgets return.
- **Icons** adjusts the size, weight and tint of panel symbols, the volume label and system percentages.
- **Behavior** selects the language, motion, workspace labels, empty workspace visibility, clock layout, time format, date and calendar options.
- **Notifications** shows who receives desktop messages and sets the corner, default duration and body visibility of pop-ups.
- **Proxies** manages [per-application routing](proxies.toml).
- **About MicaRail** shows the [MicaRail logo](../assets/micarail.svg) and version from Cargo and reads system information when opened. It lists the operating system, kernel, architecture, Niri version, logical output size, computer model, motherboard, processor, physical cores, available threads, total and available RAM and swap. Each graphics card has a separate entry with its model, PCI ID, driver and video memory where available. Model lookup uses the device product name or a locally installed pci.ids database. Missing values are omitted or marked unavailable.

Cancel restores the previous panel settings. Save writes to the selected regular TOML file through a temporary file in the same directory. It checks for external edits before replacing the file. Close the editor before using `kill -HUP PID` to reload disk changes. An invalid reload keeps the last working panel. Reload in `--session` mode resets session edits to the embedded profile.

## Widgets

| Key | Behavior |
| --- | --- |
| `launcher` | Opens application search and the installed application list. |
| `favorites` | Opens the grid of pinned applications. |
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
| `weather` | Opens the forecast and city editor. Shows the current temperature when available. |
| `clock` | Shows local time and schedules the next update at the next minute or second boundary. With settings closed, click the clock to toggle the month calendar. Outside the focused date grid use Left and Right, the arrow buttons or the wheel to change months. On the grid use arrow keys to move by day or week and Page Up or Page Down to change months. Home or Today returns to today. The first day of the week is configurable. |

Hover over a system reading for details. CPU shows the mean reported frequency across CPU frequency policies and the hottest available CPU package temperature. Memory shows used and available RAM in decimal GB. Battery shows current charge, battery health, power in watts and the estimated time until full or empty while charging or discharging. Health compares the last full capacity to the design capacity, using matching energy or charge units. The driver estimate takes priority over an estimate based on remaining energy or charge at the current rate. A dash means the reading is unavailable. Clicking still opens quick controls.

The system widgets share one background worker. Enabled CPU and memory widgets read Linux `/proc/stat` and `/proc/meminfo` every two seconds. Battery readings use `/sys/class/power_supply` every 30 seconds. Disabling all three stops the worker. Demo mode skips the worker entirely.

Live clicks on Niri and audio controls affect the running session. Cancel only rolls back panel preferences. Niri widgets share one reconnecting event stream. On disconnect, stale targets disappear and “Niri offline” appears. Removing all Niri widgets stops the stream. Removing the volume widget stops its `pactl subscribe` process.

## Background opacity

**Layout → Blur behind panel** requests [compositor blur](https://niri-wm.github.io/niri/Window-Effects.html) across the entire output edge, including the spaces between islands. It adds no color and stays below applications. Without `ext-background-effect-v1` the strip stays transparent. The compositor controls blur strength. Existing profiles keep using `panel_backdrop_opacity` as a switch (0 off, 1–100 on).

Enable **Reserve space for the panel** to keep tiled windows clear. **Extra blur coverage** (`panel_blur_extension`, 0–64 logical pixels, default 16) extends blur toward windows without moving them. Set it to the compositor gap, for example 8 for Niri’s `gaps 8`. The panel height, outer margin and any reserved **Window gap** are already included. Blur never stops short of the panel itself.

In **Colors**, move **Shell opacity** or choose **Link** to use a shared background opacity. **Panel** and **Menus** can override it independently. Choose **Reset** next to either override to inherit again. The bar follows changes immediately. Settings keep at least 88% background opacity for readability and leave the wallpaper outside their rounded corners untouched. Save to persist or cancel to restore the previous values. The control affects backgrounds, including nested groups, while text and symbols keep their own colors. Very low values can make text hard to read on bright or patterned wallpapers.

All three percentages accept 0–100. Omit an override to inherit. Place these keys before any TOML tables.

```toml
shell_opacity = 90
# panel_override = 78
# menu_override = 98
```

Without a shared value or overrides, existing profiles keep `opacity` for the panel and `sheet_opacity` for glass menus. Other menu styles default to opaque.

## TOML reference

- Set `left`, `center` and `right` to ordered arrays of unique widget keys. Choose `edge = "top"` or `"bottom"`. Optional `output = "DP-1"` selects one connector reported by `niri msg outputs`. The first output is used by default. Reload after display changes.
- Set `compact = true` to center a content-sized layer. Its three groups follow one another in order. With `compact = false` (default), the middle group stays centered when space permits. It shifts sideways to avoid the outer groups. Drag horizontally if all three groups together exceed the available width.
- Dimensions are logical pixels. Set `height` to 30–96 and `radius` to 0–half the height. Set `margin` (outer edge and sides), `padding` (inner sides) and `gap` (between widgets in one zone) to 0–64.
- Choose an installed `font` family and optionally a separate `heading_font`. Set `font_size` to 10–24, at most the height minus 18. The renderer can substitute a missing font.
- Choose `palette` from `amber`, `lavender`, `sky`, `mint`, `rose`, `coral`, `lime`, `slate`, `arctic`, `obsidian`, `aurora`, `swiss`, `night-owl`, `nord`, `tokyo-night`, `rose-pine`, `tomorrow-night-blue`, `abyss`, `catppuccin`, `gruvbox`, `dracula`, `solarized` and `everforest`. Set `light = true` for the day variant.
- Choose `treatment` from `soft`, `plain`, `tiles`, `capsules`, `islands` and `glass`. The legacy glass setting `sheet_opacity` accepts 80–100. Soft joins related adjacent widgets. Capsules draws separate outlines over the panel surface. The full layer still accepts pointer input between widgets. Set `marker` to `fill`, `ring` or `line`. Set `opacity` to 50–100 and `border` to true or false.
- Set `icon_size` to 14–24, `bold_icons` to true or false and `icon_tint` to `neutral`, `accent` or `color`. Set `volume_label` to `auto`, `icon` or `percent`. Set `metric_labels = false` to hide system percentages on the bar.
- Set `motion = false` to disable hover, settings and navigation transitions. Workspace focus feedback is immediate in either mode. There is no idle animation.
- Use `labels = "numbers"`, `"names"`, `"dots"`, `"apps"`, `"focus"` or `"track"`. Apps shows the active application icon for each workspace. A hollow dot marks an empty workspace. Missing icons use a category glyph or a window outline. Focus reveals the name or number of the active or hovered workspace without shifting its neighbors. With `hide_empty = true`, occupied, named and urgent workspaces remain visible along with one real empty workspace if available. The active empty workspace takes priority. The focused application label disappears in the Niri overview. **Behavior** controls `show_date`, `show_seconds` and `locale` (`"auto"`, `"en"`, `"en-US"`, `"de"`, `"it"`, `"fr"`, `"es"`, `"ru"`). Auto uses LC_TIME then LANG with English as the fallback. Omit `twelve_hour` for locale defaults or set it to true or false. Set `week_start` to `"monday"` or `"sunday"`. Changing **Language** updates the interface without restarting. The embedded catalogue in `src/messages.txt` serves both Slint and Rust. Names supplied by applications, devices, networks and themes stay unchanged. English uses British spelling and a 24-hour default, while US English uses a 12-hour default. External diagnostics may retain their original language. Set `stacked_clock = true` to put the date below the time when visible.

MicaRail looks up PNG and SVG icons in installed XDG desktop entries and icon directories, including matches by `StartupWMClass`. Icons keep their original aspect ratio. The preview loads and caches visible artwork at the display size. The launcher shares its desktop index with the Dock on first use and launches only visible results. It decodes visible icons on a worker and caches them by application ID and physical size. The interactive launcher layer is sized to the sheet. A separate static layer handles outside clicks without taking keyboard focus. The index lasts for the process lifetime. Restart after installing new applications. To override an ambiguous Niri application ID, put this optional table **after** the top-level keys. Use exact IDs as keys and installed icon names as values.

```toml
[app_icons]
"org.example.Editor" = "text-editor"
```

The preview targets one output. The settings editor fits 680 × 560 to 780 × 600 logical pixels. Drag a size slider or use its arrow keys and −/+ buttons for individual steps. On small displays try dots, compact system icons or the minimal widget layout.

## Implementation

[SlintLu](https://github.com/LunaDashWM/SlintLu/tree/2f8a5fa561174f67d1fe2930b29e3799ac14bef9) is a GPL-3.0-only library dependency. Review distribution obligations before shipping binaries. The locked SlintLu manifest requires Slint `~1.18`. MicaRail pins the compiler, core and runtime to 1.18.1, disables SlintLu default features and uses the software renderer. The build script compiles [panel.slint](../ui/panel.slint). The Wayland platform must support [layer-shell](https://wayland.app/protocols/wlr-layer-shell-unstable-v1) before any window is shown.

[Noctalia legacy-v4](https://github.com/noctalia-dev/noctalia/tree/legacy-v4) informed the workspace, clock and calendar behavior. See the [port notes](roadmap.md#legacy-v4-port) and [MIT notice](licenses/noctalia-v4.txt). MicaRail uses compiled Slint components and system fonts. No QML, Quickshell or Noctalia assets are bundled.

```sh
cargo fmt --check
cargo check --locked -j 1
cargo clippy --all-targets --locked -j 1 -- -D warnings
cargo test --locked -j 1
```

See the [roadmap](roadmap.md) for subsequent stages.
