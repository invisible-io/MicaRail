## **CHANGELOG**

## **UNRELEASED**

### Changes in 2026-12-20

- *Kept the edge-activated Dock visible until an app selection or focus change and rendered larger icons at both zoom sizes.*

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
