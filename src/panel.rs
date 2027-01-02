use crate::{
    Module, Panel, PanelBackdrop, Rail, Result, SpaceItem,
    audio::{Adjustment, Audio, Level},
    config::{Config, Edge, Labels, Widget},
    design::{Marker, Treatment},
    desktop::Desktop,
    ipc,
    metrics::{Battery, Memory, Monitor, Readings, Status},
};
use chrono::{Local, Timelike};
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use slintlu::{Anchors, KeyboardMode, LayerConfig, Margins, SurfaceRole};
use std::{rc::Rc, time::Duration};

fn modules(widgets: &[Widget]) -> ModelRc<Module> {
    ModelRc::new(VecModel::from(
        widgets
            .iter()
            .map(|w| match w {
                Widget::Launcher => Module::Launcher,
                Widget::Favorites => Module::Favorites,
                Widget::Cpu => Module::Cpu,
                Widget::Memory => Module::Memory,
                Widget::Battery => Module::Battery,
                Widget::Mode => Module::Mode,
                Widget::Clock => Module::Clock,
                Widget::Weather => Module::Weather,
                Widget::Application => Module::Application,
                Widget::Layout => Module::Layout,
                Widget::Overview => Module::Overview,
                Widget::Settings => Module::Settings,
                Widget::Volume => Module::Volume,
                Widget::Workspaces => Module::Workspaces,
            })
            .collect::<Vec<_>>(),
    ))
}

pub(crate) fn app_symbol(id: &str) -> slint::SharedString {
    let normalized = id.trim().to_ascii_lowercase();
    let name = normalized.rsplit('.').next().unwrap_or_default();
    match name {
        "foot" | "alacritty" | "kitty" | "wezterm" | "ghostty" | "terminal" | "konsole"
        | "ptyxis" => "terminal".into(),
        "firefox" | "chromium" | "google-chrome" | "brave-browser" | "qutebrowser" | "zen"
        | "vivaldi-stable" => "browser".into(),
        "code" | "codium" | "zed" | "texteditor" | "codex" | "idea" | "rustrover" => {
            "editor".into()
        }
        _ if normalized.starts_with("jetbrains-") => "editor".into(),
        "nautilus" | "thunar" | "dolphin" | "pcmanfm" => "files".into(),
        "discord" | "vesktop" | "signal" | "element" | "telegram" | "slack" => "chat".into(),
        _ if normalized == "org.telegram.desktop" => "chat".into(),
        _ => "window".into(),
    }
}

type IconPaths = std::collections::HashMap<u64, std::path::PathBuf>;

fn update(panel: &Panel, desktop: Option<&Desktop>, c: &Config, demo: bool, icons: &IconPaths) {
    let rail = panel.global::<Rail>();
    let status = match desktop {
        None => "Niri offline",
        Some(s) if s.spaces.is_empty() && c.enabled(Widget::Workspaces) => "No workspaces",
        _ if demo => "Demo",
        _ => "",
    };
    rail.set_status(status.into());
    rail.set_online(desktop.is_some());
    rail.set_focused_window(
        desktop
            .and_then(|d| d.focused_window)
            .map(|id| id.to_string())
            .unwrap_or_default()
            .into(),
    );
    rail.set_layout_name(
        desktop
            .map(Desktop::layout_label)
            .unwrap_or_default()
            .into(),
    );
    rail.set_in_overview(desktop.is_some_and(|d| d.overview));
    rail.invoke_refresh_controls();
    if !c.dock && !c.enabled(Widget::Workspaces) && !c.enabled(Widget::Application) {
        return;
    }
    if c.enabled(Widget::Application) {
        let active = desktop.filter(|d| !d.overview).and_then(|d| {
            d.spaces
                .iter()
                .find(|space| space.active)
                .map(|space| (d, space.id))
        });
        if demo {
            let name = match active.map(|(_, id)| id) {
                Some(1) => "Editor",
                Some(2) => "Browser",
                Some(3) => "Terminal",
                Some(4) => "Chat",
                _ => "",
            };
            rail.set_application_id(Default::default());
            rail.set_application_name(name.into());
        } else {
            application_name(&rail, active.and_then(|(d, id)| d.app_id(id)));
        }
    }
    let model = rail.get_spaces();
    let rows = model
        .as_any()
        .downcast_ref::<VecModel<SpaceItem>>()
        .unwrap();
    // Keep one real Niri landing spot when hiding empty workspaces. Prefer
    // the active one during transitions, otherwise use the last spare.
    let spare = desktop.filter(|_| c.hide_empty).and_then(|d| {
        d.spaces
            .iter()
            .rev()
            .filter(|s| !s.occupied && !s.urgent && s.name.is_none())
            .min_by_key(|s| !s.active)
            .map(|s| s.id)
    });
    let spaces: Vec<_> = desktop
        .into_iter()
        .flat_map(|d| &d.spaces)
        .filter(|s| {
            !c.hide_empty || Some(s.id) == spare || s.occupied || s.urgent || s.name.is_some()
        })
        .collect();
    rail.set_current(
        spaces
            .iter()
            .position(|space| space.active)
            .map_or(-1, |i| i as i32),
    );
    while rows.row_count() > spaces.len() {
        rows.remove(rows.row_count() - 1);
    }
    let icon_size = rail.get_glyph_size() * panel.window().scale_factor();
    for (i, s) in spaces.into_iter().enumerate() {
        let targets = desktop.map(|d| d.targets(s.id)).unwrap_or_default();
        let windows = targets
            .iter()
            .enumerate()
            .map(|(i, &(id, app, current))| crate::WindowTarget {
                application: app.into(),
                title: desktop
                    .and_then(|d| d.titles.get(&id))
                    .map(|t| t.as_str().into())
                    .unwrap_or_default(),
                urgent: desktop.is_some_and(|d| d.urgent(id)),
                key: id.to_string().into(),
                current,
                label: format!("{}  {}", i + 1, crate::icons::display_name(app)).into(),
            })
            .collect::<Vec<_>>();
        let old = rows.row_data(i);
        let windows = old
            .as_ref()
            .filter(|row| row.windows.iter().eq(windows.iter().cloned()))
            .map(|row| row.windows.clone())
            .unwrap_or_else(|| ModelRc::new(VecModel::from(windows)));
        let row = SpaceItem {
            windows,
            key: s.id.to_string().into(),
            icon: icons
                .get(&s.id)
                .and_then(|path| crate::icons::load(path, icon_size))
                .unwrap_or_default(),
            symbol: app_symbol(if demo {
                match s.id {
                    1 => "code",
                    2 => "firefox",
                    3 => "foot",
                    4 => "discord",
                    _ => "",
                }
            } else {
                desktop.and_then(|d| d.app_id(s.id)).unwrap_or_default()
            }),
            number: s.index.to_string().into(),
            name: s.name.as_deref().map(str::trim).unwrap_or_default().into(),
            urgent: s.urgent,
            occupied: s.occupied,
            active: s.active,
        };
        match old {
            Some(old) if old != row => rows.set_row_data(i, row),
            None => rows.push(row),
            _ => {}
        }
    }
    reconcile_focus(&rail);
    rail.invoke_refresh_dock();
}

