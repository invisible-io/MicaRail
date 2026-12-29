use crate::{
    Controls, Panel, Rail, Recording, Result,
    movie::{self, Movie},
    portal,
};
use slint::{ComponentHandle, Image};
use std::{
    cell::RefCell,
    path::PathBuf,
    process::{Command, Stdio},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

fn supported() -> Result<portal::Support> {
    let tools = Command::new("gst-inspect-1.0").output()?;
    let elements = String::from_utf8_lossy(&tools.stdout);
    if !["pipewiresrc", "videoconvert", "y4menc", "fdsink"]
        .iter()
        .all(|e| elements.contains(&format!(" {e}:")))
        || !Command::new("gst-launch-1.0")
            .arg("--version")
            .output()?
            .status
            .success()
        || !String::from_utf8_lossy(
            &Command::new("ffmpeg")
                .args(["-hide_banner", "-encoders"])
                .output()?
                .stdout,
        )
        .contains(" libx264 ")
    {
        return Err("Missing video tools".into());
    }
    portal::support()
}

struct Job {
    start: mpsc::Sender<[f32; 4]>,
    stop: Arc<AtomicBool>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

fn run(
    target: &slint::Weak<Controls>,
    window: bool,
    cursor: bool,
    folder: PathBuf,
    rx: mpsc::Receiver<[f32; 4]>,
    stop: &AtomicBool,
) -> Result<String> {
    let portal::Stream {
        bus: _connection,
        node,
        fd,
    } = portal::select(window, cursor)?;
    let mut pipeline = Command::new("gst-launch-1.0");
    pipeline.stdin(Stdio::from(fd)).args([
        "-q",
        "pipewiresrc",
        "fd=0",
        &format!("path={node}"),
        "keepalive-time=150",
        "always-copy=true",
    ]);
    let mut prepared = false;
    let mut start = None;
    let mut clip = None;
    let result = movie::stream(
        pipeline,
        |size, frame| {
            if !prepared {
                let pixels = size.preview(frame);
                target.upgrade_in_event_loop(move |ui| {
                    let view = ui.global::<Recording>();
                    view.set_preview(Image::from_rgb8(pixels));
                    view.set_selecting(false);
                    if ui.show().is_err() {
                        view.invoke_stop();
                    }
                })?;
                prepared = true;
            }
            if let Ok(region) = rx.try_recv() {
                start = Some((Instant::now(), region));
            }
            if clip.is_none()
                && let Some((when, region)) = start
                && when.elapsed() >= Duration::from_millis(450)
            {
                clip = Some(Movie::create(&folder, size, region)?);
            }
            if let Some(clip) = &mut clip {
                clip.write(frame)?;
            }
            Ok(true)
        },
        || stop.load(Ordering::Acquire),
    );
    if let Some(clip) = clip {
        let path = clip.finish()?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        return Ok(if result.is_ok() {
            format!("Saved {name}")
        } else {
            format!("Stream ended early. Saved {name}")
        });
    }
    result?;
    Ok("Cancelled".into())
}

// Unmap excluded surfaces so the invisible panel and edge sensor cannot intercept clicks.
pub fn exclude(surface: &impl ComponentHandle, hidden: bool) {
    if surface.window().is_visible() == hidden {
        let result = if hidden {
            surface.hide()
        } else {
            surface.show()
        };
        if let Err(e) = result {
            eprintln!("Cannot change capture layer visibility: {e}");
        }
    }
}

fn restore(ui: &Controls, panel: &slint::Weak<Panel>, role: &slintlu::SurfaceRole) {
    if let Some(panel) = panel.upgrade() {
        exclude(&panel, false);
        panel.global::<Rail>().invoke_hide_dock(false);
    }
    if let Some(adapter) = slintlu::window_for(ui.window()) {
        adapter.set_role(role.clone());
    }
    let view = ui.global::<Recording>();
    view.set_active(false);
    view.set_selecting(false);
    view.set_preview(Image::default());
}

pub fn bind(ui: &Controls, panel: &Panel, dock: bool, demo: bool) -> Result<()> {
    let view = ui.global::<Recording>();
    view.set_has_dock(dock);
    if demo {
        view.set_status("Recording is disabled in demo mode".into());
        return Ok(());
    }
    let target = ui.as_weak();
    view.on_detect(move || {
        let weak = target.clone();
        let check = std::thread::Builder::new().name("video-tools".into()).spawn(move || {
            let support = supported().unwrap_or_default();
            let _ = weak.upgrade_in_event_loop(move |ui| {
                let view = ui.global::<Recording>();
                view.set_screen(support.screen);
                view.set_window(support.window);
                view.set_can_cursor(support.cursor);
                if !support.screen && support.window {
                    view.set_mode(1);
                } else if !support.window && view.get_mode() == 1 {
                    view.set_mode(0);
                }
                let message = if support.screen || support.window {
                    ""
                } else {
                    "Recording needs the ScreenCast portal, GStreamer PipeWire and FFmpeg with libx264"
                };
                view.set_status(message.into());
            });
        });
        if check.is_err() && let Some(ui) = target.upgrade() {
            ui.global::<Recording>().set_status("Could not check recording support".into());
        }
    });
    let job = Rc::new(RefCell::new(None::<Job>));
    let current = job.clone();
    view.on_stop(move || {
        current.borrow_mut().take();
    });
    let target = ui.as_weak();
    let role = slintlu::window_for(ui.window())
        .ok_or("Missing controls layer")?
        .role();
    let mut strip = role.clone();
    if let slintlu::SurfaceRole::Layer(layer) = &mut strip {
        layer.anchors = slintlu::Anchors {
            top: true,
            ..Default::default()
        };
        layer.margins = Default::default();
        layer.layer = slintlu::Layer::Overlay;
        layer.exclusive_zone = slintlu::ExclusiveZone::Ignore;
        layer.keyboard = slintlu::KeyboardMode::None;
    }
    let current = job.clone();
    view.on_record(move |left, top, right, bottom| {
        let Some(ui) = target.upgrade() else { return };
        if let Some(job) = current.borrow().as_ref()
            && let Some(adapter) = slintlu::window_for(ui.window())
            && job.start.send([left, top, right, bottom]).is_ok()
        {
            adapter.set_role(strip.clone());
            ui.global::<Recording>().set_active(true);
        }
    });
    let target = ui.as_weak();
    let parent = panel.as_weak();
    view.on_prepare(move |folder| {
        let Some(ui) = target.upgrade() else { return };
        let view = ui.global::<Recording>();
        let folder = PathBuf::from(folder.as_str());
        if !folder.is_absolute() || !folder.is_dir() {
            view.set_status("Choose an existing folder".into());
            return;
        }
        if job.borrow().is_some() || ui.hide().is_err() {
            return;
        }
        let window = view.get_mode() == 1;
        let cursor = view.get_can_cursor() && view.get_cursor();
        if !window && let Some(panel) = parent.upgrade() {
            exclude(&panel, !view.get_include_panel());
            panel
                .global::<Rail>()
                .invoke_hide_dock(!view.get_include_dock());
        }
        view.set_selecting(true);
        view.set_status("".into());
        let (start, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        *job.borrow_mut() = Some(Job {
            start,
            stop: stop.clone(),
        });
        let target = target.clone();
        let owner = parent.clone();
        let original = role.clone();
        if std::thread::Builder::new()
            .name("video-capture".into())
            .spawn(move || {
                let message = run(&target, window, cursor, folder, rx, &stop)
                    .unwrap_or_else(|e| format!("Capture ended. {e}"));
                let _ = target.upgrade_in_event_loop(move |ui| {
                    let view = ui.global::<Recording>();
                    view.invoke_stop();
                    restore(&ui, &owner, &original);
                    view.set_status(message.into());
                    if ui.show().is_err() {
                        eprintln!("Could not restore capture controls");
                    }
                });
            })
            .is_err()
        {
            job.borrow_mut().take();
            restore(&ui, &parent, &role);
            view.set_status("Could not start recording".into());
            let _ = ui.show();
        }
    });
    Ok(())
}

#[test]
#[ignore = "checks desktop portal and local codecs"]
fn local_recording_tools() {
    let caps = supported().unwrap();
    assert!(caps.screen || caps.window);
}

#[test]
fn preview_requires_an_explicit_area_and_escape_cancels() {
    use slint::{
        LogicalPosition, LogicalSize,
        platform::{Key, PointerEventButton, WindowEvent},
    };
    let window = crate::popup::test_window();
    let ui = Controls::new().unwrap();
    let view = ui.global::<Recording>();
    ui.set_video_open(true);
    view.set_screen(true);
    view.set_mode(2);
    view.set_preview(Image::from_rgb8(slint::SharedPixelBuffer::new(360, 240)));
    let crop = Rc::new(RefCell::new(None));
    let out = crop.clone();
    view.on_record(move |l, t, r, b| *out.borrow_mut() = Some([l, t, r, b]));
    let cancelled = Rc::new(std::cell::Cell::new(false));
    let stopped = cancelled.clone();
    view.on_stop(move || stopped.set(true));
    ui.show().unwrap();
    window.set_size(LogicalSize::new(400., 460.));
    let drag = |x, y, u, v| {
        let button = PointerEventButton::Left;
        let position = LogicalPosition::new(x, y);
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        let position = LogicalPosition::new(u, v);
        window.dispatch_event(WindowEvent::PointerMoved { position });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    drag(200., 420., 200., 420.);
    assert!(crop.borrow().is_none());
    drag(290., 240., 110., 120.);
    drag(200., 420., 200., 420.);
    assert_eq!(*crop.borrow(), Some([0.25, 0.25, 0.75, 0.75]));
    window.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Escape.into(),
    });
    assert!(cancelled.get());
    assert!(ui.get_video_open());
}

#[test]
fn recording_options_follow_keyboard_focus() -> Result<()> {
    use slint::{
        LogicalPosition, LogicalSize,
        platform::{Key, PointerEventButton, WindowEvent},
    };
    let window = crate::popup::test_window();
    let ui = Controls::new()?;
    let view = ui.global::<Recording>();
    ui.set_video_open(true);
    view.set_screen(true);
    view.set_can_cursor(true);
    ui.show()?;
    window.set_size(LogicalSize::new(400., 460.));
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    let position = LogicalPosition::new(340., 140.);
    let button = PointerEventButton::Left;
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    assert!(view.get_cursor());
    let key = |text| window.dispatch_event(WindowEvent::KeyPressed { text });
    key(" ".into());
    assert!(!view.get_cursor());
    key(Key::Tab.into());
    key(Key::Return.into());
    assert!(!view.get_include_panel());
    assert!(!view.get_cursor());
    Ok(())
}
