# **CHANGELOG**

## **v0.1.4-beta**

### Changes in 2027-01-02

- *Refreshed the Launcher and Dock application catalog in the background so installed, updated and removed applications appear without restarting MicaRail.*

- *Used desktop IDs consistently for application names and icons, including nested entries and applications without icon metadata, and discarded stale artwork after a catalog change.*

- *Kept the selected application on catalog and favorites updates, and dismissed its context menu when it left the list.*

- *Added regression tests for desktop catalog changes and keyboard activation after reordering favorites.*

## **v0.1.3-beta**

### Changes in 2026-12-31

- *Moved audio subscriber and command cleanup off the interface thread, bounded command durations and output, and stopped publishing results from a replaced audio service.*

- *Coalesced redundant audio refresh events and reaped cancelled audio subprocesses.*

- *Prevented overlapping background radio polls and preserved correlation and busy state for explicit Wi-Fi and Bluetooth actions.*

- *Preserved manual IPv4 and DNS drafts and network selection after rejected saves, and closed the form only after a matching successful operation.*

- *Coalesced superseded volume and brightness settings without reordering device switches, mute toggles or media transport actions, and reported device command queue saturation instead of silently dropping requests.*

- *Added regression tests for audio cancellation, delayed radio refreshes, failed network settings and device command backpressure.*

- *Sent explicit Play and Pause commands to the displayed MPRIS player, refreshed its actual playback status after commands and kept equally active player selection stable.*

- *Added a seekable playback timeline with pointer and keyboard controls, validated player ownership and track identity before seeking, and kept unsupported or unknown-duration media read-only.*

- *Added media regression tests for delayed playback acknowledgements, track changes, long durations and timeline interaction.*

- *Kept the playback timeline visible during temporary MPRIS timing gaps, marked bounded same-track readings as approximate, and restored seeking automatically when the player reported fresh capabilities and track information.*

## **v0.1.2-beta**

### Changes in 2026-12-31

- *Serialized calendar event saves between MicaRail instances and detected edits to the event file before applying stale changes.*

- *Made calendar photo replacement atomic, preserved the source image and allowed damaged calendar copies to be replaced or removed.*

- *Added keyboard navigation and activation for dates and existing events, restored date focus after leaving the event view and made the wide Glass weather card keyboard accessible.*

- *Added an in-app update action that downloads the explicitly selected official Linux release over HTTPS and checks its SHA-256, architecture and embedded version before installation.*

- *Retained a rollback executable during updates, reported progress and installation errors, and displayed a restart notice without restarting the current session.*

- *Kept the About version synchronized with Cargo metadata and added a version command that does not start Wayland.*

- *Added regression tests for concurrent calendar edits, damaged photo recovery, keyboard navigation and update integrity, duplicate requests and installation rollback.*

## **v0.1.1-beta**

### Changes in 2026-12-31

- *Tracked global window focus across Niri outputs separately from the active window on each workspace, and preferred the local active window when focusing an application on another output.*

- *Resolved Dock clicks against current windows instead of stale artwork results, kept middle-click as an explicit new-instance action and avoided unwanted launches after an app opened or closed.*

- *Kept keyboard selection attached to the application ID when Dock rows moved or disappeared, and prevented Enter or Delete from acting on a different window after a preview selection vanished.*

- *Made repeated Shift-arrow pin moves relative to the current saved order so they continued moving the selected application while writes were pending.*

- *Kept right-click menus attached to the application under the pointer when the Dock was being navigated with the keyboard.*

- *Cancelled pin reordering when a drag returned to its starting slot, without launching the dragged application.*

- *Kept auto-hide from retracting the Dock while the pointer was over a preview or a preview control was held.*

- *Gave window previews and context menus their own width within the available display space, even when the Dock held only one application.*

- *Kept preview positions aligned with their application as the Dock scrolled, and reset the scroll offset when the strip collapsed.*

- *Moved Dock previews into a separate compact Wayland layer so the surrounding transparent area no longer formed part of the expanded strip's input region.*