fn application_name(rail: &Rail<'_>, app: Option<&str>) {
    rail.set_application_id(app.unwrap_or_default().into());
    rail.set_application_name(
        app.map(crate::icons::display_name)
            .unwrap_or_default()
            .into(),
    );
}

pub fn refresh_application_names(panel: &Panel) {
    let rail = panel.global::<Rail>();
    let app = rail.get_application_id();
    if !app.is_empty() {
        rail.set_application_name(crate::icons::display_name(&app).into());
    }
    for space in rail.get_spaces().iter() {
        for (index, mut window) in space.windows.iter().enumerate() {
            let label = format!(
                "{}  {}",
                index + 1,
                crate::icons::display_name(&window.application)
            );
            if window.label != label.as_str() {
                window.label = label.into();
                space.windows.set_row_data(index, window);
            }
        }
    }
    rail.invoke_refresh_dock();
}

fn reconcile_focus(rail: &Rail<'_>) {
    if rail.get_selected() == rail.get_current() {
        rail.set_pending(-1);
    }
}

fn focus_changed(panel: &Panel, index: usize, app: Option<&str>) {
    let rail = panel.global::<Rail>();
    let rows = rail.get_spaces();
    let Some(mut next) = rows.row_data(index) else {
        return;
    };
    if let Ok(previous) = usize::try_from(rail.get_current())
        && previous != index
        && let Some(mut old) = rows.row_data(previous)
    {
        old.active = false;
        rows.set_row_data(previous, old);
    }
    next.active = true;
    rows.set_row_data(index, next);
    rail.set_current(index as i32);
    reconcile_focus(&rail);
    rail.invoke_refresh_dock();
    application_name(&rail, app.filter(|_| !rail.get_in_overview()));
}

fn tick(panel: &Panel, timer: &Rc<Timer>, clock: crate::clock::Clock) {
    let now = Local::now();
    let rail = panel.global::<Rail>();
    rail.set_minutes((now.hour() * 60 + now.minute()) as i32);
    rail.set_time(clock.time(now.time()).into());
    rail.set_long_date(clock.locale.date(now.date_naive(), false).into());
    rail.set_date(clock.locale.date(now.date_naive(), true).into());
    let period = if clock.seconds { 1000 } else { 60_000 };
    rail.invoke_refresh_controls();
    let weak = panel.as_weak();
    let next = Rc::downgrade(timer);
    timer.start(
        TimerMode::SingleShot,
        Duration::from_millis((period - now.timestamp_millis().rem_euclid(period)) as u64),
        move || {
            if let (Some(panel), Some(timer)) = (weak.upgrade(), next.upgrade()) {
                tick(&panel, &timer, clock);
                crate::with_app(|app| {
                    if let Some(calendar) = &app.calendar {
                        calendar.refresh(Local::now().date_naive());
                    }
                    Ok(())
                });
            }
        },
    );
}

fn show_volume(panel: &Panel, level: Option<Level>) {
    let rail = panel.global::<Rail>();
    rail.set_volume(level.map_or(-1, |l| l.percent));
    rail.set_muted(level.is_some_and(|l| l.muted));
    rail.invoke_refresh_controls();
}

fn bind_audio(panel: &Panel, send: impl Fn(Adjustment) + 'static) {
    let send = Rc::new(send);
    let absolute = send.clone();
    panel
        .global::<Rail>()
        .on_set_level(move |v| absolute(Adjustment::Set(v)));
    panel
        .global::<Rail>()
        .on_adjust(move |v| send(Adjustment::Step(v)));
}

fn audio(panel: &Panel, demo: bool) -> Option<Audio> {
    let weak = panel.as_weak();
    if demo {
        let mutator = std::cell::Cell::new(Level {
            percent: 40,
            muted: false,
        });
        show_volume(panel, Some(mutator.get()));
        bind_audio(panel, move |step| {
            if let Some(panel) = weak.upgrade() {
                let mut level = mutator.get();
                level.adjust(step);
                mutator.set(level);
                show_volume(&panel, Some(level));
            }
        });
        return None;
    }
    match Audio::start(move |state, stopped| {
        let level = state.as_ref().and_then(crate::audio::level);
        let _ = weak.upgrade_in_event_loop(move |p| {
            if stopped.load(std::sync::atomic::Ordering::Acquire) {
                return;
            }
            let rail = p.global::<Rail>();
            let (output, input) = crate::audio::routes(state.as_ref());
            rail.set_output_route(output);
            rail.set_input_route(input);
            show_volume(&p, level);
        });
    }) {
        Ok((service, adjust)) => {
            bind_audio(panel, adjust);
            Some(service)
        }
        Err(e) => {
            eprintln!("Audio unavailable: {e}");
            None
        }
    }
}

