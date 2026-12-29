//! Single-use prompt for a cooperating parent. No shell services, profile or stdout.
pub(crate) mod greeter;
use crate::{Result, SecretPrompt, Theme};
use slint::ComponentHandle;
use slintlu::{ExclusiveZone, KeyboardMode, LayerConfig, SurfaceRole};
use std::{
    cell::{Cell, RefCell},
    io,
    os::{
        fd::{AsFd, AsRawFd},
        unix::net::UnixStream,
    },
    rc::Rc,
};

const CAPACITY: usize = 1024;
struct Secret {
    bytes: Box<[u8; CAPACITY]>,
    len: usize,
    full: bool,
}

impl Secret {
    fn new() -> io::Result<Self> {
        let bytes = Box::new([0; CAPACITY]);
        // SAFETY: the allocation stays at this address until Drop has unlocked it.
        if unsafe { libc::mlock(bytes.as_ptr().cast(), CAPACITY) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            bytes,
            len: 0,
            full: false,
        })
    }
    fn text(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or_default()
    }
    fn push(&mut self, text: &str) {
        // Slint represents navigation and function keys with private-use characters.
        if text
            .chars()
            .any(|c| c.is_control() || ('\u{e000}'..='\u{f8ff}').contains(&c))
        {
            return;
        }
        if self.full || text.len() > CAPACITY - self.len {
            self.full = true;
            return;
        }
        self.bytes[self.len..self.len + text.len()].copy_from_slice(text.as_bytes());
        self.len += text.len();
    }
    fn truncate(&mut self, n: usize) {
        // SAFETY: only called at a valid UTF-8 boundary at or before len.
        unsafe {
            libc::explicit_bzero(self.bytes[n..].as_mut_ptr().cast(), self.len - n);
        }
        self.len = n;
        self.full = false;
    }
    fn erase(&mut self) {
        if self.full {
            self.full = false;
            return;
        }
        if let Some((n, _)) = self.text().char_indices().next_back() {
            self.truncate(n);
        }
    }
    fn send(&self, socket: &UnixStream) -> bool {
        if self.len == 0 || self.full {
            return false;
        }
        // One nonblocking packet. A receiver must reject a missing packet on cancellation.
        // SAFETY: the input slice remains valid for len bytes throughout the call.
        unsafe {
            libc::send(
                socket.as_raw_fd(),
                self.bytes.as_ptr().cast(),
                self.len,
                libc::MSG_NOSIGNAL | libc::MSG_DONTWAIT,
            ) == self.len as isize
        }
    }
}
impl Drop for Secret {
    fn drop(&mut self) {
        self.truncate(0);
        // SAFETY: matches the successful mlock in new, before freeing the allocation.
        unsafe {
            libc::munlock(self.bytes.as_ptr().cast(), CAPACITY);
        }
    }
}

fn peer(socket: &UnixStream) -> io::Result<libc::ucred> {
    let mut credentials = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut size = std::mem::size_of_val(&credentials) as libc::socklen_t;
    // SAFETY: credentials has the Linux SO_PEERCRED ABI and size.
    if unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut credentials).cast(),
            &mut size,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(credentials)
}

fn parent(socket: &UnixStream) -> Result<i32> {
    if !socket.peer_addr()?.is_unnamed() || !socket.local_addr()?.is_unnamed() {
        return Err("Expected an unnamed socket pair".into());
    }
    let credentials = peer(socket)?;
    let mut kind: libc::c_int = 0;
    let mut length = std::mem::size_of_val(&kind) as libc::socklen_t;
    // SAFETY: kind has the ABI and size required by SO_TYPE.
    let ok = unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_TYPE,
            (&raw mut kind).cast(),
            &mut length,
        ) == 0
            && kind == libc::SOCK_SEQPACKET
            && credentials.pid == libc::getppid()
            && credentials.uid == libc::geteuid()
    };
    if !ok {
        return Err("Expected a private packet socket from the parent".into());
    }
    Ok(credentials.pid)
}

