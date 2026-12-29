//! Dedicated greetd client. Only the daemon starts the fixed session command.
use super::{Secret, protect};
use crate::{Config, Greeter, Result, Theme};
use serde::{Deserialize, Serialize};
use slint::ComponentHandle;
use std::{
    cell::RefCell,
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    rc::Rc,
    sync::mpsc,
    time::Duration,
};

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Request<'a> {
    CreateSession {
        username: &'a str,
    },
    PostAuthMessageResponse {
        response: Option<&'a str>,
    },
    StartSession {
        cmd: [&'a str; 1],
        env: [&'a str; 1],
    },
    CancelSession,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Visible,
    Secret,
    Info,
    Error,
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Reply {
    Success,
    Error,
    AuthMessage {
        auth_message_type: Kind,
        auth_message: String,
    },
}

fn exchange(socket: &mut UnixStream, request: Request<'_>) -> io::Result<Reply> {
    // At most six JSON bytes per input byte plus the envelope. Avoid
    // reallocating and leaving old response buffers in the allocator.
    let mut frame = Vec::with_capacity(super::CAPACITY * 6 + 128);
    serde_json::to_writer(&mut frame, &request)?;
    let written = socket
        .write_all(&(frame.len() as u32).to_ne_bytes())
        .and_then(|()| socket.write_all(&frame));
    // SAFETY: frame owns this initialized range and is not borrowed during erasure.
    unsafe {
        libc::explicit_bzero(frame.as_mut_ptr().cast(), frame.len());
    }
    written?;
    let mut header = [0; 4];
    socket.read_exact(&mut header)?;
    let len = u32::from_ne_bytes(header) as usize;
    if len > 65536 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut data = vec![0; len];
    socket.read_exact(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}

fn advance(socket: &mut UnixStream, request: Request<'_>) -> io::Result<Reply> {
    let cancel = matches!(request, Request::CancelSession);
    let response = exchange(socket, request)?;
    if cancel {
        return match response {
            Reply::Success => Ok(Reply::Error),
            _ => Err(io::ErrorKind::InvalidData.into()),
        };
    }
    match response {
        Reply::Success => match exchange(
            socket,
            Request::StartSession {
                cmd: ["niri-session"],
                env: ["XDG_SESSION_TYPE=wayland"],
            },
        )? {
            Reply::Success => Ok(Reply::Success),
            _ => Err(io::Error::other("Session start refused")),
        },
        Reply::Error => advance(socket, Request::CancelSession),
        message => Ok(message),
    }
}

enum Action {
    Name(Secret),
    Answer(Secret),
    Ack,
    Cancel,
}
impl Action {
    fn request(&self) -> Request<'_> {
        match self {
            Self::Name(s) => Request::CreateSession { username: s.text() },
            Self::Answer(s) => Request::PostAuthMessageResponse {
                response: Some(s.text()),
            },
            Self::Ack => Request::PostAuthMessageResponse { response: None },
            Self::Cancel => Request::CancelSession,
        }
    }
}

fn update(ui: &Greeter, field: &Secret, masked: bool) {
    ui.set_full(field.full);
    ui.set_display(if masked {
        "•".repeat(field.text().chars().count()).into()
    } else {
        field.text().into()
    });
}

pub fn run() -> Result<()> {
    protect()?;
    let mut socket = UnixStream::connect(
        std::env::var_os("GREETD_SOCK").ok_or("Requires a dedicated greetd session")?,
    )?;
    if super::peer(&socket)?.uid != 0 {
        return Err("Expected a system greetd socket".into());
    }
    socket.set_read_timeout(Some(Duration::from_secs(60)))?;
    socket.set_write_timeout(Some(Duration::from_secs(5)))?;
    let platform = slintlu::WaylandPlatform::new(slintlu::PlatformConfig {
        renderer: slintlu::RendererKind::Software,
        backend: slintlu::Backend::Wayland,
    })?;
    slint::platform::set_platform(Box::new(platform))?;
    let ui = Greeter::new()?;
    colors(&ui)?;
    let field = Rc::new(RefCell::new(Secret::new()?));
    let (tx, rx) = mpsc::sync_channel::<Action>(1);
    let weak = ui.as_weak();
    let worker = std::thread::Builder::new()
        .name("greetd".into())
        .spawn(move || {
            while let Ok(action) = rx.recv() {
                let cancelled = matches!(action, Action::Cancel);
                let result = advance(&mut socket, action.request());
                drop(action);
                let stop = matches!(result, Err(_) | Ok(Reply::Success));
                if weak
                    .upgrade_in_event_loop(move |ui| {
                        ui.set_pending(false);
                        ui.set_notice("".into());
                        match result {
                            Ok(Reply::Success) | Err(_) => {
                                let _ = slint::quit_event_loop();
                            }
                            Ok(Reply::Error) => {
                                ui.set_challenge(false);
                                ui.set_information(false);
                                ui.set_prompt("Username".into());
                                ui.set_masked(false);
                                if !cancelled {
                                    ui.set_notice("Sign-in failed. Try again.".into());
                                }
                            }
                            Ok(Reply::AuthMessage {
                                auth_message_type: kind,
                                auth_message,
                            }) => {
                                ui.set_challenge(true);
                                ui.set_information(matches!(kind, Kind::Info | Kind::Error));
                                ui.set_masked(matches!(kind, Kind::Secret));
                                ui.set_prompt(auth_message.into());
                            }
                        }
                    })
                    .is_err()
                    || stop
                {
                    break;
                }
            }
        })?;
    let input = field.clone();
    let weak = ui.as_weak();
    ui.on_input(move |text| {
        if let Some(ui) = weak.upgrade() {
            let mut f = input.borrow_mut();
            f.push(&text);
            update(&ui, &f, ui.get_masked());
        }
    });
    let edit = field.clone();
    let weak = ui.as_weak();
    ui.on_erase(move || {
        if let Some(ui) = weak.upgrade() {
            let mut f = edit.borrow_mut();
            f.erase();
            update(&ui, &f, ui.get_masked());
        }
    });
    let weak = ui.as_weak();
    ui.on_submit(move |accept| {
        if let Some(ui) = weak.upgrade() {
            if ui.get_pending() {
                return;
            }
            let Ok(next) = Secret::new() else {
                ui.set_notice("Secure input unavailable".into());
                return;
            };
            let entry = field.replace(next);
            ui.set_display("".into());
            ui.set_full(false);
            let action = if !accept {
                if !ui.get_challenge() {
                    return;
                }
                Action::Cancel
            } else if !ui.get_challenge() {
                Action::Name(entry)
            } else if ui.get_information() {
                Action::Ack
            } else {
                Action::Answer(entry)
            };
            ui.set_pending(true);
            if tx.try_send(action).is_err() {
                let _ = slint::quit_event_loop();
            }
        }
    });
    ui.run()?;
    drop(ui);
    drop(worker);
    Ok(())
}

fn colors(ui: &Greeter) -> Result<()> {
    let mut config = Config::parse(crate::config::DEFAULT)?;
    config.palette = crate::design::Palette::Arctic;
    config.light = false;
    config.apply_colors(ui.global::<Theme>());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn serve(mut socket: UnixStream, script: Vec<(Value, Value)>) {
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        for (request, response) in script {
            let mut size = [0; 4];
            socket.read_exact(&mut size).unwrap();
            let mut bytes = vec![0; u32::from_ne_bytes(size) as usize];
            socket.read_exact(&mut bytes).unwrap();
            assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), request);
            let data = serde_json::to_vec(&response).unwrap();
            socket
                .write_all(&(data.len() as u32).to_ne_bytes())
                .unwrap();
            socket.write_all(&data).unwrap();
        }
    }

    #[test]
    fn denied_attempt_resets_before_retry_and_only_success_starts_niri() {
        let (mut client, server) = UnixStream::pair().unwrap();
        let create = json!({"type":"create_session","username":"example"});
        let prompt =
            json!({"type":"auth_message","auth_message_type":"secret","auth_message":"Test"});
        let answer = json!({"type":"post_auth_message_response","response":"fixture"});
        let ok = json!({"type":"success"});
        let script = vec![
            (create.clone(), prompt.clone()),
            (
                answer.clone(),
                json!({"type":"error","error_type":"auth_error","description":"denied"}),
            ),
            (json!({"type":"cancel_session"}), ok.clone()),
            (create, prompt),
            (answer, ok.clone()),
            (
                json!({"type":"start_session","cmd":["niri-session"],"env":["XDG_SESSION_TYPE=wayland"]}),
                ok,
            ),
        ];
        let peer = std::thread::spawn(move || serve(server, script));
        for retry in [false, true] {
            assert!(matches!(
                advance(
                    &mut client,
                    Request::CreateSession {
                        username: "example"
                    }
                ),
                Ok(Reply::AuthMessage {
                    auth_message_type: Kind::Secret,
                    ..
                })
            ));
            let response = advance(
                &mut client,
                Request::PostAuthMessageResponse {
                    response: Some("fixture"),
                },
            )
            .unwrap();
            assert!(matches!(
                (retry, response),
                (false, Reply::Error) | (true, Reply::Success)
            ));
        }
        peer.join().unwrap();
    }

    #[test]
    fn disconnected_or_oversized_reply_fails_closed() {
        for size in [4u32, 65537] {
            let (mut client, mut server) = UnixStream::pair().unwrap();
            server.write_all(&size.to_ne_bytes()).unwrap();
            server.shutdown(std::net::Shutdown::Write).unwrap();
            assert!(
                advance(
                    &mut client,
                    Request::CreateSession {
                        username: "example"
                    }
                )
                .is_err()
            );
        }
    }

    #[test]
    fn narrow_buttons_match_keyboard_actions_and_block_while_pending() -> Result<()> {
        use slint::{
            LogicalPosition, LogicalSize,
            platform::{Key, PointerEventButton, WindowEvent},
        };
        let window = crate::popup::test_window();
        let ui = Greeter::new()?;
        colors(&ui)?;
        let actions = Rc::new(RefCell::new(Vec::new()));
        let received = actions.clone();
        ui.on_submit(move |accept| received.borrow_mut().push(accept));
        ui.show()?;
        window.set_size(LogicalSize::new(360., 480.));
        window.dispatch_event(WindowEvent::WindowActiveChanged(true));
        let key = |text| window.dispatch_event(WindowEvent::KeyPressed { text });
        let click = |x| {
            let position = LogicalPosition::new(x, 276.);
            let button = PointerEventButton::Left;
            window.dispatch_event(WindowEvent::PointerPressed { position, button });
            window.dispatch_event(WindowEvent::PointerReleased { position, button });
        };
        ui.set_challenge(true);
        ui.set_masked(true);
        ui.set_prompt("Password".into());
        click(240.);
        key(Key::Return.into());
        assert!(actions.borrow().is_empty());
        ui.set_display("••••".into());
        click(240.);
        click(80.);
        key(Key::Return.into());
        key(Key::Escape.into());
        assert_eq!(*actions.borrow(), [true, false, true, false]);
        ui.set_pending(true);
        click(80.);
        click(240.);
        key(Key::Return.into());
        key(Key::Escape.into());
        assert_eq!(actions.borrow().len(), 4);
        Ok(())
    }

    #[test]
    fn masked_field_and_narrow_layout() -> Result<()> {
        use slint::{LogicalSize, Rgb8Pixel};
        let window = crate::popup::test_window();
        let ui = Greeter::new()?;
        colors(&ui)?;
        ui.global::<Theme>().set_motion(false);
        ui.show()?;
        let render = |width: usize, height: usize| -> Result<()> {
            ui.window()
                .set_size(LogicalSize::new(width as f32, height as f32));
            let mut pixels = vec![Rgb8Pixel::default(); width * height];
            slint::platform::update_timers_and_animations();
            ui.window().request_redraw();
            window.draw_if_needed(|r| {
                r.render(&mut pixels, width);
            });
            assert!(pixels.windows(2).any(|p| p[0] != p[1]));
            if std::env::var_os("MICARAIL_TEST_SNAPSHOTS").is_some() {
                let bytes = pixels
                    .iter()
                    .flat_map(|p| [p.r, p.g, p.b])
                    .collect::<Vec<_>>();
                image::save_buffer(
                    format!("target/greeter-{width}.png"),
                    &bytes,
                    width as u32,
                    height as u32,
                    image::ColorType::Rgb8,
                )?;
            }
            Ok(())
        };
        render(1280, 720)?;
        ui.set_display("example".into());
        render(960, 600)?;
        ui.set_display("".into());
        ui.set_notice("Sign-in failed. Try again.".into());
        render(640, 480)?;

        ui.set_notice("".into());
        ui.set_challenge(true);
        ui.set_prompt("Password".into());
        ui.set_masked(true);
        let mut field = Secret::new()?;
        field.push("fixture");
        update(&ui, &field, ui.get_masked());
        assert_eq!(ui.get_display(), "•••••••");
        render(360, 480)?;
        ui.set_display("".into());
        ui.set_pending(true);
        render(320, 480)?;

        ui.set_pending(false);
        ui.set_masked(false);
        ui.set_prompt("Enter the verification code shown on the registered device".into());
        ui.set_display("1234567890".repeat(12).into());
        ui.set_full(true);
        render(384, 540)?;
        ui.set_full(false);
        ui.set_information(true);
        ui.set_display("".into());
        ui.set_prompt("This session requires a second authentication step. Continue when your device is ready.".into());
        render(800, 450)
    }
}
