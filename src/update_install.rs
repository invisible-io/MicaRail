//! Install an explicitly selected official release without executing downloaded scripts.
use semver::Version;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub const ASSET: &str = "micarail-linux-x86_64";
const RELEASES: &str = "https://github.com/invisible-io/MicaRail/releases/download";
const ASSET_LIMIT: u64 = 128 * 1024 * 1024;
// A locally built debug executable may be larger than a stripped release.
const INSTALLED_LIMIT: u64 = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Downloading,
    Verifying,
    Installing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Download,
    Integrity,
    Version,
    Unsupported,
    Busy,
    Storage,
    Recovery,
}

impl Failure {
    pub fn message(self) -> &'static str {
        match self {
            Self::Download => "Update download failed. Check your connection and curl.",
            Self::Integrity => "Update checksum verification failed.",
            Self::Version => "The release version does not match.",
            Self::Unsupported => "Use an installed MicaRail binary to update.",
            Self::Busy => "Another update is in progress.",
            Self::Storage => "Could not install the update. Check installation permissions.",
            Self::Recovery => "Update interrupted. A recovery backup was retained.",
        }
    }
}

type Result<T> = std::result::Result<T, Failure>;

pub fn newer(version: &Version) -> bool {
    version.build.is_empty()
        && version.to_string().len() <= 64
        && Version::parse(crate::VERSION).is_ok_and(|local| version.cmp_precedence(&local).is_gt())
}

pub fn download(url: &str, limit: u64, timeout: u32, out: &mut dyn Write) -> Result<()> {
    let mut child = Command::new("curl")
        .args([
            "-q",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "15",
            "--max-time",
        ])
        .arg(timeout.to_string())
        .args(["--max-filesize"])
        .arg(limit.to_string())
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Failure::Download)?;
    let copied = if let Some(stdout) = child.stdout.take() {
        io::copy(&mut stdout.take(limit + 1), out)
    } else {
        Err(io::Error::other("Missing curl output"))
    };
    if !matches!(copied, Ok(size) if size <= limit) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(Failure::Download);
    }
    if child.wait().is_ok_and(|s| s.success()) {
        Ok(())
    } else {
        Err(Failure::Download)
    }
}

fn checksum(data: &[u8], name: &str) -> Result<String> {
    let text = std::str::from_utf8(data).map_err(|_| Failure::Integrity)?;
    let (hash, actual) = text
        .strip_suffix('\n')
        .and_then(|line| line.split_once("  "))
        .ok_or(Failure::Integrity)?;
    if actual != name || hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Failure::Integrity);
    }
    Ok(hash.to_ascii_lowercase())
}

fn open_regular(path: &Path, limit: u64) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| Failure::Storage)?;
    let metadata = file.metadata().map_err(|_| Failure::Storage)?;
    if !metadata.is_file() || metadata.len() > limit {
        return Err(Failure::Integrity);
    }
    Ok(file)
}

fn sha256(path: &Path) -> Result<String> {
    let input = open_regular(path, ASSET_LIMIT)?;
    let output = Command::new("sha256sum")
        .stdin(Stdio::from(input))
        .stderr(Stdio::null())
        .output()
        .map_err(|_| Failure::Integrity)?;
    if !output.status.success() {
        return Err(Failure::Integrity);
    }
    checksum(&output.stdout, "-")
}

fn verify_binary(path: &Path, version: &Version, limit: u64) -> Result<()> {
    let mut file = open_regular(path, limit)?;
    let mut header = [0; 64];
    file.read_exact(&mut header)
        .map_err(|_| Failure::Integrity)?;
    if &header[..6] != b"\x7fELF\x02\x01"
        || !matches!(u16::from_le_bytes([header[16], header[17]]), 2 | 3)
        || u16::from_le_bytes([header[18], header[19]]) != 62
    {
        return Err(Failure::Integrity);
    }
    // Do not execute a downloaded binary to ask for its version. Every build
    // from the in-app updater onwards carries the same --version marker.
    let marker = format!("MicaRail version: {version}\n");
    let needle = marker.as_bytes();
    file.seek(SeekFrom::Start(0))
        .map_err(|_| Failure::Storage)?;
    let mut buffer = vec![0; 65536 + needle.len()];
    let mut kept = 0;
    loop {
        let n = file
            .read(&mut buffer[kept..])
            .map_err(|_| Failure::Storage)?;
        if n == 0 {
            return Err(Failure::Version);
        }
        let used = kept + n;
        if buffer[..used].windows(needle.len()).any(|w| w == needle) {
            return Ok(());
        }
        kept = used.min(needle.len().saturating_sub(1));
        buffer.copy_within(used - kept..used, 0);
    }
}

