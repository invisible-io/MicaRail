mod about;
mod audio;
mod bluetooth;
mod calendar;
mod capture;
mod carousel;
mod clearance;
mod clock;
mod config;
mod controls;
mod design;
mod desktop;
mod devices;
mod dock;
mod editor;
mod events;
mod hint;
mod i18n;
mod icons;
mod ipc;
mod launcher;
mod lighting;
mod media;
mod metrics;
mod movie;
mod notices;
mod panel;
mod photo;
mod popup;
mod portal;
mod preferences;
mod proxy;
mod record;
mod routes;
mod secret;
mod session;
mod surface;
mod tray;
mod update_install;
mod updates;
mod wallpaper;
mod weather;
mod wifi;
mod wireless;

use config::{Config, Widget};
use editor::Dialog;
use panel::Preview;
use preferences::Preferences;
use signal_hook::{
    consts::{SIGHUP, SIGINT, SIGTERM, SIGUSR1, SIGUSR2},
    iterator::Signals,
};
use slintlu::{PlatformConfig, RendererKind, WaylandPlatform};
use std::{cell::RefCell, env, error::Error, path::PathBuf, thread};

slint::include_modules!();

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const VERSION_LINE: &str = concat!("MicaRail version: ", env!("CARGO_PKG_VERSION"), "\n");

static SIMULATION: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

#[derive(Default)]
struct Options {
    file: Option<PathBuf>,
    demo: bool,
    notifications: bool,
    session: bool,
    settings: bool,
    controls: bool,
}

impl Options {
    fn parse() -> Result<Self> {
        let mut args = env::args_os().skip(1);
        let mut options = Self::default();
        while let Some(arg) = args.next() {
            if arg == "--settings" && !options.controls {
                options.settings = true;
            } else if arg == "--controls" && !options.settings {
                options.controls = true;
            } else if arg == "--notifications" {
                options.notifications = true;
            } else if arg == "--demo" {
                options.demo = true;
            } else if arg == "--session" && options.file.is_none() {
                options.session = true;
            } else if arg == "--config" && !options.session && options.file.is_none() {
                options.file = Some(args.next().ok_or("Missing path after --config")?.into());
            } else {
                return Err(
                    "Usage: micarail [--demo | --notifications] [--settings | --controls] [--config FILE | --session] | micarail --lock | micarail --greeter".into(),
                );
            }
        }
        if options.notifications && options.demo {
            return Err("Notifications require a live session".into());
        }
        Ok(options)
    }
}

struct App {
    options: Options,
    prefs: Preferences,
    writes: preferences::Writes,
    notices: notices::Center,
    tray: tray::Host,
    events: events::Store,
    preview: Preview,
    dialog: Option<Dialog>,
    calendar: Option<calendar::Popup>,
    session_photo: Option<slint::Image>,
    gallery: wallpaper::Collection,
    weather: weather::State,
    launcher: Option<launcher::Popup>,
    controls: Option<controls::Popup>,
    theme_changed: bool,
    reload_generation: u64,
}