- *Kept quick controls open when F6 could not enter the Dock and restored them if keyboard focus could not be transferred.*

- *Reported failed favorite saves through notifications when the launcher was closed.*

- *Retained visible artwork across state changes without clearing the entire icon cache at 64 applications.*

- *Kept Niri IPC update messages compact by storing complete desktop snapshots separately from smaller focus and clearance events.*

- *Added regression coverage for global focus, queued pin moves, changing window identities, drag cancellation, preview geometry and interaction, scrolling and artwork cache retention.*

## **v0.1.0-beta**

### Changes in 2026-12-30

- *Cached compiled Rust dependencies in Linux CI and reserved release builds for main, version tags and manual runs.*

- *Made workspace input tests independent of demo font metrics and launcher scrolling tests independent of scheduler delays.*

- *Kept personal Cove and Orbit profiles out of Git and made configuration tests independent of both files.*

- *Added an on-demand update check to About in panel settings, including beta builds and a link to GitHub Releases.*

- *Added a per-user installer that checks release downloads against SHA-256 checksums and backs up the previous executable.*

- *Added draft Linux x86-64 releases for version tags and a gallery of six desktop screenshots.*

- *Added setup instructions in six languages, moved the full user guide to docs and documented contribution and private reporting procedures.*

### Changes in 2026-12-29

- *Replaced the solid strip behind the panel with compositor blur and added controls for extending it to the window edge.*

- *Tightened the spacing between adjacent clock and weather widgets while keeping separate click targets.*

- *Refreshed the panel, Dock, launcher, settings and flyouts with the MicaRail logo, clearer selections and shared controls for light and dark themes.*

- *Kept menus from getting stuck when animations were turned off during dismissal.*

- *Prevented a click in notification history from activating a different message or group after the list changed.*

- *Added keyboard controls for recording options, kept horizontal scrolling from changing opacity and made room for longer calendar labels.*

- *Added an optional Wayland greeter for greetd with a fixed Niri session and masked authentication prompts.*

- *Added a matching swaylock theme and a fallback when logind could not confirm locking.*

- *Restored audio subscriptions after server disconnects with bounded retry delays.*

- *Added Linux CI for formatting, linting, tests and a locked release build.*

- *Licensed MicaRail under AGPL-3.0-only and included the GPLv3 text for linked components.*

- *Redesigned incoming notifications with app icons, a slide from the selected corner and smoother dismissal. Kept replacements paused under the pointer and prevented clicks from carrying over to a different message.*

- *Added an adjustable full-width backdrop behind the panel, independent of widget and menu opacity.*

- *Moved the weather button before the photo button in the calendar.*

- *Added automatic forecast retries when the network is unavailable at login or during an update.*

### Changes in 2026-12-28

- *Added an adjustable gap between the panel and tiled windows when the panel reserves space.*

- *Separated the All day switch from its label in the event editor and added keyboard control.*

- *Added a standalone Niri include for MicaRail startup, launcher and settings shortcuts, media keys and Arctic window colors.*

- *Matched Panel settings icons to the selected accent, refined button spacing and kept background blur out of the rounded corners.*

- *Added hover details for CPU frequency and temperature, used and available RAM, and battery status, charge, health, power and remaining time.*

- *Added a shared Celsius and Fahrenheit setting for forecasts and CPU temperature, with a unit switch in the weather view.*

- *Redesigned Panel settings with smaller controls, moving glass highlights and grouped layout and Dock preferences.*

- *Added a shared MicaRail icon to the sidebar and About page, placed the version below the mark and grouped system details by device type.*

- *Fitted all 15 styles into one keyboard-navigable gallery with palette colors, panel shapes and selection markers.*

- *Reduced memory retained after palette changes by stretching identical background columns and releasing obsolete editor tints. Reused a single profile copy when matching presets.*

- *Reduced the size of release builds by optimizing the application crate for size while keeping the renderer and codecs at their normal release settings.*