fn regular(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(Some(metadata)),
        Ok(_) => Err(Failure::Unsupported),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Failure::Storage),
    }
}

pub fn installed_path() -> Result<PathBuf> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err(Failure::Unsupported);
    }
    let bin = std::env::var_os("MICARAIL_BIN_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/bin")))
        .ok_or(Failure::Unsupported)?;
    let path = bin.join("micarail");
    if !bin.is_absolute()
        || bin.canonicalize().ok().as_deref() != Some(bin.as_path())
        || std::env::current_exe().ok().as_deref() != Some(path.as_path())
        || regular(&path)?.is_none()
    {
        return Err(Failure::Unsupported);
    }
    Ok(path)
}

struct Stage {
    dir: PathBuf,
    keep: bool,
}

impl Stage {
    fn new(parent: &Path) -> Result<Self> {
        let name = format!(
            ".micarail-update-{}-{}",
            std::process::id(),
            chrono::Local::now().timestamp_micros()
        );
        let dir = parent.join(name);
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&dir)
            .map_err(|_| Failure::Storage)?;
        Ok(Self { dir, keep: false })
    }
    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

fn created(path: &Path, mode: u32) -> Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(path)
        .map_err(|_| Failure::Storage)
}

fn lock(parent: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(parent.join(".micarail-update.lock"))
        .map_err(|_| Failure::Storage)?;
    if !file.metadata().map_err(|_| Failure::Storage)?.is_file() {
        return Err(Failure::Unsupported);
    }
    file.try_lock().map_err(|_| Failure::Busy)?;
    Ok(file)
}

fn same_file(left: &fs::Metadata, right: &fs::Metadata) -> bool {
    left.dev() == right.dev()
        && left.ino() == right.ino()
        && left.len() == right.len()
        && left.mtime() == right.mtime()
        && left.mtime_nsec() == right.mtime_nsec()
        && left.uid() == right.uid()
        && left.gid() == right.gid()
        && left.mode() == right.mode()
}

fn unchanged(path: &Path, expected: &Option<fs::Metadata>) -> Result<bool> {
    let current = regular(path)?;
    Ok(match (current, expected) {
        (None, None) => true,
        (Some(current), Some(expected)) => same_file(&current, expected),
        _ => false,
    })
}

fn remember(path: &Path, copy: &Path, owner: u32) -> Result<Option<fs::Metadata>> {
    let Some(metadata) = regular(path)? else {
        return Ok(None);
    };
    if metadata.uid() != owner {
        return Err(Failure::Unsupported);
    }
    fs::hard_link(path, copy).map_err(|_| Failure::Storage)?;
    Ok(Some(metadata))
}

fn restore(path: &Path, copy: &Path, existed: bool) -> io::Result<()> {
    if existed {
        fs::rename(copy, path)
    } else {
        fs::remove_file(path)
    }
}

