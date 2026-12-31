use crate::desktop::Desktop;
use niri_ipc::{
    Action, LayoutSwitchTarget, Reply, Request, Response, WorkspaceReferenceArg,
    socket::SOCKET_PATH_ENV,
};
use std::{
    env,
    io::{self, BufRead, BufReader, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

fn connect() -> io::Result<UnixStream> {
    let path =
        env::var_os(SOCKET_PATH_ENV).ok_or_else(|| io::Error::other("NIRI_SOCKET is unset"))?;
    UnixStream::connect(path)
}

fn open_stream(socket: UnixStream) -> io::Result<BufReader<UnixStream>> {
    socket.set_write_timeout(Some(Duration::from_secs(2)))?;
    socket.set_read_timeout(Some(Duration::from_secs(2)))?;
    Ok(BufReader::new(socket))
}

fn query(stream: &mut BufReader<UnixStream>, request: Request) -> io::Result<Response> {
    let mut bytes = serde_json::to_vec(&request)?;
    bytes.push(b'\n');
    stream.get_mut().write_all(&bytes)?;
    let mut line = String::new();
    stream.read_line(&mut line)?;
    serde_json::from_str::<Reply>(&line)?.map_err(io::Error::other)
}

pub fn version() -> io::Result<String> {
    match query(&mut open_stream(connect()?)?, Request::Version)? {
        Response::Version(version) => Ok(version),
        _ => Err(io::Error::other("Unexpected Niri reply")),
    }
}

fn request(stream: &mut BufReader<UnixStream>, request: Request) -> io::Result<()> {
    match query(stream, request)? {
        Response::Handled => Ok(()),
        _ => Err(io::Error::other("Unexpected Niri reply")),
    }
}

/// Called once on the session worker after explicit confirmation.
pub fn quit_session() -> io::Result<()> {
    request(
        &mut open_stream(connect()?)?,
        Request::Action(Action::Quit {
            skip_confirmation: true,
        }),
    )
}

/// A separate, ordered socket keeps action replies off the UI and event threads.
#[derive(Clone)]
pub struct Actions(mpsc::Sender<Command>);

enum Command {
    Run(Action),
    Disconnect,
}

impl Actions {
    pub fn start() -> io::Result<Self> {
        Self::with_connector(connect)
    }

    fn with_connector(
        mut open: impl FnMut() -> io::Result<UnixStream> + Send + 'static,
    ) -> io::Result<Self> {
        let (send, receive) = mpsc::channel();
        thread::Builder::new()
            .name("niri-actions".into())
            .spawn(move || {
                let mut socket = None;
                while let Ok(command) = receive.recv() {
                    let Command::Run(action) = command else {
                        socket = None;
                        continue;
                    };
                    let stream = socket
                        .take()
                        .map_or_else(|| open().and_then(open_stream), Ok);
                    match stream.and_then(|mut s| {
                        request(&mut s, Request::Action(action))?;
                        Ok(s)
                    }) {
                        Ok(s) => socket = Some(s),
                        // A lost reply may follow a successful toggle. Never replay it.
                        Err(e) => eprintln!("Niri action failed: {e}"),
                    }
                }
            })?;
        Ok(Self(send))
    }

    pub fn focus(&self, id: u64) {
        self.send(Action::FocusWorkspace {
            reference: WorkspaceReferenceArg::Id(id),
        });
    }

    pub fn previous_window(&self) {
        self.send(Action::FocusWindowPrevious {});
    }

    pub fn focus_window(&self, id: u64) {
        self.send(Action::FocusWindow { id });
    }

    pub fn close_window(&self, id: u64) {
        self.send(Action::CloseWindow { id: Some(id) });
    }

    pub fn next_layout(&self) {
        self.send(Action::SwitchLayout {
            layout: LayoutSwitchTarget::Next,
        });
    }

    pub fn overview(&self) {
        self.send(Action::ToggleOverview {});
    }

    pub fn disconnect(&self) {
        let _ = self.0.send(Command::Disconnect);
    }

    fn send(&self, action: Action) {
        if self.0.send(Command::Run(action)).is_err() {
            eprintln!("Niri action worker stopped");
        }
    }
}

#[derive(Default)]
struct Control {
    stopped: bool,
    socket: Option<UnixStream>,
}

pub struct Subscription {
    control: Arc<Mutex<Control>>,
    wake: mpsc::Sender<()>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        {
            let mut c = self.control.lock().unwrap();
            c.stopped = true;
            if let Some(socket) = c.socket.take() {
                let _ = socket.shutdown(Shutdown::Both);
            }
        }
        let _ = self.wake.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Watch {
    Status,
    All,
    HideEmpty,
    Dock {
        width: u32,
        height: u32,
        hide_empty: bool,
    },
}

#[derive(Debug, PartialEq)]
pub enum Update {
    Offline,
    Clearance(crate::clearance::Clearance),
    Snapshot(Box<Desktop>),
    Focus { index: usize, app: Option<String> },
}

fn listen(
    socket: UnixStream,
    output: &str,
    watch: Watch,
    control: &Mutex<Control>,
    publish: &impl Fn(Update),
) -> io::Result<()> {
    {
        let mut c = control.lock().unwrap();
        if c.stopped {
            return Ok(());
        }
        c.socket = Some(socket.try_clone()?);
    }
    let mut stream = open_stream(socket)?;
    request(&mut stream, Request::EventStream)?;
    stream.get_ref().set_read_timeout(None)?;
    let mut desktop = Desktop::default();
    if watch == Watch::Status {
        // An initial closed overview matches the default state but still means IPC is online.
        publish(Update::Snapshot(Box::default()));
    }
    let mut tracker = crate::clearance::Tracker::default();
    for line in stream.lines() {
        let event = serde_json::from_str(&line?)?;
        if watch == Watch::Status
            && !matches!(
                event,
                niri_ipc::Event::KeyboardLayoutsChanged { .. }
                    | niri_ipc::Event::KeyboardLayoutSwitched { .. }
                    | niri_ipc::Event::OverviewOpenedOrClosed { .. }
            )
        {
            continue;
        }
        // With hidden empty workspaces a focus change can also add or remove a row.
        let focus_only = matches!(
            watch,
            Watch::All
                | Watch::Dock {
                    hide_empty: false,
                    ..
                }
        ) && matches!(event, niri_ipc::Event::WorkspaceActivated { .. });
        if matches!(watch, Watch::Dock { .. }) {
            tracker.observe(&event);
        }
        let title_changed = matches!(watch, Watch::Dock { .. }) && desktop.track_titles(&event);
        let changed = desktop.apply(event, output) || title_changed;
        if let Watch::Dock { width, height, .. } = watch
            && let Some(free) = tracker.changed(&desktop, width, height)
        {
            publish(Update::Clearance(free));
        }
        if !changed {
            continue;
        }
        if focus_only && let Some(index) = desktop.spaces.iter().position(|s| s.active) {
            let app = desktop.app_id(desktop.spaces[index].id).map(str::to_owned);
            publish(Update::Focus { index, app });
        } else {
            publish(Update::Snapshot(Box::new(desktop.visible_snapshot())));
        }
    }
    Err(io::Error::other("Event stream closed"))
}

pub fn subscribe(
    output: String,
    watch: Watch,
    publish: impl Fn(Update) + Send + 'static,
) -> Subscription {
    subscribe_with(output, watch, publish, connect)
}

fn subscribe_with(
    output: String,
    watch: Watch,
    publish: impl Fn(Update) + Send + 'static,
    mut open: impl FnMut() -> io::Result<UnixStream> + Send + 'static,
) -> Subscription {
    let control = Arc::new(Mutex::new(Control::default()));
    let shared = control.clone();
    let (wake, stop) = mpsc::channel();
    let worker = thread::spawn(move || {
        let mut delay = 1;
        loop {
            let result =
                open().and_then(|socket| listen(socket, &output, watch, &shared, &publish));
            {
                let mut c = shared.lock().unwrap();
                c.socket = None;
                if c.stopped {
                    break;
                }
            }
            if let Err(e) = result
                && delay == 1
                && env::var_os(SOCKET_PATH_ENV).is_some()
                && !matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                )
            {
                eprintln!("Niri IPC: {e}");
            }
            publish(Update::Offline);
            if stop.recv_timeout(Duration::from_secs(delay)).is_ok() {
                break;
            }
            delay = (delay * 2).min(16);
        }
    });
    Subscription {
        control,
        wake,
        worker: Some(worker),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_keep_order_reuse_the_socket_and_reconnect_after_a_lost_reply() {
        let (first, a) = UnixStream::pair().unwrap();
        let (second, b) = UnixStream::pair().unwrap();
        let mut clients = [first, second].into_iter();
        let actions = Actions::with_connector(move || Ok(clients.next().unwrap())).unwrap();
        let read = |s: &mut BufReader<UnixStream>| {
            s.get_ref()
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut line = String::new();
            s.read_line(&mut line).unwrap();
            serde_json::from_str::<Request>(&line).unwrap()
        };
        let mut a = BufReader::new(a);
        let mut b = BufReader::new(b);
        actions.focus(18);
        actions.overview();
        actions.focus(23);
        actions.focus_window(u64::MAX - 1);
        assert!(matches!(
            read(&mut a),
            Request::Action(Action::FocusWorkspace {
                reference: WorkspaceReferenceArg::Id(18)
            })
        ));
        a.get_mut().write_all(b"{\"Ok\":\"Handled\"}\n").unwrap();
        assert!(matches!(
            read(&mut a),
            Request::Action(Action::ToggleOverview {})
        ));
        drop(a);
        assert!(matches!(
            read(&mut b),
            Request::Action(Action::FocusWorkspace {
                reference: WorkspaceReferenceArg::Id(23)
            })
        ));
        b.get_mut().write_all(b"{\"Ok\":\"Handled\"}\n").unwrap();
        assert!(
            matches!(read(&mut b), Request::Action(Action::FocusWindow {id}) if id==u64::MAX-1)
        );
    }

    #[test]
    fn overview_only_skips_workspace_snapshots() {
        let (client, mut server) = UnixStream::pair().unwrap();
        let (tx, rx) = mpsc::channel();
        let mut client = Some(client);
        let subscription = subscribe_with(
            "A".into(),
            Watch::Status,
            move |event| tx.send(event).unwrap(),
            move || Ok(client.take().unwrap()),
        );
        server.write_all(b"{\"Ok\":\"Handled\"}\n{\"WorkspacesChanged\":{\"workspaces\":[]}}\n{\"OverviewOpenedOrClosed\":{\"is_open\":true}}\n").unwrap();
        let next = || match rx.recv_timeout(Duration::from_secs(3)).unwrap() {
            Update::Snapshot(d) => *d,
            _ => panic!("Expected a status snapshot"),
        };
        assert_eq!(next(), Desktop::default());
        assert!(next().overview);
        drop(subscription);
    }

    #[test]
    fn focus_changes_skip_snapshots_unless_empty_rows_can_move() {
        for watch in [Watch::All, Watch::HideEmpty] {
            let (client, mut server) = UnixStream::pair().unwrap();
            let (tx, rx) = mpsc::channel();
            let mut client = Some(client);
            let subscription = subscribe_with(
                "A".into(),
                watch,
                move |event| tx.send(event).unwrap(),
                move || Ok(client.take().unwrap()),
            );
            let feed = r#"{"Ok":"Handled"}
{"WorkspacesChanged":{"workspaces":[{"id":89,"idx":1,"output":"A","is_active":true,"is_focused":true,"is_urgent":false},{"id":42,"idx":2,"output":"A","is_active":false,"is_focused":false,"is_urgent":false}]}}
{"WorkspaceActivated":{"id":42,"focused":true}}
"#;
            server.write_all(feed.as_bytes()).unwrap();
            let next = || rx.recv_timeout(Duration::from_secs(3)).unwrap();
            assert!(matches!(next(), Update::Snapshot(_)));
            if watch == Watch::All {
                assert_eq!(
                    next(),
                    Update::Focus {
                        index: 1,
                        app: None
                    }
                );
            } else {
                assert!(matches!(next(),Update::Snapshot(d) if d.spaces[1].active));
            }
            drop(subscription);
        }
    }

    #[test]
    fn subscription_replaces_targets_after_a_disconnect() {
        let (one, mut first) = UnixStream::pair().unwrap();
        let (two, mut second) = UnixStream::pair().unwrap();
        let mut clients = [one, two].into_iter();
        let (tx, rx) = mpsc::channel();
        let subscription = subscribe_with(
            "A".into(),
            Watch::All,
            move |event| tx.send(event).unwrap(),
            move || Ok(clients.next().unwrap()),
        );
        let feed = r#"{"Ok":"Handled"}
{"WorkspacesChanged":{"workspaces":[{"id":89,"idx":1,"output":"A","is_active":true,"is_focused":true,"is_urgent":false}]}}
"#;
        let next = || rx.recv_timeout(Duration::from_secs(4)).unwrap();
        first.write_all(feed.as_bytes()).unwrap();
        assert!(matches!(next(),Update::Snapshot(d) if d.spaces[0].id==89));
        drop(first);
        assert_eq!(next(), Update::Offline);
        second
            .write_all(feed.replace("89", "90").as_bytes())
            .unwrap();
        assert!(matches!(next(),Update::Snapshot(d) if d.spaces[0].id==90));
        drop(subscription);
    }

    #[test]
    fn disabling_workspaces_closes_idle_stream() {
        let (client, server) = UnixStream::pair().unwrap();
        server
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut server = BufReader::new(server);
        let (tx, rx) = mpsc::channel();
        let mut client = Some(client);
        let subscription = subscribe_with(
            "A".into(),
            Watch::All,
            move |event| tx.send(event).unwrap(),
            move || Ok(client.take().unwrap()),
        );
        let mut line = String::new();
        server.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), r#""EventStream""#);
        server
            .get_mut()
            .write_all(b"{\"Ok\":\"Handled\"}\n{\"WorkspacesChanged\":{\"workspaces\":[]}}\n")
            .unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(3)).unwrap(),
            Update::Snapshot(Box::default())
        );
        drop(subscription);
        assert_eq!(server.read_line(&mut line).unwrap(), 0);
    }
}