- *Added keyboard shortcuts for settings, quick controls and launching numbered application results. Kept filtered grids navigable while editing search text and prevented repeated launches and pin changes from held keys.*

### Changes in 2026-12-27

- *Kept one available empty workspace visible when switching desktops, softened changes to the focused application label and hid it in the Niri overview.*

- *Restored Escape navigation after changing pages, clearing notification history or removing focused controls.*

- *Grouped notifications with Do not disturb, distinguished microphone and output controls and refined the media and display sliders.*

- *Moved tray visibility into the header, added icon labels and nested keyboard menus, loaded private status icons, removed stale items and discarded late application replies.*

- *Compacted panel settings with grouped controls, precise size sliders, scrollable sections, a fixed action row and optional compositor blur. Removed sample panels and hover previews.*

- *Added an About MicaRail page with the package version, motherboard, processor, physical core count, memory usage and individual graphics card models, drivers, PCI IDs and reported video memory.*

- *Redesigned notification pop-ups and grouped history. Added controls for corner placement, default duration and message visibility.*

- *Kept the selected keyboard backlight step visible while waiting for the device to report the new level and added keyboard control of the slider.*

- *Added transitions into and out of the calendar photo editor while preserving the selected month.*

- *Added optional panel space reservation and an example startup configuration for Niri.*

### Changes in 2026-12-25

- *Redesigned the power menu with six keyboard shortcuts and separate confirmation. Added screen locking, Niri logout and restart to UEFI setup.*

- *Redesigned quick controls around a coastal clock, paired radio controls, a record shortcut and a four-action toolbar. Added scrolling for short displays and keyboard control of the volume slider.*

- *Connected the wide calendar to the forecast from the coastal date panel and kept personal calendar photos intact.*

- *Added sliding workspace, application and sidebar highlights, directional page transitions and panel-edge entrances.*

- *Added the Beacon style and reworked the gallery to preview custom layouts and all fifteen presets on hover or keyboard focus.*

### Changes in 2026-12-24

- *Redesigned the scenic clock and calendar around a shared railway illustration, refreshed quick controls and settings, and added a moving workspace ring to the panel.*

- *Smoothed Dock magnification across fixed app targets, kept previews open when switching icons and grouped windows in a single pass.*

- *Eased wheel scrolling in Applications, kept direct manipulation immediate and accumulated small trackpad movements in the calendar and wallpaper picker.*

- *Updated notification groups, weather ranges and playback controls, including a record sleeve for tracks without artwork.*

- *Kept Dock window actions bound to the selected ID when previews change during keyboard or pointer input.*

- *Added group routing, shared or separate proxy endpoints, per-protocol checks and a commented TOML example. Preserved legacy assignments and blocked launches on invalid startup profiles.*

- *Improved keyboard focus, navigation and native transitions in the panel, Dock, quick controls, application picker and settings.*

- *Added a shared translation catalogue for English, US English, German, Italian, French, Spanish and Russian across Slint views and Rust messages.*

- *Expanded regression coverage for proxy assignments, translation parameters, crowded Dock previews and rendering across palettes and scales.*

### Changes in 2026-12-23

- *Applied application proxy assignments to new Dock launches and explained password exposure and fallback storage in the profile form.*

- *Suppressed Dock previews during IPC outages and improved notification contrast over light and dark wallpapers.*

- *Distinguished Bluetooth radio blocks, access failures and missing adapters, and verified power changes through BlueZ.*

- *Added Abyss, Catppuccin, Gruvbox, Dracula, Solarized and Everforest in dark and light modes.*

- *Added collapsible notification groups, expandable messages and keyboard feedback in quick controls.*

- *Moved the system tray below the header and remembered its visibility across launches.*

- *Localized date and time labels across the panel, calendar and forecast and added optional seconds.*

- *Added Dock window lists, independent Dock favorites and application ordering controls.*

- *Added optional per-application HTTP, HTTPS and SOCKS5 launch profiles, exclusions and connection tests.*

### Changes in 2026-12-22

