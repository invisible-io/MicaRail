//! Per-child proxy settings. No process-wide environment changes.
mod credentials;
mod editor;
pub use editor::bind;
use serde::{Deserialize, Serialize};
use slintlu::launcher::{AppEntry, parse_exec};
use std::{
    collections::BTreeMap,
    io::Write,
    net::IpAddr,
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
};

type Outcome<T> = Result<T, &'static str>;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[derive(Default)]
enum Kind {
    #[default]
    Http,
    Https,
    Socks5,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
#[derive(Default)]
struct Profile {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    all: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    http: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    https: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    socks5: Option<String>,
    #[serde(default)]
    kind: Kind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    host: String,
    #[serde(default)]
    port: u16,
    #[serde(default)]
    user: String,
    credential: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Proxies {
    profiles: Vec<Profile>,
    groups: Vec<Group>,
    no_proxy: Vec<String>,
    #[serde(skip)]
    pub(crate) blocked: bool,
    default: String,
    apps: BTreeMap<String, String>,
    bypass: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    name: String,
    profile: String,
    apps: Vec<String>,
}

fn direct(name: &str) -> &str {
    if name == "direct" { "" } else { name }
}

fn endpoint(raw: &str) -> Outcome<Profile> {
    let (scheme, address) = raw
        .split_once("://")
        .ok_or("Include a proxy scheme, host and port")?;
    let kind = match scheme {
        "http" => Kind::Http,
        "https" => Kind::Https,
        "socks5h" | "socks5" => Kind::Socks5,
        _ => return Err("Choose a proxy type"),
    };
    let (host, port) = address
        .rsplit_once(':')
        .ok_or("Use a port from 1 to 65535")?;
    let host = if let Some(ip) = host.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        ip.parse::<std::net::Ipv6Addr>()
            .map_err(|_| "Invalid IPv6 address")?
            .to_string()
    } else if hostname(host) && !host.contains(':') {
        host.to_owned()
    } else {
        return Err("Use a host without credentials or a path");
    };
    Ok(Profile {
        name: scheme.into(),
        kind,
        host,
        port: port
            .parse()
            .ok()
            .filter(|p| *p > 0)
            .ok_or("Use a port from 1 to 65535")?,
        ..Default::default()
    })
}

impl Profile {
    fn split(&self) -> bool {
        self.http.is_some() || self.https.is_some() || self.socks5.is_some()
    }

    fn routes(&self) -> Outcome<Vec<(&'static str, Profile)>> {
        if self.split() {
            if self.all.is_some()
                || !self.host.is_empty()
                || self.port != 0
                || !self.user.is_empty()
                || self.credential.is_some()
            {
                return Err("Choose one shared address or separate addresses");
            }
            let mut out = Vec::new();
            for (slot, raw) in [
                ("http", &self.http),
                ("https", &self.https),
                ("all", &self.socks5),
            ] {
                if let Some(url) = raw {
                    let p = endpoint(url)?;
                    if (slot == "all") != (p.kind == Kind::Socks5) {
                        return Err("Use HTTP(S) for web proxies and SOCKS5 for the fallback");
                    }
                    out.push((slot, p));
                }
            }
            Ok(out)
        } else if let Some(raw) = &self.all {
            if !self.host.is_empty()
                || self.port != 0
                || !self.user.is_empty()
                || self.credential.is_some()
            {
                return Err("Choose one shared address or separate addresses");
            }
            Ok(vec![("all", endpoint(raw)?)])
        } else {
            Ok(vec![("all", self.clone())])
        }
    }
}

fn hostname(host: &str) -> bool {
    host.parse::<IpAddr>().is_ok()
        || (host.len() <= 253
            && !host.bytes().all(|c| c.is_ascii_digit() || c == b'.')
            && host.split('.').all(|label| {
                (1..=63).contains(&label.len())
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }))
}

fn exclusions(s: &str) -> Outcome<String> {
    let mut list = Vec::new();
    for token in s.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let domain = token
            .strip_prefix("*.")
            .or_else(|| token.strip_prefix('.'))
            .unwrap_or(token);
        let valid = match token.split_once('/') {
            Some((ip, prefix)) => ip.parse::<IpAddr>().is_ok_and(|addr| {
                prefix
                    .parse::<u8>()
                    .is_ok_and(|n| n <= if addr.is_ipv4() { 32 } else { 128 })
            }),
            None => hostname(domain),
        };
        if !valid {
            return Err("Use comma-separated hosts, *.local or CIDR networks");
        }
        list.push(token.strip_prefix('*').unwrap_or(token));
    }
    Ok(list.join(","))
}