fn publish(panel: &Panel, readings: Readings) {
    let rail = panel.global::<Rail>();
    rail.on_details(move |metric, language, fahrenheit, _| {
        crate::hint::details(readings, metric, language, fahrenheit)
    });
    rail.set_sample(rail.get_sample().wrapping_add(1));
    rail.set_cpu(readings.cpu.map_or(-1, i32::from));
    rail.set_memory(readings.memory.map_or(-1, |m| i32::from(m.usage)));
    rail.set_battery(readings.battery.map_or(-1, |b| i32::from(b.level)));
    rail.set_charging(
        readings
            .battery
            .is_some_and(|b| b.status == Status::Charging),
    );
    rail.invoke_refresh_controls();
}

struct ActiveMonitor {
    _worker: Monitor,
    _active: std::sync::Arc<()>,
}

fn monitor(panel: &Panel, c: &Config, demo: bool) -> Option<ActiveMonitor> {
    let readings = if demo {
        let cpu = c.enabled(Widget::Cpu);
        Readings {
            cpu: cpu.then_some(24),
            frequency_khz: cpu.then_some(3_420_000),
            temperature_mc: cpu.then_some(54_000),
            memory: c.enabled(Widget::Memory).then_some(Memory {
                usage: 58,
                used_kib: 9_062_500,
                available_kib: 6_562_500,
            }),
            battery: c.enabled(Widget::Battery).then_some(Battery {
                level: 83,
                status: Status::Charging,
                health: Some(94),
                microwatts: Some(18_400_000),
                seconds: Some(1620),
            }),
        }
    } else {
        Readings::default()
    };
    publish(panel, readings);
    if demo || !c.has_metrics() {
        return None;
    }
    // A replacement may reuse this panel while a previous sample is queued.
    let active = std::sync::Arc::new(());
    let current = std::sync::Arc::downgrade(&active);
    Monitor::start(c, move |readings| {
        let current = current.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if current.upgrade().is_some() {
                crate::with_app(|app| {
                    let preview = &mut app.preview;
                    publish(&preview.panel, readings);
                    if readings.battery.is_none() {
                        preview.dismiss_hint(Module::Battery);
                    }
                    if let Some(hint) = &preview.hint {
                        hint.update(&preview.panel);
                    }
                    Ok(())
                });
            }
        });
    })
    .map(|worker| ActiveMonitor {
        _worker: worker,
        _active: active,
    })
    .map_err(|error| eprintln!("System readings unavailable: {error}"))
    .ok()
}

pub struct Preview {
    panel: Panel,
    backdrop: Option<PanelBackdrop>,
    dock: Option<crate::dock::Shelf>,
    clock: Option<Rc<Timer>>,
    _events: Option<ipc::Subscription>,
    _audio: Option<Audio>,
    monitor: Option<ActiveMonitor>,
    hint: Option<crate::hint::Hint>,
}

impl Drop for Preview {
    fn drop(&mut self) {
        let _ = self.panel.hide();
        if let Some(backdrop) = &self.backdrop {
            let _ = backdrop.hide();
        }
    }
}

impl Preview {
    fn dismiss_hint(&mut self, metric: Module) {
        if self.hint.as_ref().is_some_and(|h| h.metric == metric) {
            self.hint = None;
        }
    }

    pub fn close(&self) {
        let delay = self.panel.global::<crate::Theme>().get_exit_time();
        if delay == 0 {
            let _ = slint::quit_event_loop();
            return;
        }
        self.panel.set_closing(true);
        if let Some(dock) = &self.dock {
            dock.close();
        }
        // Allow one more frame before destroying the layer surfaces.
        Timer::single_shot(std::time::Duration::from_millis(delay as u64 + 16), || {
            let _ = slint::quit_event_loop();
        });
    }

    pub fn pins(&self, pins: &[String]) {
        if let Some(dock) = &self.dock {
            dock.pins(pins);
        }
    }
    pub fn panel(&self) -> &Panel {
        &self.panel
    }
    pub fn show(c: Config, demo: bool) -> Result<Self> {
        let output = slintlu::outputs()
            .into_iter()
            .find(|o| c.output.as_ref().is_none_or(|name| name == &o.name))
            .ok_or("Requested Wayland output unavailable")?;
        let panel = Panel::new()?;
        Self::place(&panel, &c, output.id)?;
        let mut preview = Self::configure(panel, c.clone(), demo, output.name)?;
        preview.update_backdrop(&c, output.id)?;
        Ok(preview)
    }

    fn backdrop_layer(edge: Edge, output: u32) -> LayerConfig {
        // Stay above the wallpaper but below application windows. The panel
        // alone owns the input region and reserves space for tiled windows.
        LayerConfig {
            namespace: "micarail-panel-backdrop".into(),
            output: Some(output),
            layer: slintlu::Layer::Bottom,
            anchors: if edge == Edge::Top {
                Anchors::TOP_EDGE
            } else {
                Anchors::BOTTOM_EDGE
            },
            exclusive_zone: slintlu::ExclusiveZone::Ignore,
            keyboard: KeyboardMode::None,
            click_through: true,
            background_blur: true,
            ..Default::default()
        }
    }

    fn blur_height(c: &Config) -> i32 {
        let reserved_gap = if c.reserve_space { c.window_gap } else { 0 };
        c.margin + c.height + (reserved_gap + c.panel_blur_extension).max(0)
    }

