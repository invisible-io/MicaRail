//! Only opaque references enter TOML. Bind each value to its original endpoint and login.
use super::{Outcome, Profile, Proxies};
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
    process::{Command, Stdio},
    sync::Mutex,
};

static SESSION: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
const FAILURE: &str = "Proxy credential unavailable. Re-enter the password";
const STORE: &str = "Could not save proxy password";

pub(super) fn valid(key: &str) -> bool {
    key.split_once('-').is_some_and(|(kind, id)| {
        matches!(kind, "file" | "keyring" | "session")
            && id.len() == 32
            && id.bytes().all(|c| c.is_ascii_hexdigit())
    })
}

fn secret_tool(action: &str, key: &str, input: Option<&str>) -> Outcome<Vec<u8>> {
    let mut cmd = Command::new("timeout");
    cmd.args(["10", "secret-tool", action]);
    if input.is_some() {
        cmd.args(["--label", "MicaRail application proxy"]);
    }
    let mut child = cmd
        .args(["application", "micarail", "proxy", key])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| FAILURE)?;
    let sent = match (input, child.stdin.take()) {
        (Some(text), Some(mut pipe)) => pipe.write_all(text.as_bytes()).is_ok(),
        (None, _) => true,
        _ => false,
    };
    let output = child.wait_with_output().map_err(|_| FAILURE)?;
    if sent && output.status.success() {
        Ok(output.stdout)
    } else {
        Err(FAILURE)
    }
}

fn path(file: &Path, key: &str) -> std::path::PathBuf {
    file.with_file_name(format!(".micarail-proxy-{key}"))
}

fn store(p: &Profile, password: &str, file: Option<&Path>) -> Outcome<String> {
    use std::fmt::Write as _;
    let mut random = [0; 16];
    File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut random))
        .map_err(|_| STORE)?;
    let mut id = String::new();
    for b in random {
        let _ = write!(id, "{b:02x}");
    }
    let value = serde_json::to_string(&(p.endpoint(true), &p.user, password)).map_err(|_| STORE)?;
    let Some(file) = file else {
        let key = format!("session-{id}");
        SESSION
            .lock()
            .map_err(|_| STORE)?
            .insert(key.clone(), value);
        return Ok(key);
    };
    let key = format!("keyring-{id}");
    if secret_tool("store", &key, Some(&value)).is_ok() {
        return Ok(key);
    }
    let key = format!("file-{id}");
    store_file(file, key, &value)
}

fn store_file(file: &Path, key: String, value: &str) -> Outcome<String> {
    let dest = path(file, &key);
    let mut out = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&dest)
        .map_err(|_| STORE)?;
    if out
        .write_all(value.as_bytes())
        .and_then(|()| out.sync_all())
        .is_err()
    {
        let _ = std::fs::remove_file(dest);
        return Err(STORE);
    }
    Ok(key)
}

pub(super) fn read(p: &Profile, file: Option<&Path>) -> Outcome<String> {
    let Some(key) = p.credential.as_deref() else {
        return Ok(String::new());
    };
    if !valid(key) {
        return Err(FAILURE);
    }
    let data = if key.starts_with("session-") && file.is_none() {
        SESSION
            .lock()
            .map_err(|_| FAILURE)?
            .get(key)
            .ok_or(FAILURE)?
            .as_bytes()
            .to_vec()
    } else if key.starts_with("keyring-") {
        secret_tool("lookup", key, None)?
    } else if key.starts_with("file-") {
        let mut f = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path(file.ok_or(FAILURE)?, key))
            .map_err(|_| FAILURE)?;
        let m = f.metadata().map_err(|_| FAILURE)?;
        if !m.is_file() || m.mode() & 0o077 != 0 || m.len() > 32768 || m.nlink() != 1 {
            return Err(FAILURE);
        }
        let mut bytes = Vec::new();
        (&mut f)
            .take(32769)
            .read_to_end(&mut bytes)
            .map_err(|_| FAILURE)?;
        bytes
    } else {
        return Err(FAILURE);
    };
    let (endpoint, user, password): (String, String, String) =
        serde_json::from_slice(&data).map_err(|_| FAILURE)?;
    if endpoint != p.endpoint(true) || user != p.user {
        return Err(FAILURE);
    }
    Ok(password)
}

fn retire(key: &str, file: Option<&Path>) {
    if !valid(key) {
        return;
    }
    if key.starts_with("session-") {
        if let Ok(mut map) = SESSION.lock() {
            map.remove(key);
        }
    } else if key.starts_with("keyring-") {
        if secret_tool("clear", key, None).is_err() {
            eprintln!("Could not retire an unused proxy credential");
        }
    } else if let Some(file) = file
        && std::fs::remove_file(path(file, key)).is_err()
    {
        eprintln!("Could not remove an unused proxy credential");
    }
}

impl Proxies {
    pub fn file_storage(&self) -> bool {
        self.profiles.iter().any(|p| {
            p.credential
                .as_ref()
                .is_some_and(|k| k.starts_with("file-"))
        })
    }

    pub fn save(
        prefs: &mut crate::preferences::Preferences,
        file: Option<&Path>,
        mut draft: crate::Config,
        passwords: BTreeMap<String, String>,
    ) -> crate::Result<()> {
        let old = prefs.config.proxies.clone();
        let mut created = Vec::new();
        let result = (|| -> crate::Result<()> {
            for p in &mut draft.proxies.profiles {
                if let Some(secret) = passwords.get(&p.name) {
                    let key = store(p, secret, file)?;
                    created.push(key.clone());
                    p.credential = Some(key);
                }
            }
            prefs.save(file, draft)
        })();
        if result.is_err() {
            for key in created {
                retire(&key, file);
            }
        } else {
            for key in old.profiles.iter().filter_map(|p| p.credential.as_ref()) {
                if !prefs
                    .config
                    .proxies
                    .profiles
                    .iter()
                    .any(|p| p.credential.as_ref() == Some(key))
                {
                    retire(key, file);
                }
            }
        }
        result
    }
}

#[test]
fn fallback_file_is_private_and_bound_to_the_endpoint() -> crate::Result<()> {
    let directory = Path::new("target").join(format!("proxy-test-{}", std::process::id()));
    std::fs::create_dir(&directory)?;
    let file = directory.join("test.toml");
    let id = "file-11111111111111111111111111111111";
    let profile = Profile {
        kind: super::Kind::Http,
        name: "Local".into(),
        host: "localhost".into(),
        port: 8080,
        user: "editor".into(),
        credential: Some(id.into()),
        ..Default::default()
    };
    let data = serde_json::to_string(&(profile.endpoint(true), &profile.user, "test-only"))?;
    store_file(&file, id.into(), &data)?;
    let dest = path(&file, id);
    assert_eq!(dest.metadata()?.mode() & 0o777, 0o600);
    assert!(read(&profile, Some(&file)).is_ok_and(|s| s == "test-only"));
    assert!(store_file(&file, id.into(), &data).is_err());
    let mut changed = profile;
    changed.port = 1;
    assert!(read(&changed, Some(&file)).is_err());
    retire(id, Some(&file));
    std::fs::remove_dir(directory)?;
    Ok(())
}
