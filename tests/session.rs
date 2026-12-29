//! Exercise standalone modes without a desktop, session bus or login daemon.
use std::{fs, process::Command};

#[test]
fn greeter_requires_a_daemon_before_opening_wayland() {
    let output = Command::new(env!("CARGO_BIN_EXE_micarail"))
        .env_clear()
        .arg("--greeter")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("greetd"));
}

#[test]
fn missing_locker_never_reports_success_or_leaves_an_image() {
    let runtime = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!("lock-test-{}", std::process::id()));
    fs::create_dir(&runtime).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_micarail"))
        .env_clear()
        .env("PATH", &runtime)
        .env("XDG_RUNTIME_DIR", &runtime)
        .arg("--lock")
        .output()
        .unwrap();
    assert!(!result.status.success());
    fs::remove_dir(runtime).unwrap();
}