    fn update_backdrop(&mut self, c: &Config, output: u32) -> Result<()> {
        if c.panel_backdrop_opacity == 0 {
            if let Some(surface) = self.backdrop.take() {
                surface.hide()?;
            }
            return Ok(());
        }
        let surface = match &self.backdrop {
            Some(surface) => surface.clone_strong(),
            None => PanelBackdrop::new()?,
        };
        surface.set_thickness(Self::blur_height(c) as f32);
        let window = slintlu::window_for(surface.window()).ok_or("Missing panel backdrop")?;
        let layer = Self::backdrop_layer(c.edge, output);
        if window.role() != SurfaceRole::Layer(layer.clone()) {
            window.set_role(SurfaceRole::Layer(layer));
        }
        if self.backdrop.is_none() {
            surface.show()?;
            self.backdrop = Some(surface);
        }
        Ok(())
    }

    fn place(panel: &Panel, c: &Config, output_id: u32) -> Result<()> {
        let window = slintlu::window_for(panel.window()).ok_or("Expected a SlintLu surface")?;
        window.set_role(SurfaceRole::Layer(LayerConfig {
            namespace: "micarail-preview".into(),
            output: Some(output_id),
            anchors: if c.compact {
                Anchors {
                    top: c.edge == Edge::Top,
                    bottom: c.edge == Edge::Bottom,
                    ..Anchors::NONE
                }
            } else if c.edge == Edge::Top {
                Anchors::TOP_EDGE
            } else {
                Anchors::BOTTOM_EDGE
            },
            exclusive_zone: crate::popup::panel_zone(c),
            keyboard: KeyboardMode::None,
            margins: Margins {
                top: if c.edge == Edge::Top { c.margin } else { 0 },
                left: c.margin,
                right: c.margin,
                bottom: if c.edge == Edge::Bottom { c.margin } else { 0 },
            },
            ..Default::default()
        }));
        Ok(())
    }

    fn style(panel: &Panel, c: &Config) {
        let rail = panel.global::<Rail>();
        c.apply_colors(panel.global::<crate::Theme>());
        rail.set_plain(c.treatment == Treatment::Plain);
        rail.set_metric_labels(c.metric_labels);
        rail.set_fahrenheit(c.temperature_unit == crate::config::TemperatureUnit::Fahrenheit);
        rail.set_volume_label(c.volume_label as i32);
        rail.set_capsules(c.treatment == Treatment::Capsules);
        rail.set_islands(c.treatment == Treatment::Islands);
        rail.set_track(c.labels == Labels::Track);
        rail.set_tiles(c.treatment == Treatment::Tiles);
        rail.set_line(c.marker == Marker::Line);
        rail.set_ring(c.marker == Marker::Ring);
        rail.set_border(c.border);
        rail.set_alpha(c.panel_alpha() as f32 / 100.);
        panel
            .global::<crate::Theme>()
            .set_sheet_alpha(c.panel_alpha() as f32 / 100.);
        rail.set_size(c.font_size as f32);
        rail.set_family(c.font.clone().into());
        rail.set_bar_height(c.height as f32);
        rail.set_gap(c.gap as f32);
        rail.set_inset(c.padding as f32);
        rail.set_radius(c.radius as f32);
        panel.set_bottom(c.edge == Edge::Bottom);
        rail.set_motion(c.motion);
        rail.set_compact(c.compact);
        rail.set_focus_label(c.labels == Labels::Focus);
        rail.set_apps(c.labels == Labels::Apps);
        rail.set_dots(c.labels == Labels::Dots);
        rail.set_named(c.labels == Labels::Names);
        rail.set_show_date(c.show_date);
        rail.set_stacked(c.stacked_clock);
        rail.set_twelve(c.clock().twelve);
    }

    fn same_services(old: &Config, next: &Config) -> bool {
        old.hide_empty == next.hide_empty
            && old.dock == next.dock
            && old.output == next.output
            && [
                Widget::Clock,
                Widget::Workspaces,
                Widget::Application,
                Widget::Overview,
                Widget::Layout,
                Widget::Volume,
            ]
            .iter()
            .all(|w| old.enabled(*w) == next.enabled(*w))
    }

    pub fn apply(&mut self, old: &Config, next: &Config, demo: bool) -> Result<()> {
        self.hint = None;
        // Position changes keep the same widgets and their live service connections.
        if !Self::same_services(old, next) {
            *self = Self::show(next.clone(), demo)?;
            return Ok(());
        }
        if [Widget::Cpu, Widget::Memory, Widget::Battery]
            .into_iter()
            .any(|w| old.enabled(w) != next.enabled(w))
        {
            self.monitor = monitor(&self.panel, next, demo);
        }
        if old.left != next.left {
            self.panel.set_left_items(modules(&next.left));
        }
        if old.center != next.center {
            self.panel.set_center_items(modules(&next.center));
        }
        if old.right != next.right {
            self.panel.set_right_items(modules(&next.right));
        }
        let place = old.edge != next.edge
            || old.margin != next.margin
            || old.compact != next.compact
            || old.reserve_space != next.reserve_space
            || (next.reserve_space
                && (old.window_gap != next.window_gap || old.height != next.height));
        let backdrop = old.panel_backdrop_opacity != next.panel_backdrop_opacity
            || old.edge != next.edge
            || Self::blur_height(old) != Self::blur_height(next);
        if place || backdrop {
            let window = slintlu::window_for(self.panel.window()).ok_or("Missing panel surface")?;
            let SurfaceRole::Layer(layer) = window.role() else {
                return Err("Expected panel layer".into());
            };
            let output = layer.output.ok_or("Missing panel output")?;
            if backdrop {
                self.update_backdrop(next, output)?;
            }
            if place {
                Self::place(&self.panel, next, output)?;
            }
        }
        if let Some(dock) = &self.dock {
            dock.style(next)?;
        }
        Self::style(&self.panel, next);
        if old.clock() != next.clock()
            && let Some(timer) = &self.clock
        {
            tick(&self.panel, timer, next.clock());
        }
        Ok(())
    }

