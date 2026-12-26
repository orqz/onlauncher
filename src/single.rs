//! Only one onlauncher runs at a time. Starting it again brings the first one back.
use onlauncher_core::data_dir;
use std::{
    fs::File,
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    time::Duration,
};

const LOCK: &str = "running.lock";
const PORT: &str = "running.port";
const SHOW: &[u8] = b"onlauncher: show";

/// Held for as long as onlauncher runs. The system lets go of the lock, even after a crash.
pub struct Bell {
    _lock: Option<File>,
    listener: Option<TcpListener>,
}

/// None when another onlauncher is running, which was asked to show itself.
pub fn claim() -> Option<Bell> {
    let _ = std::fs::create_dir_all(data_dir());
    let lock = match File::create(data_dir().join(LOCK)) {
        Ok(file) => match file.try_lock() {
            Ok(()) => Some(file),
            Err(std::fs::TryLockError::WouldBlock) => {
                ring();
                return None;
            }
            // Some network drives have no locks. Two copies are better than none.
            Err(_) => None,
        },
        Err(_) => None,
    };
    let listener = lock.as_ref().and_then(|_| listen().ok());
    Some(Bell { _lock: lock, listener })
}

/// Reachable from this computer only.
fn listen() -> std::io::Result<TcpListener> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    std::fs::write(data_dir().join(PORT), listener.local_addr()?.port().to_string())?;
    Ok(listener)
}

fn ring() {
    // The first one may be starting at this very moment.
    for _ in 0..20 {
        let port = std::fs::read_to_string(data_dir().join(PORT)).ok().and_then(|text| text.trim().parse::<u16>().ok());
        let stream = port.and_then(|port| TcpStream::connect((Ipv4Addr::LOCALHOST, port)).ok());
        if stream.is_some_and(|mut stream| stream.write_all(SHOW).is_ok()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

impl Bell {
    /// Calls `show` on its own thread whenever onlauncher is started again.
    pub fn listen(&mut self, show: impl Fn() + Send + 'static) {
        let Some(listener) = self.listener.take() else { return };
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                let mut said = [0; SHOW.len()];
                if stream.read_exact(&mut said).is_ok() && said == SHOW {
                    show();
                }
            }
        });
    }
}