// Match the normal launcher's terminal selection when custom child variables are needed.
fn terminal_prefix() -> Outcome<Vec<String>> {
    if let Ok(preferred) = std::env::var("TERMINAL")
        && !preferred.is_empty()
    {
        return Ok(vec![preferred, "-e".into()]);
    }
    let paths = std::env::var_os("PATH").unwrap_or_default();
    for spec in [
        "xdg-terminal-exec",
        "foot",
        "kitty",
        "alacritty -e",
        "wezterm start --",
        "ghostty -e",
        "konsole -e",
        "gnome-terminal --",
        "xterm -e",
    ] {
        let program = spec.split_once(' ').map_or(spec, |(name, _)| name);
        if std::env::split_paths(&paths).any(|p| p.join(program).is_file()) {
            return Ok(spec.split_whitespace().map(str::to_owned).collect());
        }
    }
    Err("Terminal unavailable")
}

impl Proxies {
    // Before "direct" became a route it was a valid shared profile name.
    // Preserve its assignments, including when another profile already uses the new name.
    pub(crate) fn migrate_direct_name(&mut self) {
        if !self.find("direct").is_some_and(|p| !p.host.is_empty()) {
            return;
        }
        let mut name = "direct (proxy)".to_owned();
        let mut suffix = 2;
        while self.find(&name).is_some() {
            name = format!("direct (proxy {suffix})");
            suffix += 1;
        }
        for profile in &mut self.profiles {
            if profile.name == "direct" {
                profile.name.clone_from(&name);
            }
        }
        self.reassign("direct", &name);
    }