    fn configure(panel: Panel, c: Config, demo: bool, output: String) -> Result<Self> {
        Self::style(&panel, &c);
        let rail = panel.global::<Rail>();
        let dock = if c.dock {
            Some(crate::dock::Shelf::open(&panel, &c, demo)?)
        } else {
            None
        };
        rail.on_mode(|| crate::quick_theme(-1));
        rail.on_launcher(crate::toggle_launcher);
        rail.on_settings(crate::open_settings);
        rail.on_inspect(|metric, center| {
            crate::with_app(|app| {
                let config = app
                    .dialog
                    .as_ref()
                    .map_or(&app.prefs.config, |dialog| &dialog.draft);
                let preview = &mut app.preview;
                if metric != Module::Battery || preview.panel.global::<Rail>().get_battery() >= 0 {
                    preview.hint = Some(crate::hint::Hint::open(
                        &preview.panel,
                        config,
                        metric,
                        center,
                    )?);
                }
                Ok(())
            });
        });
        rail.on_dismiss_hint(|metric| {
            crate::with_app(|app| {
                app.preview.dismiss_hint(metric);
                Ok(())
            })
        });
        rail.on_controls(|module| {
            crate::toggle_controls(match module {
                Module::Cpu => Widget::Cpu,
                Module::Memory => Widget::Memory,
                Module::Battery => Widget::Battery,
                _ => Widget::Settings,
            })
        });
        rail.on_calendar(crate::toggle_calendar);
        rail.on_weather(|| crate::toggle_date(true));
        rail.set_badge(if c.enabled(Widget::Workspaces) {
            Module::Workspaces
        } else if c.enabled(Widget::Application) {
            Module::Application
        } else if c.enabled(Widget::Layout) {
            Module::Layout
        } else {
            Module::Overview
        });
        panel.set_left_items(modules(&c.left));
        panel.set_center_items(modules(&c.center));
        panel.set_right_items(modules(&c.right));
        let clock = c.enabled(Widget::Clock).then(|| {
            let timer = Rc::new(Timer::default());
            tick(&panel, &timer, c.clock());
            timer
        });
        let monitor = monitor(&panel, &c, demo);
        let volume_enabled = c.enabled(Widget::Volume);
        let mut events = None;
        if c.dock
            || [
                Widget::Workspaces,
                Widget::Application,
                Widget::Overview,
                Widget::Layout,
            ]
            .iter()
            .any(|w| c.enabled(*w))
        {
            rail.set_spaces(ModelRc::new(VecModel::default()));
            let weak = panel.as_weak();
            if demo {
                let state = std::cell::RefCell::new(Desktop::demo());
                update(&panel, Some(&state.borrow()), &c, true, &IconPaths::new());
                rail.on_activate(move |module, key| {
                    let mut d = state.borrow_mut();
                    match module {
                        Module::Workspaces => {
                            for space in &mut d.spaces {
                                space.active = space.id.to_string() == key.as_str();
                            }
                        }
                        Module::Layout => {
                            if let Some(l) = &mut d.layouts {
                                l.current_idx = 1 - l.current_idx;
                            }
                        }
                        Module::Overview => d.overview = !d.overview,
                        _ => return,
                    }
                    if let Some(panel) = weak.upgrade() {
                        update(&panel, Some(&d), &c, true, &IconPaths::new());
                    }
                });
            } else {
                rail.set_status("Connecting…".into());
                let actions = ipc::Actions::start()?;
                let connection = actions.clone();
                let previous = actions.clone();
                rail.on_previous_window(move || previous.previous_window());
                let dock_actions = actions.clone();
                let close = actions.clone();
                rail.on_dock_close(move |key| {
                    if let Ok(id) = key.parse() {
                        close.close_window(id);
                    }
                });
                rail.on_dock_focus(move |key| {
                    if let Ok(id) = key.parse() {
                        dock_actions.focus_window(id);
                    }
                });
                let focus = actions.clone();
                let view = weak.clone();
                rail.on_focus_window(move |key| {
                    let Some(panel) = view.upgrade() else { return };
                    let rail = panel.global::<Rail>();
                    if let Some(space) = rail.get_spaces().row_data(rail.get_current() as usize)
                        && space.windows.iter().any(|w| w.key == key)
                        && let Ok(id) = key.parse()
                    {
                        focus.focus_window(id);
                    }
                });
                let deadline = Timer::default();
                let view = weak.clone();
                rail.on_activate(move |module, key| match module {
                    Module::Workspaces => {
                        if let Ok(id) = key.parse() {
                            actions.focus(id);
                            // Fall back to the last compositor event if a target vanished or Niri rejected it.
                            let view = view.clone();
                            deadline.start(
                                TimerMode::SingleShot,
                                Duration::from_millis(250),
                                move || {
                                    if let Some(panel) = view.upgrade() {
                                        panel.global::<Rail>().set_pending(-1);
                                    }
                                },
                            );
                        }
                    }
                    Module::Application => {
                        let Some(panel) = view.upgrade() else { return };
                        let rail = panel.global::<Rail>();
                        if let Some(space) = rail.get_spaces().row_data(rail.get_current() as usize)
                            && space.key == key
                            && space.windows.row_count() > 1
                        {
                            let next = space
                                .windows
                                .iter()
                                .position(|w| w.current)
                                .map_or(0, |i| (i + 1) % space.windows.row_count());
                            if let Some(target) = space.windows.row_data(next) {
                                rail.invoke_focus_window(target.key);
                            }
                        }
                    }
                    Module::Layout => actions.next_layout(),
                    Module::Overview => actions.overview(),
                    _ => {}
                });
                let c = std::sync::Arc::new(c);
                let cache = crate::icons::Cache::default();
                let watch = if c.dock {
                    let screen = slintlu::outputs()
                        .into_iter()
                        .find(|o| o.name == output)
                        .ok_or("Dock output unavailable")?;
                    ipc::Watch::Dock {
                        width: screen.width as u32,
                        height: screen.height as u32,
                        hide_empty: c.hide_empty,
                    }
                } else if !c.enabled(Widget::Workspaces) && !c.enabled(Widget::Application) {
                    ipc::Watch::Status
                } else if c.hide_empty {
                    ipc::Watch::HideEmpty
                } else {
                    ipc::Watch::All
                };
                events = Some(ipc::subscribe(output, watch, move |event| {
                    let state = match event {
                        ipc::Update::Clearance(free) => {
                            let _ = weak.upgrade_in_event_loop(move |p| {
                                p.global::<Rail>().invoke_clearance(
                                    free.top as f32,
                                    free.bottom as f32,
                                    free.covered,
                                )
                            });
                            return;
                        }
                        ipc::Update::Focus { index, app } => {
                            let _ = weak.upgrade_in_event_loop(move |p| {
                                focus_changed(&p, index, app.as_deref())
                            });
                            return;
                        }
                        ipc::Update::Snapshot(d) => Some(d),
                        ipc::Update::Offline => {
                            connection.disconnect();
                            None
                        }
                    };
                    let icons = state
                        .as_ref()
                        .map(|d| cache.visible(d, &c.app_icons))
                        .unwrap_or_default();
                    let c = c.clone();
                    let _ = weak.upgrade_in_event_loop(move |p| {
                        update(&p, state.as_deref(), &c, false, &icons)
                    });
                }));
            }
        }
        if demo && !rail.get_online() {
            if let Some(first) = panel
                .get_left_items()
                .iter()
                .chain(panel.get_center_items().iter())
                .chain(panel.get_right_items().iter())
                .next()
            {
                rail.set_badge(first);
            }
            rail.set_status("Demo".into());
        }
        let sound = if volume_enabled {
            audio(&panel, demo)
        } else {
            None
        };
        panel.show()?;
        Ok(Self {
            panel,
            backdrop: None,
            dock,
            clock,
            monitor,
            hint: None,
            _events: events,
            _audio: sound,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MINIMAL;
    use slint::{
        LogicalSize, PlatformError, Rgb8Pixel,
        platform::{
            Platform, WindowAdapter, WindowEvent,
            software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        },
    };

    struct Offscreen(Rc<MinimalSoftwareWindow>);
    impl Platform for Offscreen {
        fn create_window_adapter(
            &self,
        ) -> std::result::Result<Rc<dyn WindowAdapter>, PlatformError> {
            Ok(self.0.clone())
        }
    }

    #[test]
    fn blur_tracks_reserved_space_and_the_compositor_gap() {
        let mut c = Config::parse(crate::config::DEFAULT).unwrap();
        c.height = 45;
        c.margin = 6;
        c.panel_blur_extension = 8;
        c.window_gap = 12;
        c.reserve_space = false;
        assert_eq!(Preview::blur_height(&c), 59);
        c.reserve_space = true;
        assert_eq!(Preview::blur_height(&c), 71);
        c.window_gap = -8;
        assert_eq!(Preview::blur_height(&c), 51);
        c.panel_blur_extension = 0;
        assert_eq!(Preview::blur_height(&c), 51);
    }

    #[test]
    fn backdrop_spans_the_selected_edge_without_reserving_space_or_input() {
        for (edge, anchors) in [
            (Edge::Top, Anchors::TOP_EDGE),
            (Edge::Bottom, Anchors::BOTTOM_EDGE),
        ] {
            let layer = Preview::backdrop_layer(edge, 42);
            assert_eq!(layer.output, Some(42));
            assert_eq!(layer.anchors, anchors);
            assert_eq!(layer.layer, slintlu::Layer::Bottom);
            assert_eq!(layer.exclusive_zone, slintlu::ExclusiveZone::Ignore);
            assert!(layer.background_blur);
            assert!(layer.click_through);
            assert_eq!(layer.keyboard, KeyboardMode::None);
        }
    }

    #[test]
    fn unknown_apps_use_window_glyphs_instead_of_initials() {
        assert_eq!(app_symbol("com.example.Codex"), "editor");
        assert_eq!(app_symbol("org.telegram.desktop"), "chat");
        assert_eq!(app_symbol("org.example.java-app"), "window");
        assert_eq!(app_symbol("org.example.音楽"), "window");
        assert_eq!(app_symbol(""), "window");
    }

    #[test]
    fn application_widget_works_without_a_workspace_strip() {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Offscreen(window))).unwrap();
        let mut c = Config::parse(MINIMAL).unwrap();
        c.center = vec![Widget::Application];
        c.right.clear();
        let demo = Preview::configure(Panel::new().unwrap(), c, true, "A".into()).unwrap();
        let rail = demo.panel.global::<Rail>();
        assert_eq!(rail.get_application_name(), "Browser");
        rail.invoke_activate(Module::Workspaces, "5".into());
        assert_eq!(rail.get_application_name(), "");
        assert!(demo.clock.is_none() && demo._audio.is_none());
    }

    #[test]
    fn spare_workspace_stays_put_and_overview_hides_both_focus_paths() {
        let _window = crate::popup::test_window();
        let panel = Panel::new().unwrap();
        let rail = panel.global::<Rail>();
        rail.set_spaces(ModelRc::new(VecModel::default()));
        let mut c = Config::parse(MINIMAL).unwrap();
        c.center.push(Widget::Application);
        c.hide_empty = true;
        let mut desktop = Desktop::demo();
        desktop.spaces[3].urgent = false;
        desktop.spaces[3].occupied = false;
        let refresh = |d: &Desktop| update(&panel, Some(d), &c, true, &IconPaths::new());
        let keys = || {
            rail.get_spaces()
                .iter()
                .map(|r| r.key.to_string())
                .collect::<Vec<_>>()
        };
        refresh(&desktop);
        assert_eq!(keys(), ["1", "2", "3", "5"]);
        for id in [5, 2] {
            desktop.apply(
                niri_ipc::Event::WorkspaceActivated { id, focused: true },
                "A",
            );
            refresh(&desktop);
            assert_eq!(keys(), ["1", "2", "3", "5"]);
            assert_eq!(
                rail.get_application_name(),
                if id == 5 { "" } else { "Browser" }
            );
        }
        desktop.overview = true;
        refresh(&desktop);
        assert_eq!(rail.get_application_name(), "");
        focus_changed(&panel, 0, Some("Editor"));
        assert_eq!(rail.get_application_name(), "");
        desktop.overview = false;
        refresh(&desktop);
        assert_eq!(rail.get_application_name(), "Browser");
        desktop.spaces[3].urgent = true;
        refresh(&desktop);
        assert_eq!(keys(), ["1", "2", "3", "4", "5"]);
    }

    #[test]
    fn demo_controls_isolate_audio_and_niri() {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Offscreen(window))).unwrap();
        let c = Config::parse(crate::config::DEFAULT).unwrap();
        let demo = Preview::configure(Panel::new().unwrap(), c, true, "A".into()).unwrap();
        assert!(demo._audio.is_none() && demo._events.is_none());
        let mut demo = demo;
        let mut next = Config::parse(crate::config::DEFAULT).unwrap();
        let before = next.clone();
        next.right.reverse();
        next.left.append(&mut next.center);
        next.labels = Labels::Names;
        let timer = demo.clock.clone().unwrap();
        demo.apply(&before, &next, true).unwrap();
        assert!(Rc::ptr_eq(&timer, demo.clock.as_ref().unwrap()));
        assert_eq!(demo.panel.get_center_items().row_count(), 0);
        let rail = demo.panel.global::<Rail>();
        assert_eq!(rail.get_status(), "Demo");
        assert!(rail.get_named());
        let item = rail.get_spaces().row_data(0).unwrap();
        assert_eq!(item.name, "Code");
        assert_eq!(item.number, "1");
        rail.invoke_adjust(1);
        assert_eq!(rail.get_volume(), 45);
        rail.invoke_set_level(77);
        assert_eq!(rail.get_volume(), 77);
        rail.invoke_adjust(0);
        assert!(rail.get_muted());
        rail.invoke_activate(Module::Overview, "".into());
        assert!(rail.get_in_overview());
        rail.invoke_activate(Module::Layout, "".into());
        assert_eq!(rail.get_layout_name(), "RU");
        rail.invoke_activate(Module::Workspaces, "3".into());
        assert!(rail.get_spaces().row_data(2).unwrap().active);
        rail.invoke_activate(Module::Workspaces, "1".into());
        let last = rail.get_spaces().row_count() - 1;
        rail.invoke_cycle(-1);
        assert!(rail.get_spaces().row_data(last).unwrap().active);
        rail.invoke_cycle(1);
        assert!(rail.get_named_active());
        assert_eq!(rail.get_current(), 0);
    }

    #[test]
    fn metric_changes_keep_audio_and_clock_and_clear_disabled_values() {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Offscreen(window))).unwrap();
        let initial = Config::parse(crate::config::DEFAULT).unwrap();
        let mut demo =
            Preview::configure(Panel::new().unwrap(), initial.clone(), true, "A".into()).unwrap();
        let clock = demo.clock.clone().unwrap();
        let rail = demo.panel.global::<Rail>();
        assert!(demo.monitor.is_none());
        assert_eq!(
            (rail.get_cpu(), rail.get_memory(), rail.get_battery()),
            (24, 58, 83)
        );
        rail.invoke_set_level(77);
        let mut next = initial.clone();
        next.right
            .retain(|w| !matches!(w, Widget::Cpu | Widget::Battery));
        next.metric_labels = false;
        demo.apply(&initial, &next, true).unwrap();
        let rail = demo.panel.global::<Rail>();
        assert_eq!(
            (rail.get_cpu(), rail.get_memory(), rail.get_battery()),
            (-1, 58, -1)
        );
        assert!(!rail.get_metric_labels());
        assert_eq!(rail.get_volume(), 77);
        assert!(Rc::ptr_eq(&clock, demo.clock.as_ref().unwrap()));
        let mut off = next.clone();
        off.right.retain(|w| *w != Widget::Memory);
        demo.apply(&next, &off, true).unwrap();
        assert!(demo.monitor.is_none());
        assert_eq!(demo.panel.global::<Rail>().get_memory(), -1);
    }

    #[test]
    fn workspace_press_and_wheel_do_not_wait_for_compositor_acknowledgement() {
        use slint::{LogicalPosition, platform::PointerEventButton};
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Offscreen(window.clone()))).unwrap();
        let mut c = Config::parse(MINIMAL).unwrap();
        c.right.clear();
        c.treatment = Treatment::Capsules;
        let demo = Preview::configure(Panel::new().unwrap(), c, true, "A".into()).unwrap();
        let rail = demo.panel.global::<Rail>();
        // Center the five cells without the font-dependent demo label shifting their hit areas.
        rail.set_badge(Module::Volume);
        // Do not feed focus back to the panel until the whole input burst is in flight.
        let requests = Rc::new(std::cell::RefCell::new(Vec::new()));
        let sent = requests.clone();
        rail.on_activate(move |m, k| {
            assert_eq!(m, Module::Workspaces);
            sent.borrow_mut().push(k.to_string());
        });
        window.set_size(LogicalSize::new(800., 40.));
        let position = LogicalPosition::new(445., 20.);
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        assert_eq!(*requests.borrow(), ["4"]);
        assert_eq!(rail.get_selected(), 3);
        assert_eq!(rail.get_current(), 1);
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        for _ in 0..2 {
            window.dispatch_event(WindowEvent::PointerScrolled {
                position,
                delta_x: 0.,
                delta_y: -15.,
            });
        }
        assert_eq!(*requests.borrow(), ["4", "5", "1"]);
        focus_changed(&demo.panel, 3, Some("older"));
        assert_eq!(rail.get_selected(), 0);
        focus_changed(&demo.panel, 0, Some("confirmed"));
        assert_eq!(rail.get_pending(), -1);
        assert_eq!(rail.get_current(), 0);
        assert_eq!(rail.get_application_name(), "confirmed");
        assert!(rail.get_spaces().row_data(0).unwrap().active);
        assert!(!rail.get_spaces().row_data(3).unwrap().active);
    }

    #[test]
    fn track_keeps_stations_centered_with_empty_outer_zones() {
        use slint::{LogicalPosition, platform::PointerEventButton};
        let window = crate::popup::test_window();
        let mut c = Config::parse(MINIMAL).unwrap();
        c.right.clear();
        c.treatment = Treatment::Islands;
        c.labels = Labels::Track;
        c.motion = false;
        let preview = Preview::configure(Panel::new().unwrap(), c, true, "A".into()).unwrap();
        let rail = preview.panel.global::<Rail>();
        // Keep the demo badge outside the only visible group across focus updates.
        rail.set_badge(Module::Volume);
        for (compact, width) in [(false, 800.), (true, 194.)] {
            rail.set_compact(compact);
            window.set_size(LogicalSize::new(width, 40.));
            for (offset, expected) in [(-67., 0), (67., 4), (0., 2)] {
                let position = LogicalPosition::new(width / 2. + offset, 20.);
                let button = PointerEventButton::Left;
                window.dispatch_event(WindowEvent::PointerPressed { position, button });
                window.dispatch_event(WindowEvent::PointerReleased { position, button });
                assert_eq!(rail.get_selected(), expected);
            }
        }
    }

    #[test]
    fn adjacent_clock_and_weather_keep_separate_targets() -> Result<()> {
        use slint::{LogicalPosition, platform::PointerEventButton};
        let window = crate::popup::test_window();
        let panel = Panel::new()?;
        let mut c = Config::parse(MINIMAL)?;
        c.motion = false;
        c.show_date = true;
        c.treatment = Treatment::Islands;
        c.height = 45;
        c.gap = 5;
        Preview::style(&panel, &c);
        panel.set_left_items(modules(&[Widget::Launcher, Widget::Clock, Widget::Weather]));
        let rail = panel.global::<Rail>();
        rail.set_time("22:08".into());
        rail.set_date("Ср, 23 дек".into());
        rail.set_temperature("18°C".into());
        let target = Rc::new(std::cell::Cell::new(None));
        let clock = target.clone();
        rail.on_calendar(move || clock.set(Some(Module::Clock)));
        let weather = target.clone();
        rail.on_weather(move || weather.set(Some(Module::Weather)));
        panel.show()?;
        window.set_size(LogicalSize::new(340., 45.));
        crate::design::render_variants("clock-weather", &window, (340, 45), |cfg| {
            cfg.apply_colors(panel.global::<crate::Theme>());
            panel.window().request_redraw();
        })?;
        let mut last_clock = None;
        for x in 0..340 {
            let position = LogicalPosition::new(x as f32, 22.);
            let button = PointerEventButton::Left;
            window.dispatch_event(WindowEvent::PointerPressed { position, button });
            window.dispatch_event(WindowEvent::PointerReleased { position, button });
            match target.take() {
                Some(Module::Clock) => last_clock = Some(x),
                Some(Module::Weather) => {
                    assert_eq!(x - last_clock.unwrap() - 1, c.gap);
                    return Ok(());
                }
                _ => {}
            }
        }
        panic!("weather target missing")
    }

    #[test]
    fn narrow_panel_keeps_the_first_zone_interactive() {
        use slint::{LogicalPosition, platform::PointerEventButton};
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Offscreen(window.clone()))).unwrap();
        let mut config = Config::parse(crate::config::DEFAULT).unwrap();
        config.motion = false;
        config.left = vec![Widget::Overview, Widget::Workspaces, Widget::Application];
        let demo = Preview::configure(Panel::new().unwrap(), config, true, "A".into()).unwrap();
        window.set_size(LogicalSize::new(320., 40.));
        let mut pixels = vec![Rgb8Pixel::default(); 320 * 40];
        window.request_redraw();
        window.draw_if_needed(|r| {
            r.render(&mut pixels, 320);
        });
        let position = LogicalPosition::new(24., 20.);
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        assert!(demo.panel.global::<Rail>().get_in_overview());
    }

    #[test]
    fn disabled_services_and_scaled_workspace_render() {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Offscreen(window.clone()))).unwrap();
        let mut c = Config::parse(MINIMAL).unwrap();
        c.center.clear();
        let clock = Preview::configure(Panel::new().unwrap(), c, false, "A".into()).unwrap();
        assert!(clock._events.is_none() && clock._audio.is_none());
        assert!(clock.clock.as_ref().unwrap().running());
        drop(clock);

        let mut c = Config::parse(MINIMAL).unwrap();
        c.motion = false;
        c.right.clear();
        let rail = Preview::configure(Panel::new().unwrap(), c, true, "A".into()).unwrap();
        assert!(rail.clock.is_none() && rail._events.is_none());
        for scale_factor in [1.0, 1.25, 1.5, 2.0] {
            window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor });
            window.set_size(LogicalSize::new(800.0, 40.0));
            let width = (800.0 * scale_factor) as usize;
            let height = (40.0 * scale_factor) as usize;
            let mut pixels = vec![Rgb8Pixel::default(); width * height];
            window.request_redraw();
            window.draw_if_needed(|r| {
                r.render(&mut pixels, width);
            });
            let active = pixels
                .iter()
                .filter(|p| p.r > 240 && p.g > 165 && p.b < 140)
                .count();
            assert!(
                active as f32 > 250.0 * scale_factor * scale_factor,
                "Missing accent at {scale_factor}x"
            );
        }
    }
}