thread_local! {
    static CURRENT:RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app(action: impl FnOnce(&mut App) -> Result<()>) {
    CURRENT.with_borrow_mut(|current| {
        let Some(app) = current else { return };
        if let Err(e) = action(app) {
            eprintln!("MicaRail: {e}");
            if let Some(dialog) = &app.dialog {
                dialog.message(&e.to_string());
            }
        }
    });
}

impl App {
    fn recording(&self) -> bool {
        self.controls
            .as_ref()
            .is_some_and(controls::Popup::recording)
    }
}

fn can_reload(app: &App) -> Result<()> {
    if app.recording() {
        return Err("Stop recording before reloading.".into());
    }
    if app.dialog.is_some() {
        return Err("Close settings before reloading.".into());
    }
    if app.writes.busy() {
        return Err("Wait for the profile to finish saving".into());
    }
    Ok(())
}

fn reload(app: &mut App) -> Result<()> {
    can_reload(app)?;
    app.reload_generation = app.reload_generation.wrapping_add(1);
    let generation = app.reload_generation;
    let before = app.prefs.clone();
    let file = app.options.file.clone();
    thread::Builder::new()
        .name("profile-reload".into())
        .spawn(move || {
            let loaded = Preferences::load(file.as_deref()).map_err(|e| e.to_string());
            let _ = slint::invoke_from_event_loop(move || {
                with_app(|app| {
                    if app.reload_generation != generation {
                        return Ok(());
                    }
                    can_reload(app)?;
                    if app.prefs != before {
                        return Err("Profile changed during reload. Retry.".into());
                    }
                    match loaded {
                        Ok(prefs) => apply_profile(app, prefs),
                        Err(reason) => app.notices.message("Reload failed", &reason),
                    }
                })
            });
        })?;
    Ok(())
}

fn apply_profile(app: &mut App, prefs: Preferences) -> Result<()> {
    app.preview = Preview::show(prefs.config.clone(), app.options.demo)?;
    app.calendar = None;
    app.controls = None;
    app.launcher = None;
    app.theme_changed = false;
    app.notices.style(&prefs.config)?;
    app.prefs = prefs;
    wallpaper::restore(app)?;
    app.weather.clear();
    weather::refresh(app)
}

fn toggle_launcher(favorites: bool) {
    with_app(|app| {
        if app.recording() {
            return Ok(());
        }
        if app.dialog.is_some() || app.launcher.take().is_some() {
            return Ok(());
        }
        app.calendar = None;
        app.controls = None;
        let origin = if favorites {
            Widget::Favorites
        } else {
            Widget::Launcher
        };
        app.launcher = Some(launcher::Popup::open(
            &app.prefs.config,
            origin,
            app.options.file.is_some(),
        )?);
        Ok(())
    });
}

fn toggle_controls(origin: Widget) {
    with_app(|app| {
        if app.recording() {
            return Ok(());
        }
        app.calendar = None;
        app.launcher = None;
        if app.controls.take().is_none() && app.dialog.is_none() {
            app.controls = Some(controls::Popup::open(
                &app.prefs.config,
                app.preview.panel(),
                origin,
                app.options.demo,
            )?);
            if let Some(controls) = &app.controls {
                app.notices.bind(&controls.window);
                app.tray.bind(&controls.window);
            }
        }
        Ok(())
    });
}

fn quick_theme(index: i32) {
    with_app(|app| {
        if let Some(dialog) = &mut app.dialog {
            if dialog.saving() {
                return Ok(());
            }
            let mut next = dialog.draft.clone();
            next.light = !next.light;
            app.preview.apply(&dialog.draft, &next, app.options.demo)?;
            dialog.draft = next;
            dialog.refresh();
            return Ok(());
        }
        app.calendar = None;
        let mut next = app.prefs.config.clone();
        if index < 0 {
            next.light = !next.light;
        } else if let Some(palette) = design::Palette::ALL.get(index as usize) {
            next.palette = *palette;
        }
        app.preview
            .apply(&app.prefs.config, &next, app.options.demo)?;
        if let Some(controls) = &app.controls {
            controls.style(&next);
        }
        app.notices.style(&next)?;
        app.prefs.config = next;
        app.theme_changed = true;
        Ok(())
    });
}

fn toggle_calendar() {
    toggle_date(false);
}

fn toggle_date(weather: bool) {
    with_app(|app| {
        if app.recording() {
            return Ok(());
        }
        app.controls = None;
        app.launcher = None;
        if app.calendar.take().is_none() && app.dialog.is_none() {
            app.calendar = Some(calendar::Popup::open(
                &app.prefs.config,
                weather,
                &app.weather,
                app.options.file.clone(),
                app.session_photo.clone(),
            )?);
            if let Some(calendar) = &app.calendar {
                app.events.bind(&calendar.window);
            }
        }
        Ok(())
    });
}

fn open_settings() {
    with_app(|app| {
        if app.recording() {
            return Ok(());
        }
        app.calendar = None;
        app.controls = None;
        app.launcher = None;
        if app.dialog.is_none() {
            let mut dialog = Dialog::open(
                &app.prefs.config,
                app.options.file.is_some(),
                app.notices.status(),
            )?;
            // Seed the draft once. A queued write must never overwrite later edits.
            if let Some(unit) = app.weather.pending_unit {
                dialog.draft.temperature_unit = unit;
                dialog.refresh();
                app.weather.panel(app.preview.panel(), unit);
            }
            app.dialog = Some(dialog);
        }
        Ok(())
    });
}

fn edit(change: impl FnOnce(&mut Config)) {
    with_app(|app| {
        let Some(dialog) = &mut app.dialog else {
            return Ok(());
        };
        if dialog.saving() {
            return Ok(());
        }
        let mut next = dialog.draft.clone();
        change(&mut next);
        next.validate()?;
        if dialog.draft != next {
            app.preview.apply(&dialog.draft, &next, app.options.demo)?;
            dialog.draft = next;
        }
        dialog.refresh();
        app.weather
            .panel(app.preview.panel(), dialog.draft.temperature_unit);
        Ok(())
    });
}

fn finish(save: bool) {
    with_app(|app| {
        let Some(dialog) = &app.dialog else {
            return Ok(());
        };
        if dialog.saving() {
            return Ok(());
        }
        if dialog.draft != app.prefs.config
            || !dialog.passwords.is_empty()
            || (save && app.theme_changed)
        {
            if save {
                if app.writes.busy() {
                    return Err("Profile is saving. Please retry.".into());
                }
                let draft = dialog.draft.clone();
                let passwords = dialog.passwords.clone();
                app.writes.submit(
                    &app.prefs,
                    move |prefs, file| proxy::Proxies::save(prefs, file, draft, passwords),
                    |app, saved| {
                        let Some(dialog) = &app.dialog else {
                            return Ok(());
                        };
                        dialog.set_saving(false);
                        if !saved {
                            return Err("Could not save. Check the profile and reload.".into());
                        }
                        let proxies = app.prefs.config.proxies.clone();
                        app.prefs.config = dialog.draft.clone();
                        app.prefs.config.proxies = proxies;
                        app.theme_changed = false;
                        close_editor(app)
                    },
                )?;
                dialog.set_saving(true);
                return Ok(());
            } else {
                app.preview
                    .apply(&dialog.draft, &app.prefs.config, app.options.demo)?;
            }
        }
        close_editor(app)
    });
}

fn close_editor(app: &mut App) -> Result<()> {
    app.weather
        .panel(app.preview.panel(), app.prefs.config.temperature_unit);
    app.notices.style(&app.prefs.config)?;
    app.dialog = None;
    Ok(())
}

fn main() -> Result<()> {
    if env::args_os()
        .skip(1)
        .eq([std::ffi::OsStr::new("--version")])
    {
        print!("{VERSION_LINE}");
        return Ok(());
    }
    if env::args_os()
        .skip(1)
        .eq([std::ffi::OsStr::new("--greeter")])
    {
        return secret::greeter::run();
    }
    if env::args_os().skip(1).eq([std::ffi::OsStr::new("--lock")]) {
        return session::lock_screen();
    }
    let secure = env::args_os()
        .skip(1)
        .eq([std::ffi::OsStr::new("--secure-input")]);
    let channel = secure.then(secret::prepare).transpose()?;
    let mut options = if secure {
        Options::default()
    } else {
        Options::parse()?
    };
    let _ = SIMULATION.set(options.demo);
    let platform = WaylandPlatform::new(PlatformConfig {
        renderer: RendererKind::Software,
        backend: slintlu::Backend::Wayland,
    })?;
    if !platform.supports_layer_shell() {
        return Err("Wayland compositor lacks wlr-layer-shell".into());
    }
    slint::platform::set_platform(Box::new(platform))?;
    if let Some(socket) = channel {
        return secret::prompt(socket);
    }
    let mut signals = Signals::new([SIGINT, SIGTERM, SIGHUP, SIGUSR1, SIGUSR2])?;
    if options.file.is_none() && !options.session {
        options.file = Some(preferences::default_profile()?);
    }
    let (prefs, problem) = match Preferences::load(options.file.as_deref()) {
        Ok(prefs) => (prefs, None),
        Err(e) => {
            eprintln!("MicaRail: {e}");
            let mut fallback = Preferences::load(None)?;
            fallback.config.proxies.blocked = true;
            (fallback, Some(e.to_string()))
        }
    };
    let preview = Preview::show(prefs.config.clone(), options.demo)?;
    let mut notices = notices::Center::start(&prefs.config, !options.demo, options.notifications)?;
    if let Some(message) = problem {
        notices.message("Configuration error", &message)?;
    }
    let dialog = if options.settings {
        Some(Dialog::open(
            &prefs.config,
            options.file.is_some(),
            notices.status(),
        )?)
    } else {
        None
    };
    let controls = if options.controls {
        Some(controls::Popup::open(
            &prefs.config,
            preview.panel(),
            Widget::Settings,
            options.demo,
        )?)
    } else {
        None
    };
    let mut tray = tray::Host::start(!options.demo);
    if let Some(popup) = &controls {
        tray.bind(&popup.window);
        notices.bind(&popup.window);
    }
    CURRENT.set(Some(App {
        tray,
        notices,
        events: events::Store::start(options.file.clone())?,
        writes: preferences::Writes::start(options.file.clone())?,
        options,
        prefs,
        preview,
        dialog,
        calendar: None,
        session_photo: None,
        gallery: wallpaper::Collection::default(),
        weather: weather::State::default(),
        launcher: None,
        controls,
        theme_changed: false,
        reload_generation: 0,
    }));
    launcher::start_catalog()?;
    with_app(wallpaper::restore);
    with_app(weather::refresh);
    let forecast_timer = slint::Timer::default();
    forecast_timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_secs(1800),
        || with_app(weather::periodic),
    );
    eprintln!(
        "MicaRail preview (PID {}). SIGUSR1 opens settings, SIGUSR2 toggles applications, SIGHUP reloads, Ctrl+C closes.",
        std::process::id()
    );
    let handle = signals.handle();

    let listener = thread::spawn(move || {
        for signal in signals.forever() {
            if signal == SIGINT || signal == SIGTERM {
                let _ = slint::invoke_from_event_loop(|| {
                    with_app(|app| {
                        app.preview.close();
                        Ok(())
                    })
                });
                break;
            }
            if slint::invoke_from_event_loop(move || match signal {
                SIGUSR1 => open_settings(),
                SIGUSR2 => toggle_launcher(false),
                SIGHUP => with_app(reload),
                _ => (),
            })
            .is_err()
            {
                break;
            }
        }
    });
    let result = slint::run_event_loop_until_quit();
    handle.close();
    let _ = listener.join();
    CURRENT.set(None);
    routes::shutdown();
    Ok(result?)
}
