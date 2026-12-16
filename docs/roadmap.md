# MicaRail roadmap

1. **Manual panel preview.** Run one compiled Slint layer on Niri. Check the workspace event stream, click targets, minute clock, two palettes, reload and shutdown next to the existing shell. Validate fractional scaling on a compositor already configured for it.
2. **Everyday controls.** Volume and mute are available through the optional audio widget. Next, add a StatusNotifierItem tray and an application launcher. Start and stop each service with its widget. Keep keyboard focus opt-in for interactive surfaces.
3. **Notifications and outputs.** Introduce notifications with an explicit handover from the current daemon. Handle monitor additions, removal, independent scales and per-output workspace state.
4. **Settings and locking.** Extend the live panel editor to manage shell-wide preferences and output profiles. Integrate a dedicated session locker only after verifying secure session-lock semantics, authentication and failure recovery.

Measure proportional set size (PSS) on the same Niri session with matching modules, outputs, workload and sampling procedure. A partial shell cannot establish a memory advantage over a full shell.