- *Grouped calendar actions beside Today and moved the saved city count into the search row.*

- *Added Night Owl, Nord, Tokyo Night, Rosé Pine and Tomorrow Night Blue with light variants and two rows of palette choices.*

- *Added grouped notification history, unread counts, quiet mode and a toast queue with hover pause.*

- *Added a StatusNotifierItem tray with application menus and overflow in quick controls.*

- *Added local calendar events, day markers, conflict checks and reminders through the notification center.*

- *Unified transition timings and easing across the shell and added staggered list entrances with reduced motion support.*

- *Moved editor saves, profile reloads, font discovery and calendar print reads off the UI thread.*

- *Restored the wallpaper folder and applied image from the profile, skipped unreadable fallback images and kept navigation responsive during preparation.*

- *Moved saved cities beside the weather heading and added a count, keyboard focus and a list transition.*

- *Extended Dock hit areas and added keyboard navigation, pin reordering, tooltips and urgent window indicators.*

- *Moved wallpaper, city and favorite profile writes to one background queue.*

- *Added NetworkManager Wi-Fi controls, signal-sorted access points, connection details and IPv4 and MAC settings.*

- *Added BlueZ discovery, pairing, connection controls and device battery readings.*

### Changes in 2026-12-21

- *Made the Dock retract when the pointer rests at the screen edge and stay open over the icons.*

- *Accelerated JPEG and PNG previews in development builds and prepared the selected wallpaper in the background.*

- *Added Enter to apply the selected wallpaper and shortened the transition.*

- *Added saved city switching and more space around forecast temperatures.*

- *Centered power actions and the wallpaper picker on the panel display.*

- *Filtered disconnected ports, added microphone selection, volume and mute, and verified the requested audio route after switching.*

- *Separated media and capture shortcuts and kept sliders under the pointer while waiting for device updates.*

- *Added a wallpaper carousel with keyboard and wheel navigation, progressive previews and a bounded session cache.*

### Changes in 2026-12-20

- *Adjusted Dock activation and dismissal to window overlap, pointer returns and active presses, and rendered larger icons at both zoom sizes.*

- *Made Escape dismiss a single menu level and added numbered shortcuts to power confirmations.*

- *Expanded the weather sheet with local hourly temperatures, apparent temperature, humidity and wind.*

- *Added silent screen, window and region recording with a portal preview and separate panel and Dock visibility controls.*

- *Added keyboard backlight steps and default audio output selection to Music and display.*

- *Added personal wallpaper folders, session-only background layers, crossfades and desktop restoration.*

- *Tuned entrance and exit curves, shared switch and press feedback and prevented repeated dismissal callbacks.*

- *Excluded local credential folders and machine-specific profiles from Git.*

- *Enabled notifications on available session buses and added delivery status and a local preview to settings.*

- *Added Fjord, Ink, Boreal and Paper, live style previews and separate body and heading font choices with Cyrillic samples.*

- *Unified panel and menu transitions, added reduced motion support to the new views and reduced the memory used by cached backgrounds at native scale.*

- *Added a floating Dock with shared favorites, running window indicators, configurable placement and hover magnification.*

- *Added local calendar photos, compared daily forecast ranges and clarified power confirmations.*

- *Added MPRIS playback, display brightness and full-output or selected-area screenshots to quick controls.*

- *Added an optional notification service with stacked messages, urgency, replacement, dismissal and actions.*

- *Added a single-use masked prompt for local parent applications with a locked input buffer and a private packet channel.*

- *Separated the application picker from its outside-click layer, reused result rows and icons, and made scrolling follow input directly.*

- *Added window selection by stable Niri ID to the active workspace and quick controls while retaining workspace navigation.*

- *Added city search results, saved forecast coordinates, displayed local observation times and marked stale forecasts.*

- *Linked shell background opacity across themes with separate panel and menu overrides and live reset controls.*

- *Reshaped panel and menu corners, cached their rendered surfaces and revised application search, calendar artwork and color settings.*