/// Fetch exact tagged assets, verify them, and replace only the selected
/// per-user executable. The transport is injectable for offline tests.
fn install_at(
    executable: &Path,
    version: &Version,
    mut fetch: impl FnMut(&str, u64, u32, &mut dyn Write) -> Result<()>,
    mut progress: impl FnMut(Phase),
    mut replace: impl FnMut(&Path, &Path) -> io::Result<()>,
) -> Result<()> {
    if !newer(version) {
        return Err(Failure::Version);
    }
    let parent = executable.parent().ok_or(Failure::Unsupported)?;
    if executable.file_name().and_then(|n| n.to_str()) != Some("micarail")
        || parent.canonicalize().ok().as_deref() != Some(parent)
    {
        return Err(Failure::Unsupported);
    }
    let _lock = lock(parent)?;
    let old = regular(executable)?.ok_or(Failure::Unsupported)?;
    let mode = old.permissions().mode() & 0o7777;
    if mode & 0o111 == 0 || mode & 0o7000 != 0 {
        return Err(Failure::Unsupported);
    }
    // A second process or external installer may already have updated this path.
    let local = Version::parse(crate::VERSION).map_err(|_| Failure::Version)?;
    verify_binary(executable, &local, INSTALLED_LIMIT)?;
    let mut stage = Stage::new(parent)?;
    let fresh = stage.path("binary");
    let mut output = created(&fresh, mode)?;
    let staged = output.metadata().map_err(|_| Failure::Storage)?;
    if staged.uid() != old.uid() || staged.gid() != old.gid() {
        return Err(Failure::Unsupported);
    }
    // Set permissions only on the new private staging file, never on the old executable.
    output
        .set_permissions(fs::Permissions::from_mode(mode))
        .map_err(|_| Failure::Storage)?;
    let url = format!("{RELEASES}/v{version}/{ASSET}");
    progress(Phase::Downloading);
    let mut expected = Vec::new();
    fetch(&format!("{url}.sha256"), 256, 20, &mut expected)?;
    let expected = checksum(&expected, ASSET)?;
    fetch(&url, ASSET_LIMIT, 180, &mut output)?;
    output.sync_all().map_err(|_| Failure::Storage)?;
    drop(output);
    progress(Phase::Verifying);
    if sha256(&fresh)? != expected {
        return Err(Failure::Integrity);
    }
    verify_binary(&fresh, version, ASSET_LIMIT)?;

    let backup = parent.join("micarail.previous");
    let record = parent.join(".micarail-version");
    let old_backup = stage.path("old-backup");
    let old_record = stage.path("old-record");
    let previous_backup = remember(&backup, &old_backup, old.uid())?;
    let previous_record = remember(&record, &old_record, old.uid())?;
    let rollback = stage.path("old-binary");
    let next_backup = stage.path("backup");
    let next_record = stage.path("record");
    if !regular(executable)?.is_some_and(|meta| same_file(&old, &meta)) {
        return Err(Failure::Busy);
    }
    fs::hard_link(executable, &rollback).map_err(|_| Failure::Storage)?;
    fs::hard_link(&rollback, &next_backup).map_err(|_| Failure::Storage)?;
    let mut record_file = created(&next_record, 0o600)?;
    writeln!(record_file, "{version} release {expected}").map_err(|_| Failure::Storage)?;
    record_file.sync_all().map_err(|_| Failure::Storage)?;
    drop(record_file);
    let dir = File::open(parent).map_err(|_| Failure::Storage)?;
    let new_binary = regular(&fresh)?;
    let new_backup = regular(&next_backup)?;
    let new_record = regular(&next_record)?;
    let mut binary_changed = false;
    let mut backup_changed = false;
    let mut record_changed = false;
    if !unchanged(executable, &Some(old))? {
        return Err(Failure::Busy);
    }
    progress(Phase::Installing);
    let committed = (|| -> Result<()> {
        if !unchanged(&backup, &previous_backup)? || !unchanged(&record, &previous_record)? {
            return Err(Failure::Busy);
        }
        // Publish and sync the conventional rollback executable first. Even if
        // the process stops between renames, the old binary remains accessible.
        replace(&next_backup, &backup).map_err(|_| Failure::Storage)?;
        backup_changed = true;
        dir.sync_all().map_err(|_| Failure::Storage)?;
        if !unchanged(executable, &new_backup)? {
            return Err(Failure::Busy);
        }
        replace(&fresh, executable).map_err(|_| Failure::Storage)?;
        binary_changed = true;
        if !unchanged(&record, &previous_record)? {
            return Err(Failure::Busy);
        }
        replace(&next_record, &record).map_err(|_| Failure::Storage)?;
        record_changed = true;
        dir.sync_all().map_err(|_| Failure::Storage)?;
        Ok(())
    })();
    if let Err(error) = committed {
        // Leave the previous executable usable on any installation failure.
        let mut restored = true;
        if binary_changed {
            restored &= unchanged(executable, &new_binary).unwrap_or(false)
                && fs::rename(&rollback, executable).is_ok();
        }
        if backup_changed {
            restored &= unchanged(&backup, &new_backup).unwrap_or(false)
                && restore(&backup, &old_backup, previous_backup.is_some()).is_ok();
        }
        if record_changed {
            restored &= unchanged(&record, &new_record).unwrap_or(false)
                && restore(&record, &old_record, previous_record.is_some()).is_ok();
        }
        restored &= dir.sync_all().is_ok();
        if !restored {
            stage.keep = true;
            return Err(Failure::Recovery);
        }
        return Err(error);
    }
    Ok(())
}