    pub fn empty(&self) -> bool {
        self == &Self::default()
    }
    fn find(&self, name: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.name == name)
    }
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.profiles.iter().map(|p| p.name.as_str())
    }
    pub fn assigned(&self, id: &str) -> &str {
        direct(
            self.apps
                .get(id)
                .or_else(|| self.group(id).map(|g| &g.profile))
                .unwrap_or(&self.default),
        )
    }
    fn group(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.apps.iter().any(|a| a == id))
    }
    fn excluded(&self) -> String {
        [self.bypass.clone(), self.no_proxy.join(",")]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(",")
    }
    fn resolve<'a>(&'a self, id: &str, choice: Option<&'a str>) -> Outcome<&'a str> {
        if self.blocked {
            return Err("Fix the configuration before launching applications");
        }
        let route = choice.unwrap_or_else(|| self.assigned(id));
        if !route.is_empty() && self.find(route).is_none() {
            return Err("Proxy profile unavailable");
        }
        Ok(route)
    }
    pub fn validate(&self) -> Outcome<()> {
        let mut names = std::collections::HashSet::new();
        for p in &self.profiles {
            p.validate()?;
            if !names.insert(&p.name) {
                return Err("Duplicate proxy name");
            }
        }
        let mut members = std::collections::HashSet::new();
        let mut groups = std::collections::HashSet::new();
        for group in &self.groups {
            if group.name.trim().is_empty()
                || group.name.chars().any(char::is_control)
                || !groups.insert(&group.name)
            {
                return Err("Enter a unique group name");
            }
            for app in &group.apps {
                if app.is_empty() || !members.insert(app) {
                    return Err("Each application can belong to only one group");
                }
            }
        }
        exclusions(&self.excluded())?;
        if self
            .apps
            .values()
            .chain(self.groups.iter().map(|g| &g.profile))
            .chain([&self.default])
            .any(|name| !direct(name).is_empty() && !names.contains(name))
        {
            return Err("Unknown proxy profile");
        }
        Ok(())
    }
    fn remove(&mut self, old: &str, replacement: &str) {
        self.reassign(old, replacement);
        self.profiles.retain(|p| p.name != old);
    }
    fn reassign(&mut self, old: &str, replacement: &str) {
        if self.default == old {
            self.default = replacement.into();
        }
        for name in self.apps.values_mut().filter(|n| *n == old) {
            *name = replacement.into();
        }
        for g in &mut self.groups {
            if g.profile == old {
                g.profile = replacement.into();
            }
        }
    }
    pub fn launch(&self, app: &AppEntry, choice: Option<&str>, file: Option<&Path>) -> Outcome<()> {
        let name = self.resolve(&app.id, choice)?;
        if choice.is_none() && self.empty() {
            return slintlu::launcher::launch(app, None)
                .map_err(|_| "Could not launch this application");
        }
        let mut argv = parse_exec(&app.exec, app);
        if argv.is_empty() {
            return Err("Missing application command");
        }
        if app.terminal {
            let mut prefix = terminal_prefix()?;
            prefix.append(&mut argv);
            argv = prefix;
        }
        let mut command = Command::new(&argv[0]);
        command
            .args(&argv[1..])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0);
        if let Some(home) = std::env::var_os("HOME") {
            command.current_dir(home);
        }
        let chromium = Path::new(&argv[0])
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| {
                matches!(
                    n,
                    "chromium"
                        | "chromium-browser"
                        | "google-chrome"
                        | "google-chrome-stable"
                        | "brave-browser"
                        | "electron"
                        | "code"
                        | "code-oss"
                )
            });
        self.configure(&mut command, name, chromium, file)?;
        let mut child = command
            .spawn()
            .map_err(|_| "Could not launch this application")?;
        if let Err(e) = std::thread::Builder::new()
            .name("application-wait".into())
            .spawn(move || {
                let _ = child.wait();
            })
        {
            eprintln!("Cannot monitor application exit: {e}");
        }
        Ok(())
    }

    fn configure(
        &self,
        command: &mut Command,
        name: &str,
        chromium: bool,
        file: Option<&Path>,
    ) -> Outcome<()> {
        let keys = [
            "http_proxy",
            "https_proxy",
            "all_proxy",
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "ALL_PROXY",
            "no_proxy",
            "NO_PROXY",
        ];
        if name.is_empty() {
            for k in keys {
                command.env_remove(k);
            }
            if chromium {
                command.arg("--no-proxy-server");
            }
            return Ok(());
        }
        let profile = self.find(name).ok_or("Proxy profile unavailable")?;
        profile.validate()?;
        let bypass = exclusions(&self.excluded())?;
        for key in &keys[..6] {
            command.env_remove(key);
        }
        let mut flags = Vec::new();
        for (slot, proxy) in profile.routes()? {
            let url = proxy.url(file, None)?;
            if profile.split() {
                let key = format!("{slot}_proxy");
                command.env(&key, &url).env(key.to_uppercase(), &url);
                let protocol = if slot == "all" { "socks" } else { slot };
                flags.push(format!("{protocol}={}", proxy.endpoint(false)));
            } else {
                for key in &keys[..6] {
                    command.env(key, &url);
                }
                flags.push(proxy.endpoint(false));
            }
        }
        command.env("no_proxy", &bypass).env("NO_PROXY", &bypass);
        if chromium {
            command.arg(format!("--proxy-server={}", flags.join(";")));
            if !bypass.is_empty() {
                command.arg(format!(
                    "--proxy-bypass-list={}",
                    self.excluded().replace(',', ";")
                ));
            }
        }
        Ok(())
    }
}

