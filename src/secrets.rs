//! The AI key, kept in the system's password store: Windows Credential Manager, the macOS keychain, or the
//! Secret Service on Linux and FreeBSD (GNOME Keyring, KWallet, KeePassXC). Reading or writing it may bring up
//! the system's own unlock window, so it never happens on the interface's thread.

#[cfg(not(target_arch = "wasm32"))]
const SERVICE: &str = "org.burncraft.BurnCraft";
#[cfg(not(target_arch = "wasm32"))]
const AI_KEY: &str = "ai-api-key";

#[cfg(not(target_arch = "wasm32"))]
fn entry(name: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, name).map_err(|e| e.to_string())
}

/// Save a secret (an empty one is removed), and read it back to be sure it's there.
#[cfg(not(target_arch = "wasm32"))]
fn put(name: &str, secret: &str) -> Result<(), String> {
    let e = entry(name)?;
    if secret.is_empty() {
        return match e.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        };
    }
    e.set_password(secret).map_err(|e| e.to_string())?;
    match entry(name)?.get_password() {
        Ok(s) if s == secret => Ok(()),
        Ok(_) => Err("the store gave back something else".into()),
        Err(e) => Err(e.to_string()),
    }
}

/// The saved AI key.
#[cfg(not(target_arch = "wasm32"))]
pub fn ai_key() -> Result<String, String> {
    entry(AI_KEY)?.get_password().map_err(|e| e.to_string())
}

/// A key on its way to the password store.
pub struct Saving {
    pub key: String,
    done: std::sync::mpsc::Receiver<Result<(), String>>,
}

impl Saving {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn start(key: String, ctx: Option<egui::Context>) -> Saving {
        let (tx, done) = std::sync::mpsc::channel();
        let k = key.clone();
        std::thread::spawn(move || {
            let _ = tx.send(put(AI_KEY, &k));
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
        Saving { key, done }
    }
    /// How it went, once it's known.
    pub fn result(&self) -> Option<Result<(), String>> {
        use std::sync::mpsc::TryRecvError;
        match self.done.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("stopped".into())),
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    /// Needs a password store that is unlocked: `cargo test password_store -- --ignored`
    #[test]
    #[ignore]
    fn the_password_store_keeps_and_forgets_a_key() {
        let name = "test-key";
        super::put(name, "sk-test 1").unwrap();
        super::put(name, "sk-test 2").unwrap();
        assert_eq!(super::entry(name).unwrap().get_password().unwrap(), "sk-test 2");
        super::put(name, "").unwrap();
        assert!(super::entry(name).unwrap().get_password().is_err());
        super::put(name, "").unwrap();
    }
}
