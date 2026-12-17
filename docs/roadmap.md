# MicaRail roadmap

1. **Manual panel preview.** Run one compiled Slint layer on Niri. Check the workspace event stream, click targets, minute clock, light and dark palettes, reload and shutdown next to the existing shell. Validate fractional scaling on a compositor already configured for it.
2. **Everyday controls.** The panel supports volume and mute, application search and pinned favorites. Next, add a StatusNotifierItem tray and refresh the application catalog when installed entries change. Start and stop each service with its widget. Keep keyboard focus opt-in for interactive surfaces.
3. **Notifications and outputs.** Introduce notifications with an explicit handover from the current daemon. Handle monitor additions, removal, independent scales and per-output workspace state.
4. **Settings and locking.** Extend the live panel editor to manage shell-wide preferences and output profiles. Integrate a dedicated session locker only after verifying secure session-lock semantics, authentication and failure recovery.

Measure proportional set size (PSS) on the same Niri session with matching modules, outputs, workload and sampling procedure. A partial shell cannot establish a memory advantage over a full shell.

## Legacy v4 port

The reference is [noctalia-dev/noctalia at f6c7c01](https://github.com/noctalia-dev/noctalia/tree/f6c7c01bb3023e290a91fed130810f623fcdcc06) on the legacy-v4 branch. See the [MIT notice](licenses/noctalia-v4.txt). The checkout is optional and is never read at runtime.

| Reference under Modules | Native implementation | Remaining work |
| --- | --- | --- |
| Bar/Widgets/Workspace.qml | ui/workspace-strip.slint and src/panel.rs handle focus, occupancy, urgency, installed application icons, labels and scroll navigation through Niri IPC. | Multi-window groups and window previews |
| Bar/Widgets/Clock.qml | ui/panel.slint and src/panel.rs provide inline and stacked time, minute updates and a calendar toggle. | Locale-aware formats |
| Cards/CalendarMonthCard.qml | ui/calendar.slint and src/calendar.rs provide month navigation, a Monday-first grid, the current ISO week and a shortcut to today. | Configurable week start and optional event sources |
| Panels/ControlCenter/ControlCenterPanel.qml and Cards/ShortcutsCard.qml | ui/controls.slint and src/controls.rs assemble ordered cards, share Niri actions and offer live color choices. The editor manages card order and visibility. System readings share a worker in src/metrics.rs. | Media playback and device controls |
| Cards/AudioCard.qml | src/audio.rs and ui/controls.slint control output volume and mute with a local drag preview. | Input levels and device selection |