fn encode(value: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

impl Profile {
    fn validate(&self) -> Outcome<()> {
        if self.name == "direct"
            || self.name.trim().is_empty()
            || self.name.len() > 100
            || self.name.chars().any(char::is_control)
        {
            return Err("Enter a unique profile name");
        }
        if self.split() || self.all.is_some() {
            return self.routes().map(|_| ());
        }
        if !hostname(&self.host) {
            return Err("Enter a host name or IP without a scheme");
        }
        if self.port == 0 {
            return Err("Use a port from 1 to 65535");
        }
        if self.user.chars().any(char::is_control)
            || self.user.contains(':')
            || self.user.len() > 256
        {
            return Err("Invalid username");
        }
        if let Some(key) = &self.credential
            && (self.user.is_empty() || !credentials::valid(key))
        {
            return Err("Invalid proxy credential reference");
        }
        Ok(())
    }
    fn endpoint(&self, env: bool) -> String {
        let scheme = match self.kind {
            Kind::Http => "http",
            Kind::Https => "https",
            Kind::Socks5 if env => "socks5h",
            Kind::Socks5 => "socks5",
        };
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        format!("{scheme}://{host}:{}", self.port)
    }
    fn url(&self, file: Option<&Path>, pending: Option<&str>) -> Outcome<String> {
        self.validate()?;
        let url = self.endpoint(true);
        if self.user.is_empty() {
            return Ok(url);
        }
        let password = match pending {
            Some(p) => p.to_owned(),
            None => credentials::read(self, file)?,
        };
        Ok(url.replacen(
            "://",
            &format!("://{}:{}@", encode(&self.user), encode(&password)),
            1,
        ))
    }
    fn check(&self, file: Option<&Path>, pending: Option<&str>, slot: &str) -> Outcome<()> {
        let url = self.url(file, pending)?;
        let mut child = Command::new("curl")
            .args([
                "-q",
                "--config",
                "-",
                "--noproxy",
                "",
                "--connect-timeout",
                "4",
                "--max-time",
                "8",
                "--fail",
                "--head",
                "--silent",
                if slot == "http" {
                    "http://example.com/"
                } else {
                    "https://example.com/"
                },
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "curl unavailable")?;
        let sent = child
            .stdin
            .take()
            .is_some_and(|mut pipe| writeln!(pipe, "proxy = \"{url}\"").is_ok());
        let status = child.wait().map_err(|_| "Proxy test failed")?;
        if !sent {
            return Err("Could not send proxy settings");
        }
        match status.code() {
            Some(0) => Ok(()),
            Some(28) => Err("Proxy test timed out"),
            Some(5 | 6) => Err("Name lookup failed"),
            Some(7) => Err("Connection refused or unreachable"),
            Some(60) => Err("TLS certificate rejected"),
            _ => Err("Proxy test failed. Check credentials and protocol"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Preferences;

    fn profile(kind: Kind, name: &str) -> Profile {
        Profile {
            kind,
            name: name.into(),
            host: "127.0.0.1".into(),
            port: 8080,
            user: String::new(),
            credential: None,
            ..Default::default()
        }
    }

    #[test]
    fn rejects_invalid_endpoints_and_exclusions() {
        let mut p = profile(Kind::Http, "Office");
        for bad in [
            "",
            "a:8888",
            "https://test",
            "127.0.0.256",
            "a b",
            "a@b",
            "-host",
            "a\n",
        ] {
            p.host = bad.into();
            assert!(p.validate().is_err());
        }
        p.host = "::1".into();
        assert_eq!(p.endpoint(true), "http://[::1]:8080");
        p.port = 0;
        assert!(p.validate().is_err());
        assert_eq!(
            exclusions("localhost, *.local, 10.0.0.0/8, ::1/128"),
            Ok("localhost,.local,10.0.0.0/8,::1/128".into())
        );
        for bad in ["example.org/1", "10.0.0.1/33", "::/129", "a;--flag"] {
            assert!(exclusions(bad).is_err());
        }
        assert!(!credentials::valid("file-../../outside"));
    }

    #[test]
    fn assignments_survive_rename_and_round_trip() -> crate::Result<()> {
        let mut prefs = Preferences::load(None)?;
        let mut c = prefs.config.clone();
        let p = &mut c.proxies;
        p.profiles = vec![profile(Kind::Http, "A"), profile(Kind::Https, "B")];
        p.default = "A".into();
        p.apps.insert("browser.desktop".into(), "B".into());
        p.apps.insert("local.desktop".into(), String::new());
        assert_eq!(p.assigned("other.desktop"), "A");
        assert_eq!(p.assigned("local.desktop"), "");
        assert_eq!(p.assigned("browser.desktop"), "B");
        p.remove("B", "C");
        p.profiles.push(profile(Kind::Socks5, "C"));
        prefs.save(None, c.clone())?;
        let mut saved = crate::Config::parse(prefs.source())?.proxies;
        assert_eq!(saved, c.proxies);
        assert_eq!(saved.assigned("browser.desktop"), "C");
        saved.remove("C", "");
        saved.remove("A", "");
        assert!(saved.validate().is_ok());
        assert!(saved.assigned("browser.desktop").is_empty());
        assert!(saved.default.is_empty());
        Ok(())
    }

    #[test]
    fn credentials_are_scoped_to_endpoint_and_never_used_as_arguments() -> crate::Result<()> {
        let mut prefs = Preferences::load(None)?;
        let mut c = prefs.config.clone();
        let mut profile = profile(Kind::Socks5, "Home");
        profile.user = "user@example".into();
        c.proxies.profiles.push(profile);
        c.proxies.bypass = "*.local".into();
        let passwords = BTreeMap::from([("Home".to_owned(), "sample@:/".to_owned())]);
        Proxies::save(&mut prefs, None, c, passwords)?;
        assert!(!prefs.source().contains("sample"));
        let mut p = prefs.config.proxies.clone();
        let mut cmd = Command::new("chromium");
        p.configure(&mut cmd, "Home", true, None)?;
        assert!(
            cmd.get_args()
                .all(|arg| !arg.to_string_lossy().contains("sample"))
        );
        assert!(
            cmd.get_args()
                .any(|a| a == "--proxy-server=socks5://127.0.0.1:8080")
        );
        assert!(cmd.get_envs().any(|(k, v)| k == "all_proxy"
            && v.is_some_and(|s| s == "socks5h://user%40example:sample%40%3A%2F@127.0.0.1:8080")));
        assert!(
            cmd.get_envs()
                .any(|(k, v)| k == "no_proxy" && v.is_some_and(|s| s == ".local"))
        );
        p.profiles[0].host = "elsewhere.invalid".into();
        assert!(p.configure(&mut cmd, "Home", false, None).is_err());
        let mut direct = Command::new("chromium");
        p.configure(&mut direct, "", true, None)?;
        assert_eq!(direct.get_envs().count(), 8);
        assert!(direct.get_envs().all(|(_, v)| v.is_none()));
        assert!(direct.get_args().any(|a| a == "--no-proxy-server"));
        let mut empty = prefs.config.clone();
        empty.proxies = Proxies::default();
        Proxies::save(&mut prefs, None, empty, BTreeMap::new())?;
        Ok(())
    }

    #[test]
    #[ignore = "requires curl and loopback sockets"]
    fn check_uses_the_selected_http_proxy() -> crate::Result<()> {
        use std::{io::Read, net::TcpListener};
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let mut p = profile(Kind::Http, "Local");
        p.port = listener.local_addr()?.port();
        let worker = std::thread::spawn(move || p.check(None, None, "all"));
        let mut stream = accept(&listener)?;
        let mut header = [0; 24];
        stream.read_exact(&mut header)?;
        assert!(header.starts_with(b"CONNECT example.com:443 "));
        stream.write_all(
            b"HTTP/1.1 407 Proxy Authentication Required\r\nContent-Length: 0\r\n\r\n",
        )?;
        drop(stream);
        assert!(worker.join().is_ok_and(|r| r.is_err()));

        // An HTTP-only route need not allow HTTPS CONNECT.
        let mut http = profile(Kind::Http, "HTTP only");
        http.port = listener.local_addr()?.port();
        let worker = std::thread::spawn(move || http.check(None, None, "http"));
        let mut stream = accept(&listener)?;
        let mut request = [0; 24];
        stream.read_exact(&mut request)?;
        assert!(request.starts_with(b"HEAD http://example.com/"));
        stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")?;
        assert!(worker.join().is_ok_and(|r| r.is_ok()));
        Ok(())
    }

    fn accept(listener: &std::net::TcpListener) -> crate::Result<std::net::TcpStream> {
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let stream = loop {
            match listener.accept() {
                Ok((s, _)) => break s,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && start.elapsed() < Duration::from_secs(5) =>
                {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(e) => return Err(e.into()),
            }
        };
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        Ok(stream)
    }

    #[test]
    #[ignore = "requires curl and loopback sockets"]
    fn child_launch_uses_socks_with_remote_dns() -> crate::Result<()> {
        use std::io::Read;
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let mut p = profile(Kind::Socks5, "Local");
        p.port = listener.local_addr()?.port();
        let routes = Proxies {
            profiles: vec![p],
            apps: BTreeMap::from([("client.desktop".into(), "Local".into())]),
            ..Default::default()
        };
        let app = AppEntry {
            id: "client.desktop".into(),
            exec: "curl -q --max-time 5 http://test.invalid/".into(),
            ..Default::default()
        };
        routes.launch(&app, None, None)?;
        let mut stream = accept(&listener)?;
        let mut hello = [0; 2];
        stream.read_exact(&mut hello)?;
        assert_eq!(hello[0], 5);
        let mut methods = vec![0; hello[1] as usize];
        stream.read_exact(&mut methods)?;
        assert!(methods.contains(&0));
        stream.write_all(&[5, 0])?;
        let mut header = [0; 5];
        stream.read_exact(&mut header)?;
        assert_eq!(header, [5, 1, 0, 3, 12]);
        let mut destination = [0; 14];
        stream.read_exact(&mut destination)?;
        assert_eq!(&destination, b"test.invalid\x00\x50");
        stream.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 80])?;
        let mut method = [0; 5];
        stream.read_exact(&mut method)?;
        assert_eq!(&method, b"GET /");
        stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")?;
        Ok(())
    }
}

#[cfg(test)]
mod routing_tests {
    use super::*;
    #[test]
    fn legacy_direct_name_cannot_bypass_a_proxy() -> crate::Result<()> {
        let config = crate::Config::parse(&format!(
            "{}\n[proxies]\ndefault='direct'\n[[proxies.profiles]]\nname='direct'\nkind='http'\nhost='localhost'\nport=8080\n[proxies.apps]\n'client.desktop'='direct'",
            crate::config::MINIMAL
        ))?;
        let p = &config.proxies;
        for id in ["client.desktop", "other.desktop"] {
            let route = p.resolve(id, None)?;
            assert_eq!(p.find(route).map(|p| p.port), Some(8080));
            assert_eq!(p.resolve(id, Some(""))?, "");
        }
        assert_eq!(crate::Config::parse(&toml::to_string(&config)?)?, config);
        Ok(())
    }

    #[test]
    fn diagnostics_never_quote_invalid_values() {
        for input in [
            "passWord = 'redaction-marker",
            "height='redaction-marker'",
            "[proxy]\npassword='redaction-marker'",
        ] {
            let Err(error) = crate::Config::parse(input) else {
                panic!("invalid profile accepted")
            };
            assert!(error.contains("line "));
            assert!(!error.contains("redaction-marker"));
            assert!(
                crate::i18n::status(crate::clock::Locale::Ru as i32, &error).starts_with("Строка ")
            );
        }
    }

    #[test]
    fn groups_and_per_protocol_overrides() -> crate::Result<()> {
        let config = crate::Config::parse(&format!(
            "{}\n{}",
            crate::config::DEFAULT,
            include_str!("../../docs/proxies.toml")
        ))?;
        let mut p = config.proxies;
        p.validate()?;
        assert_eq!(p.resolve("firefox.desktop", None)?, "web");
        assert_eq!(p.resolve("chromium.desktop", None)?, "");
        assert_eq!(p.resolve("chromium.desktop", Some("work"))?, "work");
        assert_eq!(p.resolve("chromium.desktop", Some(""))?, "");
        assert_eq!(p.resolve("other.desktop", None)?, "");
        p.default = "work".into();
        assert_eq!(p.resolve("other.desktop", None)?, "work");
        let mut cmd = Command::new("client");
        p.configure(&mut cmd, "web", false, None)?;
        let env = cmd.get_envs().collect::<BTreeMap<_, _>>();
        for (key, value) in [
            ("http_proxy", "http://127.0.0.1:8080"),
            ("HTTPS_PROXY", "http://127.0.0.1:8081"),
            ("ALL_PROXY", "socks5h://127.0.0.1:1080"),
        ] {
            assert_eq!(
                env[std::ffi::OsStr::new(key)],
                Some(std::ffi::OsStr::new(value))
            );
        }
        let decoded: Proxies = toml::from_str(&toml::to_string(&p)?)?;
        assert_eq!(p, decoded);
        p.groups.push(Group {
            name: "duplicate".into(),
            profile: "work".into(),
            apps: vec!["firefox.desktop".into()],
        });
        assert!(p.validate().is_err());
        p.apps.insert("client.desktop".into(), "missing".into());
        assert!(p.resolve("client.desktop", None).is_err());
        assert!(endpoint("http://user:pass@example.com:8000").is_err());
        Ok(())
    }
}
