//! Where the private D-Bus address of the running IBus service is written.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Address files hold a comment and three short lines.
const MAX_ADDRESS_FILE_BYTES: u64 = 16 * 1024;
const MACHINE_ID_FILES: [&str; 2] = ["/etc/machine-id", "/var/lib/dbus/machine-id"];

/// Whether an input method service runs in this desktop session.
pub fn is_available() -> bool {
    !addresses().is_empty()
}

/// The addresses the service of this session can listen on, the most likely one first.
pub fn addresses() -> Vec<String> {
    if let Some(address) = variable("IBUS_ADDRESS") {
        return vec![address];
    }
    let Some(folder) = config_folder() else {
        return Vec::new();
    };
    let Some(machine) = machine_id() else {
        return Vec::new();
    };
    address_file_names(
        &machine,
        variable("WAYLAND_DISPLAY").as_deref(),
        variable("DISPLAY").as_deref(),
    )
    .iter()
    .filter_map(|name| read_address(&folder.join("ibus/bus").join(name)))
    .collect()
}

fn variable(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

fn config_folder() -> Option<PathBuf> {
    variable("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(PathBuf::from(variable("HOME")?).join(".config")))
}

fn machine_id() -> Option<String> {
    MACHINE_ID_FILES
        .iter()
        .find_map(|path| fs::read_to_string(path).ok())
        .map(|id| id.trim().to_owned())
        .filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric()))
}

/// The service names its file after the machine and the display it serves.
fn address_file_names(machine: &str, wayland: Option<&str>, display: Option<&str>) -> Vec<String> {
    let wayland = wayland
        .and_then(|name| Path::new(name).file_name()?.to_str())
        .map(|name| format!("{machine}-unix-{name}"));
    let display = display.and_then(|display| {
        let (host, screen) = display.rsplit_once(':')?;
        let number = screen.split('.').next()?;
        let host = if host.is_empty() { "unix" } else { host };
        let valid = !number.is_empty()
            && number.bytes().all(|byte| byte.is_ascii_digit())
            && !host.contains('/');
        valid.then(|| format!("{machine}-{host}-{number}"))
    });
    wayland.into_iter().chain(display).collect()
}

fn read_address(path: &Path) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_ADDRESS_FILE_BYTES {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    text.lines()
        .find_map(|line| line.strip_prefix("IBUS_ADDRESS="))
        .map(|address| address.trim().to_owned())
        .filter(|address| !address.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wayland_session_is_looked_up_before_its_x_display() {
        assert_eq!(
            address_file_names("abc", Some("wayland-0"), Some(":0")),
            ["abc-unix-wayland-0", "abc-unix-0"]
        );
        assert_eq!(
            address_file_names("abc", Some("/run/user/1000/wayland-1"), None),
            ["abc-unix-wayland-1"]
        );
    }

    #[test]
    fn an_x_display_names_its_host_and_number_without_the_screen() {
        assert_eq!(
            address_file_names("abc", None, Some(":1.0")),
            ["abc-unix-1"]
        );
        assert_eq!(
            address_file_names("abc", None, Some("host:10")),
            ["abc-host-10"]
        );
        for invalid in ["", "nothing", ":", ":a", "../x:0"] {
            assert!(
                address_file_names("abc", None, Some(invalid)).is_empty(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn the_address_is_read_from_its_line() {
        let path = env::temp_dir().join(format!("ganbaru-ibus-address-{}", std::process::id()));
        fs::write(
            &path,
            "# comment\nIBUS_ADDRESS=unix:path=/tmp/x,guid=1\nIBUS_DAEMON_PID=2\n",
        )
        .expect("writes");
        assert_eq!(
            read_address(&path).as_deref(),
            Some("unix:path=/tmp/x,guid=1")
        );
        fs::write(&path, "IBUS_DAEMON_PID=2\n").expect("writes");
        assert_eq!(read_address(&path), None);
        fs::remove_file(&path).expect("removes");
        assert_eq!(read_address(&path), None);
    }
}
