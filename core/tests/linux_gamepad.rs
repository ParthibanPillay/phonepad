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

    // Every button, d-pad direction and stick axis, one at a time.
    use KeyCode as K;
    let keys = [K::BTN_SOUTH, K::BTN_EAST, K::BTN_NORTH, K::BTN_WEST, K::BTN_TL, K::BTN_TR,
        K::BTN_SELECT, K::BTN_START, K::BTN_MODE, K::BTN_THUMBL, K::BTN_THUMBR];
    let mut send = |state: [u8; 8]| {
        ws.send(Message::binary(state.to_vec())).unwrap();
        thread::sleep(Duration::from_millis(30));
    };
    for (bit, key) in keys.into_iter().enumerate() {
        let [lo, hi] = (1u16 << bit).to_le_bytes();
        send([lo, hi, 0, 0, 0, 0, 0, 0]);
        assert_eq!(dev.get_key_state().unwrap().iter().collect::<Vec<_>>(), [key]);
    }
    // up, down, left, right as (axis code, value): ABS_HAT0X is 16, ABS_HAT0Y is 17.
    for (bit, axis, value) in [(11, 17, -1), (12, 17, 1), (13, 16, -1), (14, 16, 1)] {
        let [lo, hi] = (1u16 << bit).to_le_bytes();
        send([lo, hi, 0, 0, 0, 0, 0, 0]);
        assert_eq!(dev.get_abs_state().unwrap()[axis].value, value);
    }
    // lx, ly, rx, ry are ABS_X, ABS_Y, ABS_RX, ABS_RY; then the two triggers.
    for (byte, axis, sent, value) in [(2, 0, 127, 32766), (3, 1, 129, -32766), (4, 3, 127, 32766), (5, 4, 129, -32766), (6, 2, 255, 255), (7, 5, 255, 255)] {
        let mut state = [0u8; 8];
        state[byte] = sent;
        send(state);
        assert_eq!(dev.get_abs_state().unwrap()[axis].value, value);
    }
    send([0; 8]);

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
