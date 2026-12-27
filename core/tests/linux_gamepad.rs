//! End to end against the real kernel: `cargo test -p phonepad-core -- --ignored`
#![cfg(target_os = "linux")]

use evdev::{Device, FFEffectData, FFEffectKind, FFReplay, FFTrigger, KeyCode};
use std::{net::TcpStream, thread, time::Duration};
use tungstenite::{Message, client};

#[test]
#[ignore = "needs write access to /dev/uinput"]
fn input_and_rumble_round_trip() {
    let server = phonepad_core::Server::start().unwrap();
    let addr = ("127.0.0.1", server.port);

    let wrong = client(format!("ws://127.0.0.1:{}/nope", server.port), TcpStream::connect(addr).unwrap());
    assert!(wrong.is_err(), "a wrong token must be refused");

    let url = format!("ws://127.0.0.1:{}/{}", server.port, server.token);
    let (mut ws, _) = client(url, TcpStream::connect(addr).unwrap()).unwrap();
    ws.get_ref().set_read_timeout(Some(Duration::from_millis(500))).unwrap();
    thread::sleep(Duration::from_millis(500));
    assert_eq!(server.error(), None);
    assert_eq!(server.players(), 1);

    let mut dev = evdev::enumerate()
        .map(|(_, d)| d)
        .find(|d: &Device| d.name() == Some("Microsoft X-Box 360 pad"))
        .expect("virtual pad");

    ws.send(Message::binary(vec![1, 0, 100, 0, 0, 0, 200, 0])).unwrap();
    thread::sleep(Duration::from_millis(50));
    assert!(dev.get_key_state().unwrap().contains(KeyCode::BTN_SOUTH));
    let abs = dev.get_abs_state().unwrap();
    assert_eq!((abs[0].value, abs[2].value), (25800, 200));

    let mut effect = dev
        .upload_ff_effect(FFEffectData {
            direction: 0,
            trigger: FFTrigger::default(),
            replay: FFReplay { length: 200, delay: 0 },
            kind: FFEffectKind::Rumble { strong_magnitude: 0xffff, weak_magnitude: 0x8000 },
        })
        .unwrap();
    effect.play(1).unwrap();
    assert_eq!(ws.read().unwrap(), Message::binary(vec![255, 128]));
    ws.send(Message::binary(vec![0; 8])).unwrap();
    assert_eq!(ws.read().unwrap(), Message::binary(vec![0, 0]), "rumble ends after its length");
    drop(effect);

    thread::sleep(Duration::from_millis(1300));
    assert_eq!(server.players(), 0, "a silent phone is dropped");
}
