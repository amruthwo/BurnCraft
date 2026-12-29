//! Keeps the computer from going to sleep while a job is running: a sleeping computer sends nothing, and the
//! laser may stop with the beam on. (In the browser, `laser_web` holds a screen wake lock instead.)
//! The screen may still switch off, and closing a laptop's lid or pressing its power button still sleeps it.

/// The request to stay awake. Dropping it lets the computer sleep again.
pub struct Awake {
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    _until_dropped: std::sync::mpsc::Sender<()>,
    #[cfg(target_os = "macos")]
    caffeinate: Option<std::process::Child>,
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
impl Awake {
    pub fn new() -> Awake {
        // on its own thread: the system bus may take a moment to answer
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            let held = linux::hold();
            if let Err(e) = &held {
                eprintln!("could not keep the computer awake during the job: {e}");
            }
            let _ = rx.recv();
        });
        Awake { _until_dropped: tx }
    }
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod linux {
    use std::collections::HashMap;
    use zbus::{blocking::Connection, zvariant::{OwnedFd, OwnedObjectPath, Value}};

    /// Holds for as long as it exists.
    pub enum Held {
        /// logind lets go when the file is closed.
        Login(#[allow(dead_code)] OwnedFd),
        /// The desktop portal lets go when the connection ends.
        Portal(#[allow(dead_code)] Connection),
    }

    const WHY: &str = "A laser job is running";

    pub fn hold() -> zbus::Result<Held> {
        login().or_else(|e| portal().map_err(|_| e))
    }

    fn login() -> zbus::Result<Held> {
        let r = Connection::system()?.call_method(Some("org.freedesktop.login1"), "/org/freedesktop/login1", Some("org.freedesktop.login1.Manager"), "Inhibit", &("sleep:idle", "BurnCraft", WHY, "block"))?;
        Ok(Held::Login(r.body().deserialize()?))
    }

    /// Inside Flatpak, where logind can't be reached.
    fn portal() -> zbus::Result<Held> {
        const SUSPEND: u32 = 4;
        const IDLE: u32 = 8;
        let c = Connection::session()?;
        let options = HashMap::from([("reason", Value::from(WHY))]);
        let r = c.call_method(Some("org.freedesktop.portal.Desktop"), "/org/freedesktop/portal/desktop", Some("org.freedesktop.portal.Inhibit"), "Inhibit", &("", SUSPEND | IDLE, options))?;
        r.body().deserialize::<OwnedObjectPath>()?;
        Ok(Held::Portal(c))
    }
}

#[cfg(target_os = "windows")]
mod windows {
    #[link(name = "kernel32")]
    extern "system" {
        fn SetThreadExecutionState(flags: u32) -> u32;
    }
    const CONTINUOUS: u32 = 0x8000_0000;
    const SYSTEM_REQUIRED: u32 = 1;

    /// Stays in effect for the calling thread (the window's) until it is called again.
    pub fn stay_awake(on: bool) {
        // SAFETY: a plain call with flags; it takes no pointers
        unsafe { SetThreadExecutionState(if on { CONTINUOUS | SYSTEM_REQUIRED } else { CONTINUOUS }) };
    }
}

#[cfg(target_os = "windows")]
impl Awake {
    pub fn new() -> Awake {
        windows::stay_awake(true);
        Awake {}
    }
}

#[cfg(target_os = "windows")]
impl Drop for Awake {
    fn drop(&mut self) {
        windows::stay_awake(false);
    }
}

#[cfg(target_os = "macos")]
impl Awake {
    pub fn new() -> Awake {
        // macOS's own tool; -w: it also ends when BurnCraft does
        let caffeinate = std::process::Command::new("/usr/bin/caffeinate").args(["-i", "-s", "-w", &std::process::id().to_string()]).spawn().ok();
        Awake { caffeinate }
    }
}

#[cfg(target_os = "macos")]
impl Drop for Awake {
    fn drop(&mut self) {
        if let Some(c) = &mut self.caffeinate {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "freebsd", target_os = "windows", target_os = "macos")))]
impl Awake {
    pub fn new() -> Awake {
        Awake {}
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    /// Needs a desktop's system bus: `cargo test awake -- --ignored`.
    #[test]
    #[ignore]
    fn logind_knows_until_it_is_dropped() {
        let listed = || String::from_utf8_lossy(&std::process::Command::new("systemd-inhibit").arg("--list").output().unwrap().stdout).contains("BurnCraft");
        let wait = || std::thread::sleep(std::time::Duration::from_millis(700));
        let a = super::Awake::new();
        wait();
        assert!(listed());
        drop(a);
        wait();
        assert!(!listed());
    }
}
