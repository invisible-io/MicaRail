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

fn request(stream: &mut BufReader<UnixStream>, request: Request) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(&request)?;
    bytes.push(b'\n');
    stream.get_mut().write_all(&bytes)?;
    let mut line = String::new();
    stream.read_line(&mut line)?;
    match serde_json::from_str::<Reply>(&line)? {
        Ok(Response::Handled) => Ok(()),
        Err(message) => Err(io::Error::other(message)),
        _ => Err(io::Error::other("Unexpected Niri reply")),
    }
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

fn listen(
    socket: UnixStream,
    output: &str,
    track_workspaces: bool,
    control: &Mutex<Control>,
    publish: &impl Fn(Option<Desktop>),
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
    if !track_workspaces {
        // An initial closed overview matches the default state but still means IPC is online.
        publish(Some(Desktop::default()));
    }
    for line in stream.lines() {
        let event = serde_json::from_str(&line?)?;
        if !track_workspaces
            && !matches!(
                event,
                niri_ipc::Event::KeyboardLayoutsChanged { .. }
                    | niri_ipc::Event::KeyboardLayoutSwitched { .. }
                    | niri_ipc::Event::OverviewOpenedOrClosed { .. }
            )
        {
            continue;
        }
        if desktop.apply(event, output) {
            publish(Some(desktop.visible_snapshot()));
        }
    }
    Err(io::Error::other("Event stream closed"))
}

pub fn subscribe(
    output: String,
    track_workspaces: bool,
    publish: impl Fn(Option<Desktop>) + Send + 'static,
) -> Subscription {
    subscribe_with(output, track_workspaces, publish, connect)
}

fn subscribe_with(
    output: String,
    track_workspaces: bool,
    publish: impl Fn(Option<Desktop>) + Send + 'static,
    mut open: impl FnMut() -> io::Result<UnixStream> + Send + 'static,
) -> Subscription {
    let control = Arc::new(Mutex::new(Control::default()));
    let shared = control.clone();
    let (wake, stop) = mpsc::channel();
    let worker = thread::spawn(move || {
        let mut delay = 1;
        loop {
            let result = open()
                .and_then(|socket| listen(socket, &output, track_workspaces, &shared, &publish));
            {
                let mut c = shared.lock().unwrap();
                c.socket = None;
                if c.stopped {
                    break;
                }
            }
            if let Err(e) = result {
                eprintln!("Niri IPC: {e}");
            }
            publish(None);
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
    }

    #[test]
    fn overview_only_skips_workspace_snapshots() {
        let (client, mut server) = UnixStream::pair().unwrap();
        let (tx, rx) = mpsc::channel();
        let mut client = Some(client);
        let subscription = subscribe_with(
            "A".into(),
            false,
            move |event| tx.send(event).unwrap(),
            move || Ok(client.take().unwrap()),
        );
        server.write_all(b"{\"Ok\":\"Handled\"}\n{\"WorkspacesChanged\":{\"workspaces\":[]}}\n{\"OverviewOpenedOrClosed\":{\"is_open\":true}}\n").unwrap();
        let next = || rx.recv_timeout(Duration::from_secs(3)).unwrap().unwrap();
        assert_eq!(next(), Desktop::default());
        assert!(next().overview);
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
            true,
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
            Some(Desktop::default())
        );
        drop(subscription);
        assert_eq!(server.read_line(&mut line).unwrap(), 0);
    }
}