pub fn install(version: &Version, progress: impl FnMut(Phase)) -> Result<()> {
    install_at(
        &installed_path()?,
        version,
        download,
        progress,
        |from, to| fs::rename(from, to),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fake(version: &str) -> Vec<u8> {
        let mut data = vec![0; 64];
        data[..6].copy_from_slice(b"\x7fELF\x02\x01");
        data[16] = 3;
        data[18] = 62;
        data.extend(format!("MicaRail version: {version}\n").bytes());
        data
    }
    fn fixture() -> Stage {
        let dir = PathBuf::from("target").canonicalize().unwrap();
        Stage::new(&dir).unwrap()
    }

    #[test]
    fn checksum_requires_the_exact_asset_name() {
        let hash = "a".repeat(64);
        assert_eq!(
            checksum(format!("{hash}  {ASSET}\n").as_bytes(), ASSET),
            Ok(hash.clone())
        );
        assert!(checksum(format!("{hash}  another\n").as_bytes(), ASSET).is_err());
        assert!(checksum(format!("{hash}  {ASSET}\nextra\n").as_bytes(), ASSET).is_err());
    }

    #[test]
    fn large_installed_debug_binary_does_not_relax_download_limit() {
        let area = fixture();
        let path = area.path("micarail");
        let mut file = created(&path, 0o700).unwrap();
        file.write_all(&fake(crate::VERSION)).unwrap();
        // Sparse padding keeps this regression cheap even on a small disk.
        file.set_len(ASSET_LIMIT + 1).unwrap();
        let version = Version::parse(crate::VERSION).unwrap();
        assert_eq!(verify_binary(&path, &version, INSTALLED_LIMIT), Ok(()));
        assert_eq!(
            verify_binary(&path, &version, ASSET_LIMIT),
            Err(Failure::Integrity)
        );
        assert_eq!(sha256(&path), Err(Failure::Integrity));
        file.set_len(INSTALLED_LIMIT + 1).unwrap();
        assert_eq!(
            verify_binary(&path, &version, INSTALLED_LIMIT),
            Err(Failure::Integrity)
        );
    }

    #[test]
    fn install_rejects_wrong_checksum_or_version_and_preserves_existing_binary() {
        let area = fixture();
        let exe = area.path("micarail");
        let original = fake(crate::VERSION);
        let mut file = created(&exe, 0o700).unwrap();
        file.write_all(&original).unwrap();
        drop(file);
        let target = Version::parse("9.0.0-beta").unwrap();
        let wrong = fake("9.0.1-beta");
        let artifact = area.path("fixture");
        fs::write(&artifact, &wrong).unwrap();
        let hash = sha256(&artifact).unwrap();
        for (claimed, expected) in [
            ("a".repeat(64), Failure::Integrity),
            (hash, Failure::Version),
        ] {
            let result = install_at(
                &exe,
                &target,
                |url, _, _, output| {
                    if url.ends_with(".sha256") {
                        output
                            .write_all(format!("{claimed}  {ASSET}\n").as_bytes())
                            .unwrap();
                    } else {
                        output.write_all(&wrong).unwrap();
                    }
                    Ok(())
                },
                |_| {},
                |from, to| fs::rename(from, to),
            );
            assert_eq!(result, Err(expected));
            assert_eq!(fs::read(&exe).unwrap(), original);
            assert!(!area.path("micarail.previous").exists());
        }
    }

    #[test]
    fn install_uses_exact_tag_and_keeps_verified_backup_and_version_record() {
        let area = fixture();
        let exe = area.path("micarail");
        let original = fake(crate::VERSION);
        let mut file = created(&exe, 0o700).unwrap();
        file.write_all(&original).unwrap();
        drop(file);
        let target = Version::parse("9.0.0-beta").unwrap();
        let new = fake(&target.to_string());
        let artifact = area.path("fixture");
        fs::write(&artifact, &new).unwrap();
        let hash = sha256(&artifact).unwrap();
        let mut phases = Vec::new();
        let result = install_at(
            &exe,
            &target,
            |url, _, _, output| {
                assert!(url.starts_with(&format!("{RELEASES}/v{target}/{ASSET}")));
                if url.ends_with(".sha256") {
                    output
                        .write_all(format!("{hash}  {ASSET}\n").as_bytes())
                        .unwrap();
                } else {
                    output.write_all(&new).unwrap();
                }
                Ok(())
            },
            |phase| phases.push(phase),
            |from, to| fs::rename(from, to),
        );
        assert_eq!(result, Ok(()));
        assert_eq!(fs::read(&exe).unwrap(), new);
        assert_eq!(fs::read(area.path("micarail.previous")).unwrap(), original);
        assert_eq!(
            fs::read_to_string(area.path(".micarail-version")).unwrap(),
            format!("{target} release {hash}\n")
        );
        assert_eq!(exe.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(
            phases,
            [Phase::Downloading, Phase::Verifying, Phase::Installing]
        );
        assert_eq!(
            install_at(
                &exe,
                &target,
                |_, _, _, _| panic!("downloaded again"),
                |_| {},
                |from, to| fs::rename(from, to)
            ),
            Err(Failure::Version)
        );
    }

    #[test]
    fn update_lock_and_non_file_destinations_are_rejected() {
        let area = fixture();
        let held = lock(&area.dir).unwrap();
        assert!(matches!(lock(&area.dir), Err(Failure::Busy)));
        drop(held);
        let executable = area.path("micarail");
        std::os::unix::fs::symlink(area.path("other"), &executable).unwrap();
        let target = Version::parse("9.0.0-beta").unwrap();
        assert_eq!(
            install_at(
                &executable,
                &target,
                |_, _, _, _| panic!("downloaded"),
                |_| {},
                |from, to| fs::rename(from, to)
            ),
            Err(Failure::Unsupported)
        );
    }
    #[test]
    fn failure_after_binary_publication_restores_old_binary_backup_and_record() {
        let area = fixture();
        let exe = area.path("micarail");
        let original = fake(crate::VERSION);
        let mut file = created(&exe, 0o700).unwrap();
        file.write_all(&original).unwrap();
        drop(file);
        fs::write(area.path("micarail.previous"), b"prior rollback").unwrap();
        fs::write(area.path(".micarail-version"), b"prior record").unwrap();
        let target = Version::parse("9.0.0-beta").unwrap();
        let new = fake(&target.to_string());
        let fixture = area.path("fixture");
        fs::write(&fixture, &new).unwrap();
        let hash = sha256(&fixture).unwrap();
        let result = install_at(
            &exe,
            &target,
            |url, _, _, output| {
                if url.ends_with(".sha256") {
                    output
                        .write_all(format!("{hash}  {ASSET}\n").as_bytes())
                        .unwrap();
                } else {
                    output.write_all(&new).unwrap();
                }
                Ok(())
            },
            |_| {},
            |from, to| {
                if to.file_name().and_then(|n| n.to_str()) == Some(".micarail-version") {
                    return Err(io::Error::other("synthetic record failure"));
                }
                fs::rename(from, to)
            },
        );
        assert_eq!(result, Err(Failure::Storage));
        assert_eq!(fs::read(&exe).unwrap(), original);
        assert_eq!(
            fs::read(area.path("micarail.previous")).unwrap(),
            b"prior rollback"
        );
        assert_eq!(
            fs::read(area.path(".micarail-version")).unwrap(),
            b"prior record"
        );
    }
}
