mod config;
mod desktop;
mod ipc;
mod panel;

use config::Config;
use panel::Preview;
use signal_hook::{
    consts::{SIGHUP, SIGINT, SIGTERM},
    iterator::Signals,
};
use slintlu::{PlatformConfig, RendererKind, WaylandPlatform};
use std::{cell::RefCell, env, error::Error, fs, path::PathBuf, thread};

slint::include_modules!();

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Default)]
struct Options {
    file: Option<PathBuf>,
    demo: bool,
}

impl Options {
    fn parse() -> Result<Self> {
        let mut args = env::args_os().skip(1);
        let mut options = Self::default();
        while let Some(arg) = args.next() {
            if arg == "--demo" {
                options.demo = true;
            } else if arg == "--config" && options.file.is_none() {
                options.file = Some(args.next().ok_or("Missing path after --config")?.into());
            } else {
                return Err("Usage: micarail [--demo] [--config FILE]".into());
            }
        }
        Ok(options)
    }

    fn load(&self) -> Result<Config> {
        let text = match &self.file {
            Some(path) => fs::read_to_string(path)?,
            None => config::DEFAULT.to_owned(),
        };
        Ok(Config::parse(&text)?)
    }
}

thread_local! {
    static CURRENT:RefCell<Option<Preview>> = const { RefCell::new(None) };
}

fn reload(options: &Options) -> Result<()> {
    let next = Preview::show(options.load()?, options.demo)?;
    CURRENT.set(Some(next));
    Ok(())
}

fn main() -> Result<()> {
    let options = Options::parse()?;
    let platform = WaylandPlatform::new(PlatformConfig {
        renderer: RendererKind::Software,
    })?;
    if !platform.supports_layer_shell() {
        return Err("Wayland compositor lacks wlr-layer-shell".into());
    }
    slint::platform::set_platform(Box::new(platform))?;
    let mut signals = Signals::new([SIGINT, SIGTERM, SIGHUP])?;
    reload(&options)?;
    eprintln!(
        "MicaRail preview (PID {}). SIGHUP reloads, Ctrl+C closes.",
        std::process::id()
    );
    let handle = signals.handle();
    let options = std::sync::Arc::new(options);
    let listener = thread::spawn(move || {
        for signal in signals.forever() {
            if signal != SIGHUP {
                let _ = slint::quit_event_loop();
                break;
            }
            let options = options.clone();
            if slint::invoke_from_event_loop(move || {
                if let Err(e) = reload(&options) {
                    eprintln!("Keeping previous configuration: {e}");
                }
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
    Ok(result?)
}
