//! Accepts phones on the local network and turns each one into a gamepad.
//!
//! Protocol: WebSocket on `/<token>`. Phone sends 8 bytes of input, at least every 100 ms.
//! PC sends 2 bytes (strong, weak) when a game changes rumble.

use std::io::{self, ErrorKind};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::{Message, protocol::WebSocketConfig};

#[cfg_attr(target_os = "linux", path = "pad_linux.rs")]
#[cfg_attr(windows, path = "pad_windows.rs")]
#[cfg_attr(target_os = "macos", path = "pad_macos.rs")]
mod pad;

pub const PORT: u16 = 8000;
pub const MAX_PLAYERS: usize = 4; // XInput's limit

pub type Error = Box<dyn std::error::Error + Send + Sync>;

/// One snapshot of the controller.
/// `buttons` bits: cross circle square triangle L1 R1 share options home L3 R3 up down left right.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Input {
    pub buttons: u16,
    /// lx, ly, rx, ry in -127..=127, positive is right/down.
    pub sticks: [i8; 4],
    /// l2, r2
    pub triggers: [u8; 2],
}

impl Input {
    pub fn decode(p: &[u8]) -> Option<Self> {
        let p: &[u8; 8] = p.try_into().ok()?;
        Some(Self {
            buttons: u16::from_le_bytes([p[0], p[1]]),
            sticks: std::array::from_fn(|i| (p[2 + i] as i8).max(-127)),
            triggers: [p[6], p[7]],
        })
    }

    pub fn pressed(&self, bit: usize) -> bool {
        self.buttons >> bit & 1 == 1
    }
}

#[derive(Default)]
struct Shared {
    players: AtomicUsize,
    error: Mutex<Option<String>>,
}

pub struct Server {
    pub port: u16,
    /// Secret carried by the QR code, so others on the network cannot control this PC.
    pub token: String,
    shared: Arc<Shared>,
}

impl Server {
    pub fn start() -> Result<Self, Error> {
        let mut raw = [0u8; 8];
        getrandom::fill(&mut raw).map_err(|e| e.to_string())?;
        let token = format!("{:016x}", u64::from_le_bytes(raw));

        let listener = TcpListener::bind(("0.0.0.0", PORT)).or_else(|_| TcpListener::bind(("0.0.0.0", 0)))?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared::default());

        let (s, path) = (shared.clone(), format!("/{token}"));
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (s, path) = (s.clone(), path.clone());
                thread::spawn(move || serve(stream, &path, &s));
            }
        });
        Ok(Self { port, token, shared })
    }

    /// The text encoded in the QR code.
    pub fn code(&self, ip: &str) -> String {
        format!("phonepad://{ip}:{}/{}", self.port, self.token)
    }

    pub fn players(&self) -> usize {
        self.shared.players.load(SeqCst)
    }

    /// Why the last gamepad could not be created, if it could not.
    pub fn error(&self) -> Option<String> {
        self.shared.error.lock().unwrap().clone()
    }
}

/// Holds a player slot until dropped, even if the connection thread panics.
struct Slot<'a>(&'a AtomicUsize);
impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}

fn would_block(e: &tungstenite::Error) -> bool {
    matches!(e, tungstenite::Error::Io(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted))
}

fn serve(stream: TcpStream, path: &str, shared: &Shared) {
    // Anything that fails before the token is verified is ignored: it is not one of our phones.
    let setup = || -> io::Result<()> {
        stream.set_nonblocking(false)?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(Duration::from_secs(3)))?;
        stream.set_write_timeout(Some(Duration::from_secs(3)))
    };
    if setup().is_err() {
        return;
    }
    #[allow(clippy::result_large_err)] // signature fixed by tungstenite
    let check = |req: &Request, res: Response| {
        if req.uri().path() == path {
            Ok(res)
        } else {
            let mut no = ErrorResponse::new(None);
            *no.status_mut() = tungstenite::http::StatusCode::FORBIDDEN;
            Err(no)
        }
    };
    let config = WebSocketConfig::default().max_message_size(Some(64)).max_frame_size(Some(64));
    let Ok(mut ws) = tungstenite::accept_hdr_with_config(stream, check, Some(config)) else { return };

    let before = shared.players.fetch_add(1, SeqCst);
    let _slot = Slot(&shared.players);
    if before >= MAX_PLAYERS {
        return;
    }

    let result = (|| -> Result<(), Error> {
        let mut pad = pad::Pad::new()?; // unplugged and released when dropped
        *shared.error.lock().unwrap() = None;
        ws.get_ref().set_nonblocking(true)?;
        let mut heard = Instant::now();
        // The phone sends at least every 100 ms; a second of silence means it is gone.
        while heard.elapsed() < Duration::from_secs(1) {
            loop {
                match ws.read() {
                    Ok(Message::Binary(data)) => {
                        if let Some(input) = Input::decode(&data) {
                            pad.apply(&input)?;
                            heard = Instant::now();
                        }
                    }
                    Ok(Message::Close(_)) => return Ok(()),
                    Ok(_) => {}
                    Err(e) if would_block(&e) => break,
                    Err(_) => return Ok(()), // phone left
                }
            }
            if let Some((strong, weak)) = pad.rumble()? {
                match ws.send(Message::binary(vec![strong, weak])) {
                    Err(e) if !would_block(&e) => return Ok(()),
                    _ => {}
                }
            }
            thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    })();
    if let Err(e) = result {
        *shared.error.lock().unwrap() = Some(e.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::Input;

    #[test]
    fn decodes() {
        let i = Input::decode(&[0b100, 0b0100_1000, 0x80, 127, 0, 0, 255, 0]).unwrap();
        assert!(i.pressed(2) && i.pressed(11) && i.pressed(14));
        assert_eq!(i.buttons.count_ones(), 3);
        assert_eq!(i.sticks, [-127, 127, 0, 0]);
        assert_eq!(i.triggers, [255, 0]);
        assert!(Input::decode(&[0; 7]).is_none());
        assert!(Input::decode(&[0; 9]).is_none());
    }
}