fn protect() -> Result<()> {
    if std::env::var_os("WAYLAND_DEBUG").is_some() {
        return Err("Disable Wayland tracing before using secure input".into());
    }
    log::set_max_level(log::LevelFilter::Off);
    // SAFETY: this operation takes a scalar and affects this one-shot process only.
    if unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) } != 0 {
        return Err("Cannot disable core dumps".into());
    }
    Ok(())
}

pub fn prepare() -> Result<UnixStream> {
    protect()?;
    let socket = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
    parent(&socket)?;
    Ok(socket)
}

pub fn prompt(socket: UnixStream) -> Result<()> {
    let window = SecretPrompt::new()?;
    crate::Config::parse(crate::config::DEFAULT)?.apply_colors(window.global::<Theme>());
    window.set_caller(parent(&socket)?.to_string().into());
    slintlu::window_for(window.window())
        .ok_or("Missing prompt layer")?
        .set_role(SurfaceRole::Layer(LayerConfig {
            namespace: "micarail-input".into(),
            layer: slintlu::Layer::Overlay,
            keyboard: KeyboardMode::OnDemand,
            exclusive_zone: ExclusiveZone::Normal,
            ..Default::default()
        }));
    let secret = Rc::new(RefCell::new(Secret::new()?));
    let input = secret.clone();
    let weak = window.as_weak();
    window.on_input(move |text| {
        if let Some(win) = weak.upgrade() {
            let mut field = input.borrow_mut();
            field.push(&text);
            win.set_count(field.text().chars().count() as i32);
            win.set_full(field.full);
        }
    });
    let erase = secret.clone();
    let weak = window.as_weak();
    window.on_erase(move || {
        if let Some(win) = weak.upgrade() {
            let mut field = erase.borrow_mut();
            field.erase();
            win.set_count(field.text().chars().count() as i32);
            win.set_full(false);
        }
    });
    let sent = Rc::new(Cell::new(false));
    let done = sent.clone();
    window.on_finish(move |accept| {
        let mut field = secret.borrow_mut();
        if accept && parent(&socket).is_ok() {
            done.set(field.send(&socket));
        }
        field.truncate(0);
        let _ = slint::quit_event_loop();
    });
    let weak = window.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_secs(90), move || {
        if let Some(w) = weak.upgrade() {
            w.invoke_finish(false);
        }
    });
    window.run()?;
    if !sent.get() {
        return Err("Input cancelled or unavailable".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn synthetic_input_erases_full_codepoints_and_rejects_overflow() {
        let mut field = Secret::new().unwrap();
        field.push("abЖ");
        field.push("\n");
        field.erase();
        assert_eq!(field.len, 2);
        assert!(field.bytes[2..].iter().all(|b| *b == 0));
        field.push(&"x".repeat(CAPACITY));
        assert!(field.full);
        field.truncate(0);
        assert!(field.bytes.iter().all(|b| *b == 0));
    }
    #[test]
    fn synthetic_packet_contains_only_the_committed_input() {
        use std::{io::Read, os::fd::FromRawFd};
        let mut fds = [-1; 2];
        // SAFETY: socketpair writes two owned descriptors on success.
        let result = unsafe {
            libc::socketpair(
                libc::AF_UNIX,
                libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC,
                0,
                fds.as_mut_ptr(),
            )
        };
        assert_eq!(result, 0);
        // SAFETY: the two newly allocated endpoints each have a single owner.
        let (a, mut b) = unsafe {
            (
                UnixStream::from_raw_fd(fds[0]),
                UnixStream::from_raw_fd(fds[1]),
            )
        };
        let mut field = Secret::new().unwrap();
        assert!(!field.send(&a));
        field.push("Test");
        field.push("0");
        field.erase();
        assert!(field.send(&a));
        let mut packet = [0; 32];
        assert_eq!(b.read(&mut packet).unwrap(), 4);
        assert!(packet.starts_with(b"Test"));
    }
    #[test]
    fn ordinary_streams_are_not_prompt_channels() {
        let (a, _b) = UnixStream::pair().unwrap();
        assert!(parent(&a).is_err());
    }
}