- *Separated live and simulated startup instructions and isolated the reference Cove profile from editable user settings.*

### Changes in 2026-12-19

- *Added Cove with a compact glass bar, independent menu opacity, a two-pane application library with category filters and a calendar that tracks the current month.*

- *Rendered panel and window fills with matching antialiased corners and borders at the output pixel scale.*

- *Replaced launcher paging with continuous scrolling, reusable rows, keyboard navigation and a choice of list or grid.*

- *Rendered SVG icons at the requested display density and moved launcher artwork decoding off the UI thread.*

- *Created a per-user configuration profile on first launch and added a session-only mode.*

- *Added an optional Open-Meteo forecast with city selection in the calendar and a movable weather widget.*

- *Added confirmation screens for suspend, restart and shutdown in quick controls.*

- *Added Vista as the default design with separate panel groups and a workspace line that shows the selected number without moving adjacent targets.*

- *Added a palette-aware railway illustration to the calendar and control center with independent switches and optional system gauges.*

- *Added Sunday and Monday week starts, highlighted weekends and kept the calendar grid usable when the date illustration no longer fits.*

- *Updated the design gallery and added optional transitions for flyouts, settings and launcher navigation.*

### Changes in 2026-12-17

- *Kept the panel and control center on the same workspace selection during fast switches and preserved drag-to-scroll on crowded workspace lists.*

- *Added searchable applications and a separate favorites grid with keyboard navigation, profile-backed pins and a SIGUSR2 shortcut for opening search.*

- *Enabled Escape and outside clicks to dismiss the calendar and added keyboard month navigation.*

- *Centered application artwork, preserved its proportions and smoothed icon edges at the display size.*

- *Grouped related panel actions and readings in Drift, simplified the control center and arranged the widget editor in panel order.*

- *Added Drift and Pearl designs, centered the default clock and kept crowded panel groups from overlapping.*

- *Added optional CPU, memory, battery and day mode widgets, plus a system summary and an analog clock in the control center.*

- *Reorganized settings with sidebar navigation, quick widget layouts and controls for reordering, hiding and restoring cards.*

- *Added adjustable icon size, stroke weight, tint and percentage labels, and matched the calendar to the selected palette.*

- *Aligned the five workspace label choices and their click targets on a single grid.*

- *Replaced initials and empty workspace numbers in Apps with installed icons, fallback glyphs and hollow dots. Added per-application icon overrides.*

- *Added the Mist profile, translucent widget groups and an optional active application widget.*

- *Simplified the settings, calendar and control center headers and reduced their height.*

- *Added a configurable control center with Niri shortcuts, workspace switching, output volume and live theme selection.*

- *Added the Orbit profile and a startup option for opening quick controls.*

- *Displayed the active application on each workspace and limited UI updates to visible application changes.*

- *Added an expanding workspace label, scroll navigation and a Twilight panel profile.*

- *Added a two-line clock option and a layer-shell month calendar.*

### Changes in 2026-12-16

- *Added six visual presets, eight palettes with light and dark variants, and live controls for widget surfaces, markers, borders and opacity.*

- *Added a compact Wayland surface sized to its widgets, a sliding workspace indicator and an original mountain motif.*

- *Redesigned settings with a layered skyline, animated tab transitions and segmented selectors.*

- *Kept active services connected while moving widgets and updated only changed rows in the editor.*

- *Added an interactive Wayland settings panel with live previews, cancellation and conflict checks when saving TOML.*

- *Added a Niri profile with overview and keyboard controls, selectable output and edge, named or compact workspace indicators and clock options.*

- *Added an optional output volume widget with event-based updates, click-to-mute and scroll adjustment.*

- *Added a manual Wayland panel with a local clock, amber and lavender palettes, and optional state transitions.*

- *Connected workspace indicators and click targets to Niri IPC with an offline state and automatic reconnection.*

- *Added ordered TOML zones, validation and signal-based reload with rollback on invalid input.*

- *Documented the manual preview, shutdown procedure and shell roadmap.*
