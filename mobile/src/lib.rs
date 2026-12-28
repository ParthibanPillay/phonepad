use std::net::{Ipv4Addr, SocketAddrV4, TcpStream};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};
use tauri::ipc::Channel;
use tungstenite::{Message, WebSocket};

/// Messages for the connection thread. Dropping the sender ends the connection.
#[derive(Default)]
struct Link(Mutex<Option<Sender<[u8; 8]>>>);

/// Some((strong, weak)) is a rumble change, None means the connection is gone.
type Event = Option<(u8, u8)>;

/// The QR code is untrusted input: accept only `phonepad://<local ip>:<port>/<16 hex>`.
fn parse(code: &str) -> Option<(SocketAddrV4, &str)> {
    let (addr, token) = code.trim().strip_prefix("phonepad://")?.split_once('/')?;
    let addr: SocketAddrV4 = addr.parse().ok()?;
    let ip: Ipv4Addr = *addr.ip();
    let local = ip.is_private() || ip.is_link_local();
    (local && token.len() == 16 && token.bytes().all(|b| b.is_ascii_hexdigit())).then_some((addr, token))
}

fn run_link(mut ws: WebSocket<TcpStream>, input: Receiver<[u8; 8]>, events: Channel<Event>) {
    let mut last = [0u8; 8];
    let mut sent = Instant::now();
    let blocked = |e: &tungstenite::Error| matches!(e, tungstenite::Error::Io(e) if e.kind() == std::io::ErrorKind::WouldBlock);
    'link: loop {
        // Wakes immediately on input; the timeout only paces rumble and the heartbeat.
        let state = match input.recv_timeout(Duration::from_millis(8)) {
            Ok(state) => Some(state),
            Err(RecvTimeoutError::Timeout) if sent.elapsed() >= Duration::from_millis(100) => Some(last),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return, // replaced or closed by the user
        };
        if let Some(state) = state {
            (last, sent) = (state, Instant::now());
            match ws.send(Message::binary(state.to_vec())) {
                Err(e) if !blocked(&e) => break,
                _ => {}
            }
        }
        loop {
            match ws.read() {
                Ok(Message::Binary(d)) if d.len() == 2 => {
                    let _ = events.send(Some((d[0], d[1])));
                }
                Ok(Message::Close(_)) => break 'link,
                Ok(_) => {}
                Err(e) if blocked(&e) => break,
                Err(_) => break 'link,
            }
        }
    }
    let _ = events.send(None);
}

fn open(code: &str) -> Result<WebSocket<TcpStream>, String> {
    let (addr, token) = parse(code).ok_or("That is not a PhonePad code.")?;
    let timeout = Duration::from_secs(4);
    let unreachable = "Cannot reach the computer. Check that both are on the same network and PhonePad is open.";
    let stream = TcpStream::connect_timeout(&addr.into(), timeout).map_err(|_| unreachable)?;
    stream.set_nodelay(true).map_err(|e| e.to_string())?;
    stream.set_read_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    let (ws, _) = tungstenite::client(format!("ws://{addr}/{token}"), stream)
        .map_err(|_| "The computer refused this code. Scan the one on screen now.")?;
    ws.get_ref().set_nonblocking(true).map_err(|e| e.to_string())?;
    Ok(ws)
}

#[tauri::command(async)]
fn connect(code: String, on_event: Channel<Event>, link: tauri::State<Link>) -> Result<(), String> {
    link.0.lock().unwrap().take(); // end any previous connection
    let ws = open(&code)?;
    let (tx, rx) = channel();
    *link.0.lock().unwrap() = Some(tx);
    thread::spawn(move || run_link(ws, rx, on_event));
    Ok(())
}

#[tauri::command]
fn input(state: [u8; 8], link: tauri::State<Link>) {
    if let Some(tx) = link.0.lock().unwrap().as_ref() {
        let _ = tx.send(state);
    }
}

#[tauri::command]
fn disconnect(link: tauri::State<Link>) {
    link.0.lock().unwrap().take();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_barcode_scanner::init()).plugin(tauri_plugin_haptics::init());
    builder
        .manage(Link::default())
        .invoke_handler(tauri::generate_handler![connect, input, disconnect])
        .run(tauri::generate_context!())
        .expect("cannot start PhonePad");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The app's CSP silently drops inline styles, which once stacked every control in a corner.
    #[test]
    fn ui_has_no_inline_styles() {
        assert!(!include_str!("../ui/index.html").contains("style=\""));
    }

    /// The phone's connection code against the real PC server: `cargo test -p phonepad-mobile -- --ignored`
    #[test]
    #[ignore = "needs write access to /dev/uinput and a local network"]
    fn talks_to_the_pc_server() {
        let server = phonepad_core::Server::start().unwrap();
        let socket = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
        socket.connect("192.0.2.1:9").unwrap();
        let ip = socket.local_addr().unwrap().ip().to_string();

        assert!(open(&format!("phonepad://{ip}:{}/0000000000000000", server.port)).is_err());

        let (tx, rx) = channel();
        let ws = open(&server.code(&ip)).unwrap();
        let link = thread::spawn(move || run_link(ws, rx, Channel::new(|_| Ok(()))));
        tx.send([1, 0, 0, 0, 0, 0, 0, 0]).unwrap();
        thread::sleep(Duration::from_millis(1500));
        assert_eq!(server.players(), 1, "the heartbeat keeps an idle phone connected");
        assert_eq!(server.error(), None);
        drop(tx);
        link.join().unwrap();
        thread::sleep(Duration::from_millis(200));
        assert_eq!(server.players(), 0, "disconnecting releases the gamepad");
    }

    #[test]
    fn accepts_only_local_phonepad_codes() {
        assert!(parse("phonepad://192.168.1.20:8000/0123456789abcdef").is_some());
        assert!(parse("phonepad://10.0.0.2:51000/0123456789ABCDEF\n").is_some());
        for bad in [
            "http://192.168.1.20:8000/0123456789abcdef",
            "phonepad://8.8.8.8:8000/0123456789abcdef", // public address
            "phonepad://example.com:8000/0123456789abcdef",
            "phonepad://192.168.1.20:8000/short",
            "phonepad://192.168.1.20:8000/0123456789abcde/",
            "",
        ] {
            assert!(parse(bad).is_none(), "{bad}");
        }
    }
}
